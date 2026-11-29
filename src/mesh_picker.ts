/**
 * Mesh picker and mesh-facts summary. A pick POSTs `/api/mesh`, caches the
 * `MeshFacts` and dispatches `nw:mesh-loaded` (detail = MeshFacts) on
 * `document` so region selects and the region matrix can react.
 */

import { openMeshDialog, api } from "./tauri.ts";
import type { MeshFacts } from "./types.ts";
import { decorateButton } from "./ui/components.ts";

const _meshCache = new Map<string, MeshFacts>();

/** Cached `MeshFacts` for `path`, or `null` if that mesh has not been loaded. */
export function meshOptionsFor(path: string): MeshFacts | null {
  return _meshCache.get(path) ?? null;
}

/** Render the "Pick mesh…" button; `onMesh` receives the facts after a successful probe. */
export function renderMeshPicker(
  container: HTMLElement,
  onMesh: (facts: MeshFacts) => void,
  onError?: (message: string | null) => void
): void {
  container.replaceChildren();

  const btn = document.createElement("button");
  btn.type = "button";
  btn.id = "btn-pick-mesh";
  btn.setAttribute("data-action", "pick-mesh");
  btn.textContent = "Browse mesh…";
  decorateButton(btn, { variant: "primary" });

  const statusSpan = document.createElement("span");
  statusSpan.id = "mesh-picker-status";
  statusSpan.className = "mesh-picker-status";
  statusSpan.setAttribute("role", "status");
  statusSpan.setAttribute("aria-live", "polite");
  statusSpan.textContent = "";

  btn.addEventListener("click", () => {
    void handlePickMesh(btn, statusSpan, onMesh, onError);
  });

  container.appendChild(btn);
  container.appendChild(statusSpan);
}

async function handlePickMesh(
  btn: HTMLButtonElement,
  statusSpan: HTMLElement,
  onMesh: (facts: MeshFacts) => void,
  onError?: (message: string | null) => void
): Promise<void> {
  btn.disabled = true;
  btn.dataset["uiState"] = "loading";
  btn.setAttribute("aria-busy", "true");
  onError?.(null);
  statusSpan.textContent = "Opening file dialog…";
  statusSpan.dataset["meshPickerState"] = "loading";

  try {
    const path = await openMeshDialog();
    if (path === null) {
      statusSpan.textContent = "";
      statusSpan.dataset["meshPickerState"] = "idle";
      return;
    }

    statusSpan.textContent = "Probing mesh…";
    const facts = await api<MeshFacts>("/api/mesh", { path });

    _meshCache.set(path, facts);

    renderMeshFacts(facts);

    document.dispatchEvent(
      new CustomEvent<MeshFacts>("nw:mesh-loaded", { detail: facts })
    );

    statusSpan.textContent = "";
    statusSpan.dataset["meshPickerState"] = "ready";
    onMesh(facts);
  } catch (err) {
    console.error("[mesh_picker] Failed to probe mesh:", err);
    const message = meshErrorMessage(err);
    statusSpan.textContent = `Probe failed: ${message}`;
    statusSpan.dataset["meshPickerState"] = "error";
    onError?.(message);
  } finally {
    btn.disabled = false;
    btn.dataset["uiState"] = "default";
    btn.removeAttribute("aria-busy");
  }
}

function meshErrorMessage(err: unknown): string {
  if (err instanceof Error && err.message.trim().length > 0) return err.message;
  if (typeof err === "string" && err.trim().length > 0) return err;
  return "The selected file could not be probed.";
}

/** Render the compact mesh-facts summary into `#mount-mesh-facts`. */
export function renderMeshFacts(facts: MeshFacts): void {
  const el = document.getElementById("mount-mesh-facts");
  if (!el) return;
  el.replaceChildren();

  const typeRow = document.createElement("div");
  typeRow.className = "mesh-facts-row";
  typeRow.textContent = `Element type: ${facts.element_type}`;
  el.appendChild(typeRow);

  const tagsRow = document.createElement("div");
  tagsRow.className = "mesh-facts-row";
  tagsRow.textContent = `Volume tags: ${facts.volume_tags.length ? facts.volume_tags.join(", ") : "(none)"}`;
  el.appendChild(tagsRow);

  const nsRow = document.createElement("div");
  nsRow.className = "mesh-facts-row";
  nsRow.textContent = `Node sets: ${facts.node_sets.length ? facts.node_sets.join(", ") : "(none)"}`;
  el.appendChild(nsRow);

  if (facts.warnings.length > 0) {
    for (const w of facts.warnings) {
      const warnRow = document.createElement("div");
      warnRow.className = "mesh-facts-warning";
      warnRow.setAttribute("role", "alert");
      warnRow.textContent = `Warning: ${w}`;
      el.appendChild(warnRow);
    }
  }
}
