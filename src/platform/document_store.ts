/**
 * Immutable SimulationDocument store.
 *
 * Authored JSON is the only editable tree. Guided and expert editors share it.
 * Evaluate updates diagnostics / normalized / ui-state and must not rewrite
 * authored. Association (`appId`) lives on the document, not inside YAML.
 */

import type {
  Diagnostic,
  DocumentEnvelope,
  DocumentSource,
  EvaluationResult,
  JsonPatch,
  MigrationResult,
  SemanticVersion,
  SuggestedFix,
  UiStateRef,
} from "./api.generated.ts";
import type { AppId } from "./app_catalog.ts";
import type { MeshFacts } from "../types.ts";

export type JsonValue =
  | null
  | boolean
  | number
  | string
  | JsonValue[]
  | { [key: string]: JsonValue };

export type JsonPatchOp = JsonPatch[number];

export interface SimulationDocument {
  appId: AppId | null;
  schemaId: string;
  schemaVersion: SemanticVersion | null;
  sourcePath: string | null;
  source: DocumentSource | null;
  authored: unknown;
  normalized: unknown;
  rendered: string | null;
  diagnostics: Diagnostic[];
  suggestedFixes: SuggestedFix[];
  uiState: UiStateRef[];
  valid: boolean | null;
  dirty: boolean;
  revision: number;
  providerRevision: string;
  evaluationRevision: number;
  migration: MigrationResult | null;
  mesh: MeshFacts | null;
}

export type DocumentAction =
  | { type: "replace"; document: SimulationDocument }
  | { type: "patch"; ops: JsonPatchOp[] }
  | { type: "evaluate"; result: EvaluationResult }
  | { type: "migrate"; result: MigrationResult }
  | { type: "saved"; path: string; rendered: string; source?: DocumentSource | null }
  | { type: "close" };

export class JsonPatchError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "JsonPatchError";
  }
}

export function createEmptyDocument(): SimulationDocument {
  return {
    appId: null,
    schemaId: "",
    schemaVersion: null,
    sourcePath: null,
    source: null,
    authored: {},
    normalized: null,
    rendered: null,
    diagnostics: [],
    suggestedFixes: [],
    uiState: [],
    valid: null,
    dirty: false,
    revision: 0,
    providerRevision: "",
    evaluationRevision: 0,
    migration: null,
    mesh: null,
  };
}

export function documentFromEnvelope(
  envelope: DocumentEnvelope,
  extras: Partial<SimulationDocument> = {}
): SimulationDocument {
  return {
    ...createEmptyDocument(),
    appId: envelope.app_id,
    schemaId: envelope.schema_id,
    schemaVersion: envelope.schema_version ?? null,
    authored: cloneJson(envelope.authored),
    normalized: envelope.normalized === undefined ? null : cloneJson(envelope.normalized),
    source: envelope.source ?? null,
    sourcePath: envelope.source?.path ? envelope.source.path : extras.sourcePath ?? null,
    providerRevision: envelope.provider_revision ?? "",
    ...extras,
  };
}

export function toDocumentEnvelopeInput(document: SimulationDocument): {
  app_id: string;
  authored: unknown;
  normalized?: unknown;
  provider_revision: string;
  schema_id: string;
  schema_version: SemanticVersion;
  source?: DocumentSource | null;
} {
  return {
    app_id: document.appId ?? "",
    authored: document.authored,
    normalized: document.normalized ?? undefined,
    provider_revision: document.providerRevision,
    schema_id: document.schemaId,
    schema_version: document.schemaVersion ?? { major: 0, minor: 0, patch: 0 },
    source: document.source,
  };
}

export interface DocumentStore {
  getState(): SimulationDocument;
  dispatch(action: DocumentAction): SimulationDocument;
  /** Called after every action; returns the way to stop. */
  subscribe(listener: () => void): () => void;
}

