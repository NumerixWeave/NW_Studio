/**
 * Fallback Regions/BCs card when no authoring profile is mounted: a
 * material→region assignment table and one node-set `<select>` per boundary
 * condition, both fed by mesh facts. A region absent from the mesh stays
 * selectable as a visibly stale option.
 */

import { renderRegionMatrix } from "../../region_matrix.ts";
import { bindRegionFields } from "../../region_binding.ts";
import { renderForm } from "../../form_renderer.ts";
import type { MaterialEntry } from "../../region_matrix.ts";
import type { FormState, MeshFacts, WorkflowAppState } from "../workflow_types.ts";
import type { FormStateValue } from "../../types.ts";

/** Stable lookup for a boundary condition: unique string id, else unique string name, else array index. */
export type BoundaryConditionReference =
  | { field: "id" | "name"; value: string; category?: string }
  | { field: "index"; value: number; category?: string };

export interface RegionsBcsStepCallbacks {
  onRegionChange?: (materials: MaterialEntry[]) => void;
  onBcRegionChange?: (bc: BoundaryConditionReference, value: string) => void;
  onFormChange?: () => void;
  /** A mesh-bound schema region selector changed at its canonical slash path. */
  onBcPathChange?: (path: string, value: string) => void;
}

const NO_MESH_NUDGE = "Load a mesh to assign material regions and boundary conditions.";

export function renderRegionsBcsStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: RegionsBcsStepCallbacks = {}
): void {
  container.replaceChildren();

  const root = document.createElement("section");
  root.className = "workflow-step";
  root.setAttribute("data-step", "regions_bcs");
  root.setAttribute("aria-label", "Regions and boundary conditions");

  const heading = document.createElement("h2");
  heading.className = "workflow-step-heading";
  heading.textContent = "Regions / BCs";
  root.appendChild(heading);

  const mesh = state.mesh;
  if (mesh === null || (mesh.node_sets.length === 0 && mesh.volume_tags.length === 0)) {
    const nudge = document.createElement("p");
    nudge.className = "workflow-step-empty";
    nudge.setAttribute("data-regions-no-mesh", "");
    nudge.textContent = NO_MESH_NUDGE;
    root.appendChild(nudge);
    container.appendChild(root);
    return;
  }

  root.appendChild(renderMaterialRegions(state.formState, mesh, callbacks));
  root.appendChild(renderBcRegions(state, mesh, callbacks));

  container.appendChild(root);
}

function renderMaterialRegions(
  formState: FormState,
  mesh: MeshFacts,
  callbacks: RegionsBcsStepCallbacks
): HTMLElement {
  const host = document.createElement("div");
  host.className = "regions-material-matrix";
  host.setAttribute("data-regions-matrix", "");

  const intro = document.createElement("p");
  intro.className = "regions-section-note";
  intro.textContent = "Assign each mesh volume tag to exactly one configured material.";
  host.appendChild(intro);

  const materials = materialEntriesFromForm(formState);
  const matrixHost = document.createElement("div");
  matrixHost.className = "regions-material-matrix-host";
  host.appendChild(matrixHost);
  renderRegionMatrix(materials, mesh.volume_tags, matrixHost, (updated) =>
    callbacks.onRegionChange?.(updated)
  );
  return host;
}

/** Matrix rows from `formState.materials`, which the matrix mutates in place. */
function materialEntriesFromForm(formState: FormState): MaterialEntry[] {
  const raw = formState["materials"];
  if (!Array.isArray(raw)) return [];
  return raw.map((mat, index) => {
    // Must match workflow_shell.materialId: applyRegionAssignments maps the choice
    // back to formState.materials by this id.
    let id = `Material ${index}`;
    let regions: number[] = [];
    if (mat !== null && typeof mat === "object" && !Array.isArray(mat)) {
      const obj = mat as Record<string, FormStateValue>;
      const nameVal = obj["id"] ?? obj["name"];
      if (typeof nameVal === "string" && nameVal.length > 0) id = nameVal;
      else if (typeof nameVal === "number") id = `Material ${nameVal}`;
      const regionsVal = obj["regions"];
      if (Array.isArray(regionsVal)) {
        regions = regionsVal.filter((r): r is number => typeof r === "number");
      }
    }
    return { id, regions };
  });
}

function extractBcs(bcsRaw: unknown): { category?: string; bc: FormStateValue; originalIndex: number; array: FormStateValue[] }[] {
  if (Array.isArray(bcsRaw)) {
    return bcsRaw.map((bc, i) => ({ bc, originalIndex: i, array: bcsRaw }));
  }
  if (bcsRaw && typeof bcsRaw === "object") {
    const results: { category?: string; bc: FormStateValue; originalIndex: number; array: FormStateValue[] }[] = [];
    for (const [key, val] of Object.entries(bcsRaw)) {
      if (Array.isArray(val)) {
        val.forEach((bc, i) => {
          results.push({ category: key, bc, originalIndex: i, array: val });
        });
      }
    }
    return results;
  }
  return [];
}

