/**
 * Fallback Mesh card when no authoring profile is mounted: pick `mesh.file` and
 * show the probed `node_sets` and `volume_tags` that the Regions/BCs step uses.
 * Facts render inline so the static `#mount-mesh-facts` id stays unique.
 */

import { renderMeshPicker } from "../../mesh_picker.ts";
import { createChip, createStatePanel } from "../../ui/components.ts";
import { activeWorkflowCard, createStepShell, exposureLevelOf } from "./step_kit.ts";
import type { MeshFacts, WorkflowAppState } from "../workflow_types.ts";

export interface MeshStepCallbacks {
  /** A mesh was picked and probed; the caller stashes the facts on `state.mesh` and re-renders. */
  onMesh?: (facts: MeshFacts) => void;
}

const MESH_FILE_PATH = "mesh.file";

export function renderMeshStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: MeshStepCallbacks = {}
): void {
  container.replaceChildren();

  const shell = createStepShell("mesh", "Mesh");
  container.appendChild(shell.root);

  const intro = document.createElement("p");
  intro.className = "mesh-step-intro";
  intro.textContent =
    "Choose a local mesh and inspect only the element, volume-tag, node-set, and warning facts returned by the probe.";
  shell.root.insertBefore(intro, shell.body);

  const card = activeWorkflowCard(state);
  const meshRequired = card !== null && exposureLevelOf(card, MESH_FILE_PATH) === "required";
  const knob = document.createElement("div");
  knob.className = "step-knob mesh-step-source nw-field";
  knob.setAttribute("data-knob", MESH_FILE_PATH);
  if (meshRequired) knob.setAttribute("data-required", "");
  const label = document.createElement("label");
  label.className = "step-knob-label nw-field__label";
  label.textContent = meshRequired ? "Mesh file (required)" : "Mesh file";
  knob.appendChild(label);
  const currentPath = document.createElement("code");
  currentPath.className = "mesh-step-path";
  currentPath.setAttribute("data-mesh-path", "");
  currentPath.textContent = state.mesh?.path ?? "No mesh selected";
  knob.appendChild(currentPath);
  const pickerHost = document.createElement("div");
  pickerHost.setAttribute("data-mesh-picker-host", "");
  knob.appendChild(pickerHost);
  const errorHost = document.createElement("div");
  errorHost.className = "mesh-step-error-host";
  errorHost.setAttribute("data-mesh-error-host", "");
  errorHost.hidden = true;
  knob.appendChild(errorHost);
  shell.body.appendChild(knob);

  renderMeshPicker(
    pickerHost,
    (facts) => callbacks.onMesh?.(facts),
    (message) => {
      errorHost.replaceChildren();
      errorHost.hidden = message === null;
      if (message !== null) {
        const error = createStatePanel({
          state: "error",
          title: "Mesh probe failed",
          message,
        });
        error.setAttribute("data-mesh-load-error", "");
        errorHost.appendChild(error);
      }
    }
  );

  shell.body.appendChild(renderFacts(state.mesh));
}

