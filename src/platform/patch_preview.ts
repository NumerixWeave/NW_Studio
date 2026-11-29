/**
 * User-visible JSON Patch preview. Seed/default patches must not mutate
 * DocumentStore until this preview is applied.
 */

import type { Diagnostic, DocumentBody, JsonPatch, PatchBody } from "./api.generated.ts";
import {
  applyJsonPatch,
  cloneJson,
  jsonEqual,
  JsonPatchError,
  type DocumentStore,
  type JsonPatchOp,
  type SimulationDocument,
} from "./document_store.ts";
import { getAtPointer } from "../schema/schema_pointer.ts";

export type PatchConflictReason =
  | "test-failed"
  | "missing-target"
  | "overwrite"
  | "apply-failed"
  | "stale-preview";

export interface PatchChange {
  path: string;
  op: JsonPatchOp["op"];
  from: unknown;
  to: unknown;
  exists: boolean;
}

export interface PatchConflict {
  path: string;
  reason: PatchConflictReason;
  message: string;
  blocking: boolean;
  current: unknown;
  expected?: unknown;
}

export interface PatchPreviewSource {
  kind: "template" | "workflow" | "patch";
  id?: string;
}

export interface PatchPreview {
  ops: JsonPatchOp[];
  revision: number;
  dirty: boolean;
  changes: PatchChange[];
  conflicts: PatchConflict[];
  nextAuthored: unknown | null;
  canApply: boolean;
  source: PatchPreviewSource | null;
}

export class PatchPreviewError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "PatchPreviewError";
  }
}

export interface PreviewOptions {
  dirty?: boolean;
  revision?: number;
  source?: PatchPreviewSource | null;
}

export function seedBodyToPatch(body: DocumentBody | PatchBody | null | undefined): JsonPatchOp[] {
  if (!body || typeof body !== "object") return [];
  if (body.kind === "document") {
    return [{ op: "replace", path: "", value: cloneJson(body.document) }];
  }
  if (body.kind === "patch") {
    return cloneJson((body.patch ?? []) as JsonPatch);
  }
  return [];
}

export function previewJsonPatch(
  authored: unknown,
  ops: readonly JsonPatchOp[],
  options: PreviewOptions = {}
): PatchPreview {
  const clonedOps = cloneJson([...ops]) as JsonPatchOp[];
  const dirty = options.dirty === true;
  const revision = options.revision ?? 0;
  const changes: PatchChange[] = [];
  const conflicts: PatchConflict[] = [];
  let working: unknown = cloneJson(authored);

  for (const op of clonedOps) {
    const found = getAtPointer(working, op.path);
    if (op.op === "test") {
      const expected = (op as { value: unknown }).value;
      if (!found.exists || !jsonEqual(found.value, expected)) {
        conflicts.push({
          path: op.path,
          reason: "test-failed",
          message: `test failed at ${op.path}`,
          blocking: true,
          current: found.exists ? found.value : undefined,
          expected,
        });
        return finish(clonedOps, revision, dirty, changes, conflicts, null, options.source);
      }
      continue;
    }

    const nextValue = op.op === "remove" ? undefined : (op as { value: unknown }).value;
    if (op.op === "replace" || op.op === "remove") {
      const missingRoot = op.path !== "" && !found.exists;
      if (missingRoot) {
        conflicts.push({
          path: op.path,
          reason: "missing-target",
          message: `${op.op} failed: ${op.path} does not exist`,
          blocking: true,
          current: undefined,
        });
        return finish(clonedOps, revision, dirty, changes, conflicts, null, options.source);
      }
      if (
        op.op === "replace" &&
        found.exists &&
        dirty &&
        !jsonEqual(found.value, nextValue)
      ) {
        conflicts.push({
          path: op.path,
          reason: "overwrite",
          message: `replace at ${op.path} would overwrite an unsaved value`,
          blocking: false,
          current: found.value,
          expected: nextValue,
        });
      }
    }

    changes.push({
      path: op.path,
      op: op.op,
      from: found.exists ? found.value : undefined,
      to: nextValue,
      exists: found.exists,
    });

    try {
      working = applyJsonPatch(working, [op]);
    } catch (err) {
      const message = err instanceof JsonPatchError ? err.message : String(err);
      conflicts.push({
        path: op.path,
        reason: "apply-failed",
        message,
        blocking: true,
        current: found.exists ? found.value : undefined,
      });
      return finish(clonedOps, revision, dirty, changes, conflicts, null, options.source);
    }
  }

  return finish(clonedOps, revision, dirty, changes, conflicts, working, options.source);
}

export function previewDocumentPatch(
  document: SimulationDocument,
  ops: readonly JsonPatchOp[],
  source: PatchPreviewSource | null = null
): PatchPreview {
  return previewJsonPatch(document.authored, ops, {
    dirty: document.dirty,
    revision: document.revision,
    source,
  });
}