function renderBcRegions(
  state: WorkflowAppState,
  mesh: MeshFacts,
  callbacks: RegionsBcsStepCallbacks
): HTMLElement {
  const host = document.createElement("div");
  host.className = "regions-bc-list";
  host.setAttribute("data-bc-regions", "");

  const header = document.createElement("div");
  header.className = "regions-bc-header";
  const heading = document.createElement("h3");
  heading.className = "regions-bc-heading";
  heading.textContent = "Boundary-condition targets";
  const domain = document.createElement("span");
  domain.className = "region-domain-chip";
  domain.setAttribute("data-target-domain", "node-set");
  domain.textContent = "Node sets";
  header.append(heading, domain);
  host.appendChild(header);

  const note = document.createElement("p");
  note.className = "regions-section-note";
  note.textContent = "Boundary-condition region fields target node sets exposed by the loaded mesh.";
  host.appendChild(note);

  // A DirichletBC's single `value` applies to all listed components; different
  // values per direction are separate entries.
  const valueHint = document.createElement("p");
  valueHint.className = "regions-section-note";
  valueHint.setAttribute("data-bc-value-hint", "");
  valueHint.textContent =
    "A boundary condition's value applies to all of its selected components. To prescribe different values per direction (x, y, z), add a separate boundary condition for each.";
  host.appendChild(valueHint);

  // An empty BC list still needs schema-backed Add controls.
  const bcSpec = state.spec?.fields.find((field) => field.name === "boundary_conditions");
  if (bcSpec) {
    const editor = document.createElement("div");
    editor.className = "regions-bc-editor";
    editor.setAttribute("data-bc-editor", "");
    host.appendChild(editor);

    const bindNodeSets = (): void => {
      bindRegionFields(mesh, editor, (path, value) =>
        callbacks.onBcPathChange?.(path, value)
      );
    };

    const binding = renderForm(
      { model: "BCConfig", fields: [bcSpec], reveals: [] },
      state.formState,
      editor,
      {
        validateOnChange: false,
        onStateChange: () => {
          callbacks.onFormChange?.();
          // Array add/remove rebuilds rows synchronously; rebind afterwards so each new
          // `region` field becomes a node-set select.
          queueMicrotask(bindNodeSets);
        },
      }
    );
    binding.applyErrors(state.schemaValidation?.errors ?? []);
    bindNodeSets();
    return host;
  }

  const bcsRaw = state.formState["boundary_conditions"];
  const flatBcs = extractBcs(bcsRaw);

  if (flatBcs.length === 0) {
    const note = document.createElement("p");
    note.className = "regions-bc-empty";
    note.setAttribute("data-bc-empty", "");
    note.textContent = `No boundary conditions yet — available node sets: ${
      mesh.node_sets.length ? mesh.node_sets.join(", ") : "(none)"
    }.`;
    host.appendChild(note);
    return host;
  }

  const search = document.createElement("input");
  search.type = "search";
  search.className = "regions-bc-search";
  search.placeholder = "Filter boundary conditions";
  search.setAttribute("aria-label", "Filter boundary conditions");
  host.appendChild(search);

  const list = document.createElement("div");
  list.className = "regions-bc-rows";
  host.appendChild(list);

  flatBcs.forEach(({ category, bc, originalIndex, array }, renderIndex) => {
    const current = bcRegionValue(bc);
    const descriptor = bcDescriptor(bc, originalIndex, category);
    const reference = bcReference(bc, originalIndex, array, category);
    list.appendChild(
      renderBcSelect(
        renderIndex, // Use the flat index for DOM IDs
        reference,
        descriptor,
        current,
        mesh.node_sets,
        bcValidationMessages(state, originalIndex, category),
        callbacks
      )
    );
  });
  search.addEventListener("input", () => {
    const query = search.value.trim().toLocaleLowerCase();
    for (const row of list.querySelectorAll<HTMLElement>("[data-bc-index]")) {
      row.hidden = query.length > 0 && !row.textContent?.toLocaleLowerCase().includes(query);
    }
  });
  return host;
}