export function createDocumentStore(initial?: SimulationDocument): DocumentStore {
  let state = initial ? cloneDocument(initial) : createEmptyDocument();
  const listeners = new Set<() => void>();
  return {
    getState: () => state,
    dispatch(action: DocumentAction): SimulationDocument {
      state = reduceDocument(state, action);
      for (const listener of listeners) listener();
      return state;
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
  };
}

export function reduceDocument(
  state: SimulationDocument,
  action: DocumentAction
): SimulationDocument {
  switch (action.type) {
    case "replace": {
      const next = cloneDocument(action.document);
      next.revision = state.revision + 1;
      // The last check was about other content.
      if (next.valid === state.valid && !jsonEqual(next.authored, state.authored)) next.valid = null;
      return next;
    }
    case "patch": {
      const authored = applyJsonPatch(cloneJson(state.authored), action.ops);
      return {
        ...cloneDocument(state),
        authored,
        dirty: true,
        valid: null,
        revision: state.revision + 1,
        rendered: null,
      };
    }
    case "evaluate": {
      const result = action.result;
      const envelope = result.document;
      return {
        ...cloneDocument(state),
        // Authored is the only editable truth — evaluation must not rewrite it.
        authored: cloneJson(state.authored),
        normalized:
          envelope?.normalized === undefined ? state.normalized : cloneJson(envelope.normalized),
        diagnostics: cloneJson(result.diagnostics ?? []),
        suggestedFixes: cloneJson(result.suggested_fixes ?? []),
        uiState: cloneJson(result.ui_state ?? []),
        valid: result.valid,
        providerRevision: envelope?.provider_revision ?? state.providerRevision,
        schemaId: envelope?.schema_id || state.schemaId,
        schemaVersion: envelope?.schema_version ?? state.schemaVersion,
        evaluationRevision: state.evaluationRevision + 1,
        revision: state.revision + 1,
      };
    }
    case "migrate": {
      const result = action.result;
      const base: SimulationDocument = {
        ...cloneDocument(state),
        migration: cloneJson(result),
        revision: state.revision + 1,
      };
      if (result.outcome === "unsupported" || result.document == null) {
        return base;
      }
      const migrated = documentFromEnvelope(result.document, {
        dirty: result.outcome === "migrated",
        migration: cloneJson(result),
        revision: state.revision + 1,
        mesh: null,
      });
      return migrated;
    }
    case "saved": {
      const source: DocumentSource = action.source ?? {
        format: sourceFormatFromPath(action.path),
        path: action.path,
        byte_length: utf8Length(action.rendered),
        sha256: "",
      };
      return {
        ...cloneDocument(state),
        dirty: false,
        sourcePath: action.path,
        source,
        rendered: action.rendered,
        revision: state.revision + 1,
      };
    }
    case "close":
      // A lower revision could match an evaluation that is still running for the closed document.
      return { ...createEmptyDocument(), revision: state.revision + 1 };
    default:
      return state;
  }
}

/** Convert a form-renderer `/`-path or dotted path into an RFC 6901 pointer. */
export function toJsonPointer(path: string): string {
  if (path === "") return "";
  if (path.startsWith("/")) return path;
  const segments = path.includes("/") ? path.split("/") : path.split(".");
  return `/${segments.map(escapePointerToken).join("/")}`;
}

export function applyJsonPatch(document: unknown, ops: JsonPatchOp[]): unknown {
  let current = cloneJson(document);
  for (const op of ops) {
    current = applyOp(current, op);
  }
  return current;
}

function applyOp(document: unknown, op: JsonPatchOp): unknown {
  const kind = op.op;
  if (kind !== "add" && kind !== "remove" && kind !== "replace" && kind !== "test") {
    throw new JsonPatchError(`unsupported JSON Patch op ${(op as { op: string }).op}`);
  }
  const pointer = parsePointer(op.path);
  if (kind === "test") {
    const found = getAtPointer(document, pointer);
    if (!found.exists) {
      throw new JsonPatchError(`test failed: ${op.path} does not exist`);
    }
    if (!jsonEqual(found.value, (op as { value: unknown }).value)) {
      throw new JsonPatchError(`test failed: ${op.path} does not match`);
    }
    return document;
  }
  if (pointer.length === 0) {
    if (kind === "remove") {
      throw new JsonPatchError("cannot remove the root document");
    }
    return cloneJson((op as { value: unknown }).value);
  }
  return mutateAt(document, pointer, kind, op);
}

function mutateAt(
  document: unknown,
  pointer: string[],
  kind: "add" | "remove" | "replace",
  op: JsonPatchOp
): unknown {
  const parentPath = pointer.slice(0, -1);
  const token = pointer[pointer.length - 1] as string;
  const parentFound = getAtPointer(document, parentPath);
  if (!parentFound.exists) {
    throw new JsonPatchError(`parent of ${op.path} does not exist`);
  }
  const parent = parentFound.value;
  if (Array.isArray(parent)) {
    const next = parent.slice();
    if (kind === "add" && token === "-") {
      next.push(cloneJson((op as { value: unknown }).value));
      return setAtPointer(document, parentPath, next);
    }
    const index = parseArrayIndex(token, next.length, kind);
    if (kind === "remove") {
      if (index >= next.length) throw new JsonPatchError(`remove failed: ${op.path}`);
      next.splice(index, 1);
    } else if (kind === "replace") {
      if (index >= next.length) throw new JsonPatchError(`replace failed: ${op.path}`);
      next[index] = cloneJson((op as { value: unknown }).value);
    } else {
      if (index > next.length) throw new JsonPatchError(`add failed: ${op.path}`);
      next.splice(index, 0, cloneJson((op as { value: unknown }).value));
    }
    return setAtPointer(document, parentPath, next);
  }
  if (parent !== null && typeof parent === "object") {
    const obj = { ...(parent as Record<string, unknown>) };
    if (kind === "remove") {
      if (!Object.prototype.hasOwnProperty.call(obj, token)) {
        throw new JsonPatchError(`remove failed: ${op.path}`);
      }
      delete obj[token];
    } else if (kind === "replace") {
      if (!Object.prototype.hasOwnProperty.call(obj, token)) {
        throw new JsonPatchError(`replace failed: ${op.path}`);
      }
      obj[token] = cloneJson((op as { value: unknown }).value);
    } else {
      obj[token] = cloneJson((op as { value: unknown }).value);
    }
    return setAtPointer(document, parentPath, obj);
  }
  throw new JsonPatchError(`cannot apply ${kind} at ${op.path}`);
}

function parseArrayIndex(token: string, length: number, kind: "add" | "remove" | "replace"): number {
  if (!/^(0|[1-9][0-9]*)$/.test(token)) {
    throw new JsonPatchError(`invalid array index ${token}`);
  }
  const index = Number(token);
  if (kind === "add") {
    if (index < 0 || index > length) throw new JsonPatchError(`array index ${token} out of range`);
  } else if (index < 0 || index >= length) {
    throw new JsonPatchError(`array index ${token} out of range`);
  }
  return index;
}

function parsePointer(path: string): string[] {
  if (path === "") return [];
  if (!path.startsWith("/")) {
    throw new JsonPatchError(`JSON Pointer must be empty or start with /: ${path}`);
  }
  return path
    .slice(1)
    .split("/")
    .map((token) => token.replace(/~1/g, "/").replace(/~0/g, "~"));
}

function escapePointerToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

function getAtPointer(
  document: unknown,
  pointer: string[]
): { exists: boolean; value: unknown } {
  let current: unknown = document;
  for (const token of pointer) {
    if (Array.isArray(current)) {
      if (!/^(0|[1-9][0-9]*)$/.test(token)) return { exists: false, value: undefined };
      const index = Number(token);
      if (index < 0 || index >= current.length) return { exists: false, value: undefined };
      current = current[index];
      continue;
    }
    if (current === null || typeof current !== "object") {
      return { exists: false, value: undefined };
    }
    const obj = current as Record<string, unknown>;
    if (!Object.prototype.hasOwnProperty.call(obj, token)) {
      return { exists: false, value: undefined };
    }
    current = obj[token];
  }
  return { exists: true, value: current };
}

function setAtPointer(document: unknown, pointer: string[], value: unknown): unknown {
  if (pointer.length === 0) return value;
  const root = cloneJson(document);
  let current: unknown = root;
  for (let i = 0; i < pointer.length - 1; i += 1) {
    const token = pointer[i] as string;
    if (Array.isArray(current)) {
      current = current[Number(token)];
    } else {
      current = (current as Record<string, unknown>)[token];
    }
  }
  const last = pointer[pointer.length - 1] as string;
  if (Array.isArray(current)) {
    current[Number(last)] = value;
  } else {
    (current as Record<string, unknown>)[last] = value;
  }
  return root;
}

export function jsonEqual(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (typeof left !== typeof right) return false;
  if (left === null || right === null) return left === right;
  if (Array.isArray(left) || Array.isArray(right)) {
    if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) {
      return false;
    }
    return left.every((item, i) => jsonEqual(item, right[i]));
  }
  if (typeof left === "object" && typeof right === "object") {
    const a = left as Record<string, unknown>;
    const b = right as Record<string, unknown>;
    const keys = Object.keys(a);
    if (keys.length !== Object.keys(b).length) return false;
    return keys.every((key) => Object.prototype.hasOwnProperty.call(b, key) && jsonEqual(a[key], b[key]));
  }
  return false;
}

export function cloneJson<T>(value: T): T {
  return structuredClone(value);
}

function cloneDocument(document: SimulationDocument): SimulationDocument {
  return cloneJson(document);
}

export function sourceFormatFromPath(path: string): "yaml" | "json" {
  const lower = path.toLowerCase();
  if (lower.endsWith(".json")) return "json";
  return "yaml";
}

export function utf8Length(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function asFormState(authored: unknown): { [key: string]: unknown } {
  if (authored !== null && typeof authored === "object" && !Array.isArray(authored)) {
    return authored as { [key: string]: unknown };
  }
  return {};
}