/**
 * Apply a previously previewed patch through DocumentStore. Refuses blocking
 * conflicts and stale previews. Never writes except via `dispatch({type:"patch"})`.
 */
export function applyPreviewedPatch(
  store: DocumentStore,
  preview: PatchPreview
): SimulationDocument {
  const state = store.getState();
  if (preview.revision !== state.revision) {
    throw new PatchPreviewError(
      `stale preview: document revision ${state.revision} != ${preview.revision}`
    );
  }
  if (!preview.canApply) {
    throw new PatchPreviewError("preview has blocking conflicts");
  }
  if (preview.ops.length === 0) return state;
  return store.dispatch({ type: "patch", ops: preview.ops });
}

export function renderPatchPreview(
  preview: PatchPreview,
  container: HTMLElement,
  options: {
    onApply?: (preview: PatchPreview) => void;
    onCancel?: () => void;
  } = {}
): void {
  container.replaceChildren();
  const root = document.createElement("section");
  root.className = "patch-preview";
  root.setAttribute("data-patch-preview", "");
  root.setAttribute("aria-label", "Patch preview");

  const heading = document.createElement("h2");
  heading.textContent = "Review changes";
  root.appendChild(heading);

  const intro = document.createElement("p");
  intro.className = "patch-preview-intro";
  intro.textContent = preview.canApply
    ? "These JSON Patch operations will be applied to the document if you confirm."
    : "This patch cannot be applied until blocking conflicts are resolved.";
  root.appendChild(intro);

  const changes = document.createElement("ul");
  changes.setAttribute("data-patch-preview-changes", "");
  if (preview.changes.length === 0) {
    const empty = document.createElement("li");
    empty.textContent = "No document changes.";
    changes.appendChild(empty);
  } else {
    for (const change of preview.changes) {
      const item = document.createElement("li");
      item.setAttribute("data-path", change.path);
      item.setAttribute("data-op", change.op);
      item.textContent = formatChange(change);
      changes.appendChild(item);
    }
  }
  root.appendChild(changes);

  if (preview.conflicts.length > 0) {
    const conflicts = document.createElement("ul");
    conflicts.setAttribute("data-patch-preview-conflicts", "");
    for (const conflict of preview.conflicts) {
      const item = document.createElement("li");
      item.setAttribute("data-conflict-reason", conflict.reason);
      item.setAttribute("data-blocking", String(conflict.blocking));
      item.textContent = conflict.message;
      conflicts.appendChild(item);
    }
    root.appendChild(conflicts);
  }

  const actions = document.createElement("div");
  actions.className = "patch-preview-actions";
  const apply = document.createElement("button");
  apply.type = "button";
  apply.className = "nw-button nw-button--primary";
  apply.setAttribute("data-patch-preview-apply", "");
  apply.textContent = "Apply patch";
  apply.disabled = !preview.canApply;
  apply.addEventListener("click", () => {
    if (!preview.canApply) return;
    options.onApply?.(preview);
  });
  actions.appendChild(apply);

  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "nw-button nw-button--quiet";
  cancel.setAttribute("data-patch-preview-cancel", "");
  cancel.textContent = "Cancel";
  cancel.addEventListener("click", () => options.onCancel?.());
  actions.appendChild(cancel);
  root.appendChild(actions);

  container.appendChild(root);
}

export function catalogUnknownDiagnostic(
  catalogId: string,
  revision: string,
  current: unknown,
  pointer = ""
): Diagnostic {
  return {
    code: "catalog.unknown_value",
    message:
      revision.length > 0
        ? `Existing value is not in catalog ${catalogId} (revision ${revision}); it was not replaced.`
        : `Existing value is not in catalog ${catalogId}; it was not replaced.`,
    pointer,
    normalized_pointer: null,
    severity: "warning",
    source: "provider",
    span: null,
    fixes: [],
    details: { catalog_id: catalogId, revision, value: current },
  };
}

function finish(
  ops: JsonPatchOp[],
  revision: number,
  dirty: boolean,
  changes: PatchChange[],
  conflicts: PatchConflict[],
  nextAuthored: unknown | null,
  source: PatchPreviewSource | null | undefined
): PatchPreview {
  return {
    ops,
    revision,
    dirty,
    changes,
    conflicts,
    nextAuthored,
    canApply: nextAuthored !== null && conflicts.every((conflict) => !conflict.blocking),
    source: source ?? null,
  };
}

function formatChange(change: PatchChange): string {
  const path = change.path || "/";
  if (change.op === "remove") {
    return `${path}: ${stringifyPreview(change.from)} → (removed)`;
  }
  if (!change.exists) {
    return `${path}: (absent) → ${stringifyPreview(change.to)}`;
  }
  return `${path}: ${stringifyPreview(change.from)} → ${stringifyPreview(change.to)}`;
}

function stringifyPreview(value: unknown): string {
  if (typeof value === "string") return JSON.stringify(value);
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}