function bcReference(
  bc: FormStateValue,
  index: number,
  bcs: FormStateValue[],
  category?: string
): BoundaryConditionReference {
  if (bc !== null && typeof bc === "object" && !Array.isArray(bc)) {
    const obj = bc as Record<string, FormStateValue>;
    for (const field of ["id", "name"] as const) {
      const value = obj[field];
      if (typeof value !== "string" || value.length === 0) continue;
      const matches = bcs.filter((candidate) => {
        if (candidate === null || typeof candidate !== "object" || Array.isArray(candidate)) {
          return false;
        }
        return (candidate as Record<string, FormStateValue>)[field] === value;
      });
      if (matches.length === 1) return { field, value, category };
    }
  }
  return { field: "index", value: index, category };
}

function bcDescriptor(bc: FormStateValue, index: number, category?: string): string {
  if (bc !== null && typeof bc === "object" && !Array.isArray(bc)) {
    const obj = bc as Record<string, FormStateValue>;
    for (const key of ["name", "id", "type", "kind", "field"]) {
      const value = obj[key];
      if (typeof value === "string" && value.length > 0) return `${category ? category + ' ' : ''}${value}`;
    }
  }
  return `${category ? category + ' ' : ''}Boundary condition ${index + 1}`;
}

function bcValidationMessages(state: WorkflowAppState, index: number, category?: string): string[] {
  const messages: string[] = [];
  for (const error of state.schemaValidation?.errors ?? []) {
    if (error.loc[0] === "boundary_conditions") {
      if (category && error.loc[1] === category && error.loc[2] === index) {
        messages.push(error.msg);
      } else if (!category && error.loc[1] === index) {
        messages.push(error.msg);
      }
    }
  }
  for (const violation of state.workflowValidation?.violations ?? []) {
    if (category && violation.field_path.startsWith(`boundary_conditions.${category}[${index}]`)) {
      messages.push(violation.message);
    } else if (!category && violation.field_path.startsWith(`boundary_conditions[${index}]`)) {
      messages.push(violation.message);
    }
  }
  return [...new Set(messages)];
}

function bcRegionValue(bc: FormStateValue): string {
  if (bc !== null && typeof bc === "object" && !Array.isArray(bc)) {
    const region = (bc as Record<string, FormStateValue>)["region"];
    if (typeof region === "string") return region;
  }
  return "";
}

function renderBcSelect(
  index: number,
  reference: BoundaryConditionReference,
  descriptor: string,
  current: string,
  nodeSets: string[],
  validation: string[],
  callbacks: RegionsBcsStepCallbacks
): HTMLElement {
  const row = document.createElement("div");
  row.className = "regions-bc-row";
  row.setAttribute("data-bc-index", String(index));
  row.setAttribute("data-bc-key", `${reference.field}:${reference.value}`);

  const label = document.createElement("label");
  label.className = "regions-bc-label";
  label.textContent = descriptor;
  row.appendChild(label);

  const target = document.createElement("span");
  target.className = "regions-bc-domain";
  target.textContent = "Node-set target";
  row.appendChild(target);

  const select = document.createElement("select");
  select.className = "regions-bc-select";
  select.setAttribute("data-bc-region", String(index));
  select.setAttribute("data-target-domain", "node-set");

  const placeholder = document.createElement("option");
  placeholder.value = "";
  placeholder.textContent = nodeSets.length > 0 ? "— Select node set —" : "No node sets in mesh";
  select.appendChild(placeholder);

  for (const ns of nodeSets) {
    const opt = document.createElement("option");
    opt.value = ns;
    opt.textContent = ns;
    select.appendChild(opt);
  }
  if (current && !nodeSets.includes(current)) {
    const stale = document.createElement("option");
    stale.value = current;
    stale.textContent = `${current} (not in mesh)`;
    stale.setAttribute("data-stale-region", "");
    select.appendChild(stale);
  }
  if (current) select.value = current;
  select.disabled = nodeSets.length === 0 && current.length === 0;

  const stale = current.length > 0 && !nodeSets.includes(current);
  if (stale || validation.length > 0) {
    row.setAttribute("data-ui-state", "error");
    select.setAttribute("aria-invalid", "true");
  }

  select.addEventListener("change", () =>
    callbacks.onBcRegionChange?.(reference, select.value)
  );
  row.appendChild(select);

  const status = document.createElement("span");
  status.className = stale || validation.length > 0 ? "regions-bc-status regions-bc-status--error" : "regions-bc-status";
  status.textContent = stale ? "Stale target" : validation.length > 0 ? "Invalid" : current ? "Assigned" : "Unassigned";
  row.appendChild(status);

  if (stale || validation.length > 0) {
    const message = document.createElement("p");
    message.className = "regions-bc-validation";
    message.setAttribute("role", "alert");
    message.setAttribute("data-bc-validation", String(index));
    const parts = stale ? [`${current} is not present in the loaded mesh.`] : [];
    parts.push(...validation);
    message.textContent = [...new Set(parts)].join(" ");
    row.appendChild(message);
  }
  return row;
}