function renderFacts(mesh: MeshFacts | null): HTMLElement {
  const facts = document.createElement("section");
  facts.className = "mesh-step-facts";
  facts.setAttribute("data-mesh-facts", "");

  if (mesh === null) {
    const none = createStatePanel({
      state: "empty",
      title: "No mesh loaded",
      message: "Browse for an .inp, .msh, or .vtu file to probe its available metadata.",
    });
    none.classList.add("mesh-step-facts-empty");
    none.setAttribute("data-mesh-facts-empty", "");
    facts.appendChild(none);
    return facts;
  }

  facts.setAttribute("data-mesh-state", mesh.warnings.length > 0 ? "warning" : "ready");
  const header = document.createElement("header");
  header.className = "mesh-step-facts-header";
  const headerCopy = document.createElement("div");
  const title = document.createElement("h3");
  title.textContent = "Probe facts";
  const note = document.createElement("p");
  note.textContent = "Metadata returned by the active backend probe.";
  headerCopy.append(title, note);
  header.append(
    headerCopy,
    createChip(mesh.warnings.length > 0 ? `${mesh.warnings.length} warnings` : "probe complete", mesh.warnings.length > 0 ? "warning" : "success")
  );
  facts.appendChild(header);

  const summary = document.createElement("div");
  summary.className = "mesh-step-fact-summary";
  summary.appendChild(factRow("element-type", `Element type: ${mesh.element_type}`));
  summary.appendChild(
    factRow(
      "volume-tags",
      `Volume tags: ${mesh.volume_tags.length ? mesh.volume_tags.join(", ") : "(none)"}`
    )
  );
  summary.appendChild(
    factRow(
      "node-sets",
      `Node sets: ${mesh.node_sets.length ? mesh.node_sets.join(", ") : "(none)"}`
    )
  );
  facts.appendChild(summary);

  const searchableCount = mesh.volume_tags.length + mesh.node_sets.length;
  let search: HTMLInputElement | null = null;
  if (searchableCount > 8) {
    const searchField = document.createElement("label");
    searchField.className = "mesh-step-search";
    const searchLabel = document.createElement("span");
    searchLabel.textContent = "Search mesh facts";
    search = document.createElement("input");
    search.type = "search";
    search.className = "nw-control";
    search.placeholder = "Filter volume tags and node sets";
    search.setAttribute("data-mesh-fact-search", "");
    searchField.append(searchLabel, search);
    facts.appendChild(searchField);
  }

  const lists = document.createElement("div");
  lists.className = "mesh-step-fact-lists";
  lists.append(
    renderFactList("Volume tags", "volume", mesh.volume_tags.map(String)),
    renderFactList("Node sets", "node-set", mesh.node_sets)
  );
  facts.appendChild(lists);

  if (search !== null) {
    const result = document.createElement("p");
    result.className = "mesh-step-search-result";
    result.setAttribute("data-mesh-search-result", "");
    facts.insertBefore(result, lists);
    const update = (): void => {
      const query = search!.value.trim().toLocaleLowerCase();
      let visible = 0;
      for (const item of lists.querySelectorAll<HTMLElement>("[data-mesh-fact-item]")) {
        const matches = item.textContent?.toLocaleLowerCase().includes(query) ?? false;
        item.hidden = !matches;
        if (matches) visible += 1;
      }
      result.textContent = `${visible} of ${searchableCount} facts shown`;
    };
    search.addEventListener("input", update);
    update();
  }

  if (mesh.warnings.length > 0) facts.appendChild(renderWarnings(mesh.warnings));
  return facts;
}

function renderFactList(titleText: string, kind: string, values: string[]): HTMLElement {
  const panel = document.createElement("section");
  panel.className = "mesh-step-fact-list";
  panel.setAttribute("data-mesh-fact-list", kind);
  const header = document.createElement("header");
  const title = document.createElement("h4");
  title.textContent = titleText;
  header.append(title, createChip(String(values.length), "neutral"));
  panel.appendChild(header);

  const list = document.createElement("ul");
  for (const value of values) {
    const item = document.createElement("li");
    item.setAttribute("data-mesh-fact-item", kind);
    item.textContent = value;
    list.appendChild(item);
  }
  if (values.length === 0) {
    const item = document.createElement("li");
    item.className = "mesh-step-fact-list-empty";
    item.textContent = "None returned";
    list.appendChild(item);
  }
  panel.appendChild(list);
  return panel;
}

function renderWarnings(warnings: string[]): HTMLElement {
  const panel = createStatePanel({
    state: "warning",
    title: `${warnings.length} probe ${warnings.length === 1 ? "warning" : "warnings"}`,
    message: "Review the backend messages before continuing.",
  });
  panel.classList.add("mesh-step-warnings");
  const list = document.createElement("ul");
  for (const warning of warnings) {
    const item = document.createElement("li");
    item.setAttribute("role", "alert");
    item.setAttribute("data-mesh-warning", "");
    item.textContent = `Warning: ${warning}`;
    list.appendChild(item);
  }
  panel.appendChild(list);
  return panel;
}

function factRow(kind: string, text: string): HTMLElement {
  const row = document.createElement("p");
  row.className = "mesh-step-facts-row";
  row.setAttribute("data-mesh-fact", kind);
  row.textContent = text;
  return row;
}
