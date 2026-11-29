/**
 * Preview and apply provider suggested JSON Patch fixes.
 *
 * Fixes never mutate the document silently: a preview is required, and apply
 * writes only through DocumentStore.patch.
 */

import type { JsonPatch, SuggestedFix } from "./api.generated.ts";
import {
  applyJsonPatch,
  cloneJson,
  jsonEqual,
  type DocumentStore,
  type JsonPatchOp,
  type SimulationDocument,
} from "./document_store.ts";
import type { EvaluationController } from "./evaluation_controller.ts";

export interface FixPreviewEntry {
  op: JsonPatchOp["op"];
  path: string;
  from: unknown;
  to: unknown;
  summary: string;
}

export interface FixPreview {
  revision: number;
  fix: SuggestedFix;
  ops: JsonPatchOp[];
  before: unknown;
  after: unknown;
  entries: FixPreviewEntry[];
  safe: boolean;
  summary: string[];
}

export class FixPreviewError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FixPreviewError";
  }
}

export function previewSuggestedFix(
  document: SimulationDocument,
  fix: SuggestedFix
): FixPreview {
  const ops = (fix.patch ?? []) as JsonPatchOp[];
  if (ops.length === 0) {
    throw new FixPreviewError(`suggested fix "${fix.title}" has no patch operations`);
  }
  const before = cloneJson(document.authored);
  const after = applyJsonPatch(cloneJson(before), ops);
  const entries = ops.map((op) => previewOp(before, op));
  return {
    revision: document.revision,
    fix,
    ops,
    before,
    after,
    entries,
    safe: fix.safe !== false,
    summary: entries.map((entry) => entry.summary),
  };
}

export function formatFixPreview(preview: FixPreview): string {
  const lines = [
    preview.fix.title,
    preview.fix.description?.trim() ? preview.fix.description.trim() : "",
    ...preview.summary,
  ].filter((line) => line.length > 0);
  return lines.join("\n");
}

export function applySuggestedFix(
  store: DocumentStore,
  preview: FixPreview,
  evaluation?: EvaluationController
): SimulationDocument {
  const current = store.getState();
  if (current.revision !== preview.revision) {
    throw new FixPreviewError(
      `suggested fix "${preview.fix.title}" is stale (document revision ${current.revision}, preview ${preview.revision})`
    );
  }
  if (!jsonEqual(current.authored, preview.before)) {
    throw new FixPreviewError(`suggested fix "${preview.fix.title}" no longer matches the authored document`);
  }
  const next = store.dispatch({ type: "patch", ops: preview.ops });
  evaluation?.schedule();
  return next;
}

function previewOp(document: unknown, op: JsonPatchOp): FixPreviewEntry {
  const from = getAtPointer(document, op.path).value;
  let to: unknown = undefined;
  if (op.op === "add" || op.op === "replace" || op.op === "test") {
    to = (op as { value: unknown }).value;
  }
  const fromText = from === undefined ? "(unset)" : stringify(from);
  const toText = op.op === "remove" ? "(removed)" : stringify(to);
  return {
    op: op.op,
    path: op.path,
    from,
    to: op.op === "remove" ? undefined : to,
    summary: `${op.path}: ${fromText} → ${toText}`,
  };
}

function stringify(value: unknown): string {
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function getAtPointer(document: unknown, path: string): { exists: boolean; value: unknown } {
  if (path === "") return { exists: true, value: document };
  if (!path.startsWith("/")) return { exists: false, value: undefined };
  const tokens = path
    .slice(1)
    .split("/")
    .map((token) => token.replace(/~1/g, "/").replace(/~0/g, "~"));
  let current: unknown = document;
  for (const token of tokens) {
    if (Array.isArray(current)) {
      if (!/^(0|[1-9][0-9]*)$/.test(token)) return { exists: false, value: undefined };
      const index = Number(token);
      if (index < 0 || index >= current.length) return { exists: false, value: undefined };
      current = current[index];
      continue;
    }
    if (current === null || typeof current !== "object") return { exists: false, value: undefined };
    const record = current as Record<string, unknown>;
    if (!Object.prototype.hasOwnProperty.call(record, token)) {
      return { exists: false, value: undefined };
    }
    current = record[token];
  }
  return { exists: true, value: current };
}

export type { JsonPatch };
