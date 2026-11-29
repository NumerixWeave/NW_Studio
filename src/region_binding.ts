/**
 * Mesh-aware region dropdowns: when a mesh loads, boundary-condition `region`
 * inputs become selects over mesh `node_sets`. Volume-tag assignment stays in
 * `region_matrix.ts`. The select keeps the field's `data-path` and `id`, and a
 * current value missing from the mesh stays as a stale option.
 */

import type { FormState, MeshFacts } from "./types.ts";

const BOUND_ATTR = "data-region-bound";

/** True iff `dataPath` is a BC `region` field, e.g. `boundary_conditions/2/Dirichlet/region`. */
export function isBcRegionPath(dataPath: string): boolean {
  if (!dataPath.endsWith("/region")) return false;
  const segs = dataPath.split("/");
  return segs[0] === "boundary_conditions";
}

/** Turn one BC region `<input>` into a node-set `<select>` (or refresh a bound one); returns the mounted element. */
function bindOneRegionField(
  el: HTMLInputElement | HTMLSelectElement,
  nodeSets: string[],
  onChange?: (dataPath: string, value: string) => void
): HTMLSelectElement {
  const dataPath = el.getAttribute("data-path") ?? "";
  const id = el.id;
  const current = el.value;

  let select: HTMLSelectElement;
  if (el instanceof HTMLSelectElement && el.hasAttribute(BOUND_ATTR)) {
    select = el;
    select.replaceChildren();
  } else {
    select = document.createElement("select");
    select.setAttribute(BOUND_ATTR, "");
    if (dataPath) select.setAttribute("data-path", dataPath);
    if (id) select.id = id;
    // The swapped-out <input> carried form_renderer's change listener; without
    // this one, editing the select would not update the model.
    if (onChange) {
      select.addEventListener("change", () => {
        onChange(dataPath, select.value);
      });
    }
  }

  select.setAttribute("data-target-domain", "node-set");

  // Explicit empty option: an unset config must not look assigned because the
  // browser selected the first node set.
  const placeholder = document.createElement("option");
  placeholder.value = "";
  placeholder.textContent = nodeSets.length > 0 ? "— Select node set —" : "No node sets in mesh";
  select.appendChild(placeholder);
  const known = new Set(nodeSets);
  for (const ns of nodeSets) {
    const opt = document.createElement("option");
    opt.value = ns;
    opt.textContent = ns;
    select.appendChild(opt);
  }

  // An unknown current value stays as a visible stale option instead of
  // silently snapping to the first node set.
  if (current && !known.has(current)) {
    const stale = document.createElement("option");
    stale.value = current;
    stale.textContent = `${current} (not in mesh)`;
    stale.setAttribute("data-stale-region", "");
    select.appendChild(stale);
  }
  if (current) {
    select.value = current;
  }
  select.disabled = nodeSets.length === 0 && current.length === 0;
  if (current && !known.has(current)) {
    select.setAttribute("aria-invalid", "true");
  } else {
    select.removeAttribute("aria-invalid");
  }

  if (select !== el && el.parentNode) {
    el.parentNode.replaceChild(select, el);
  }

  return select;
}

/** Rebind every BC `region` field under `root` to a node-set `<select>`. Idempotent; returns the count bound. */
export function bindRegionFields(
  meshFacts: MeshFacts,
  root: ParentNode = document,
  onChange?: (dataPath: string, value: string) => void
): number {
  const nodeSets = meshFacts.node_sets ?? [];
  let count = 0;
  // Include bound selects so a new mesh refreshes their options.
  const candidates = root.querySelectorAll<HTMLInputElement | HTMLSelectElement>(
    "[data-path]"
  );
  for (const el of candidates) {
    const dataPath = el.getAttribute("data-path") ?? "";
    if (!isBcRegionPath(dataPath)) continue;
    if (!(el instanceof HTMLInputElement) && !(el instanceof HTMLSelectElement)) {
      continue;
    }
    bindOneRegionField(el, nodeSets, onChange);
    count++;
  }
  return count;
}

/** Rebind BC region fields against `mesh`; no-op without a mesh. Safe after every render. */
export function applyRegionBindings(
  mesh: MeshFacts | null,
  formState?: FormState,
  onValidate?: () => void,
  root: ParentNode = document.getElementById("mount-form-sections") ?? document.body
): void {
  if (!mesh) return;
  bindRegionFields(mesh, root, (dataPath, value) => {
    if (formState) setStringAtPath(formState, dataPath, value);
    onValidate?.();
  });
}

/** Set a string leaf at a `/`-separated data-path, creating intermediate containers. */
function setStringAtPath(
  state: Record<string, unknown>,
  path: string,
  value: string
): void {
  const segs = path.split("/");
  let node: Record<string, unknown> | unknown[] = state;
  for (let i = 0; i < segs.length - 1; i++) {
    const nextIsIndex = Number.isInteger(Number(segs[i + 1]));
    const key = Array.isArray(node) ? Number(segs[i]) : segs[i];
    let child = (node as Record<string, unknown>)[key as never];
    if (child === undefined || child === null || typeof child !== "object") {
      child = nextIsIndex ? [] : {};
      (node as Record<string, unknown>)[key as never] = child as never;
    }
    node = child as Record<string, unknown> | unknown[];
  }
  const last = segs[segs.length - 1];
  const lastKey = Array.isArray(node) ? Number(last) : last;
  (node as Record<string, unknown>)[lastKey as never] = value as never;
}
