/**
 * RFC 6901 JSON Pointer helpers for the schema editor.
 *
 * Instance locations, diagnostic binding, and emitted JSON Patch paths all use
 * this encoding. Dotted FieldSpec paths are not accepted here.
 */

import {
  applyJsonPatch,
  cloneJson,
  type JsonPatchOp,
} from "../platform/document_store.ts";

export class SchemaPointerError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "SchemaPointerError";
  }
}

export function escapePointerToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

export function unescapePointerToken(token: string): string {
  let index = token.indexOf("~");
  while (index !== -1) {
    const next = token[index + 1];
    if (next !== "0" && next !== "1") {
      throw new SchemaPointerError(
        `invalid escape in reference token ${JSON.stringify(token)}: '~' must be followed by '0' or '1'`
      );
    }
    index = token.indexOf("~", index + 2);
  }
  return token.replace(/~1/g, "/").replace(/~0/g, "~");
}

export function parsePointer(pointer: string): string[] {
  if (pointer === "" || pointer === "/") return [];
  if (!pointer.startsWith("/")) {
    throw new SchemaPointerError(
      `JSON Pointer must be empty or start with '/', got ${JSON.stringify(pointer)}`
    );
  }
  return pointer.slice(1).split("/").map(unescapePointerToken);
}

export function formatPointer(tokens: Iterable<string>): string {
  let out = "";
  for (const token of tokens) {
    out += `/${escapePointerToken(token)}`;
  }
  return out;
}

export function joinPointer(parent: string, token: string): string {
  const base = parent === "/" ? "" : parent;
  return `${base}/${escapePointerToken(token)}`;
}

export function parentPointer(pointer: string): string | null {
  const tokens = parsePointer(pointer);
  if (tokens.length === 0) return null;
  return formatPointer(tokens.slice(0, -1));
}

export function pointerAncestors(pointer: string): string[] {
  const tokens = parsePointer(pointer);
  const out: string[] = [formatPointer(tokens)];
  for (let i = tokens.length - 1; i >= 0; i -= 1) {
    out.push(formatPointer(tokens.slice(0, i)));
  }
  return out;
}

export function hasChild(container: unknown, token: string): boolean {
  if (Array.isArray(container)) {
    if (token === "-") return false;
    if (!/^(0|[1-9][0-9]*)$/.test(token)) return false;
    const index = Number(token);
    return index >= 0 && index < container.length;
  }
  if (container !== null && typeof container === "object") {
    return Object.prototype.hasOwnProperty.call(container, token);
  }
  return false;
}

export function getAtPointer(
  document: unknown,
  pointer: string
): { exists: boolean; value: unknown } {
  const tokens = parsePointer(pointer);
  let current: unknown = document;
  for (const token of tokens) {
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

function wrapRemainder(tokens: string[], value: unknown): unknown {
  let current = value;
  for (let i = tokens.length - 1; i >= 0; i -= 1) {
    current = { [tokens[i] as string]: current };
  }
  return current;
}

/**
 * JSON Patch ops that set `pointer` to `value` without requiring the caller to
 * pre-create intermediate objects. Array slots are only addressed when the
 * parent array already exists.
 */
export function patchesToSet(
  document: unknown,
  pointer: string,
  value: unknown
): JsonPatchOp[] {
  const tokens = parsePointer(pointer);
  if (tokens.length === 0) {
    return [{ op: "replace", path: "", value: cloneJson(value) }];
  }

  let current: unknown = document;
  let path = "";
  for (let i = 0; i < tokens.length; i += 1) {
    const token = tokens[i] as string;
    const nextPath = joinPointer(path, token);
    const last = i === tokens.length - 1;
    const exists = hasChild(current, token);

    if (path !== "" && (current === null || typeof current !== "object")) {
      return [{ op: "replace", path, value: wrapRemainder(tokens.slice(i), cloneJson(value)) }];
    }
    if (last) {
      if (exists) return [{ op: "replace", path: nextPath, value: cloneJson(value) }];
      if (Array.isArray(current) && token === "-") {
        return [{ op: "add", path: nextPath, value: cloneJson(value) }];
      }
      return [{ op: "add", path: nextPath, value: cloneJson(value) }];
    }

    if (!exists) {
      const nested = wrapRemainder(tokens.slice(i + 1), cloneJson(value));
      if (current === null || typeof current !== "object") {
        const replacement = wrapRemainder(tokens.slice(i), cloneJson(value));
        return [{ op: path === "" ? "replace" : "replace", path, value: replacement }];
      }
      return [{ op: "add", path: nextPath, value: nested }];
    }

    if (Array.isArray(current)) {
      current = current[Number(token)];
    } else {
      current = (current as Record<string, unknown>)[token];
    }
    path = nextPath;
  }
  return [{ op: "replace", path: pointer, value: cloneJson(value) }];
}

export function patchesToRemove(document: unknown, pointer: string): JsonPatchOp[] {
  const found = getAtPointer(document, pointer);
  if (!found.exists) return [];
  if (parsePointer(pointer).length === 0) {
    throw new SchemaPointerError("cannot remove the root document");
  }
  return [{ op: "remove", path: pointer }];
}

export function applyPatches(document: unknown, ops: JsonPatchOp[]): unknown {
  return applyJsonPatch(cloneJson(document), ops);
}

export function controlIdFromPointer(pointer: string): string {
  if (pointer === "" || pointer === "/") return "nw-schema-root";
  return `nw-schema${pointer.replace(/~/g, "_0").replace(/\//g, "_1")}`;
}

export function describedByIdFromPointer(pointer: string): string {
  return `${controlIdFromPointer(pointer)}-desc`;
}

export function messageIdFromPointer(pointer: string): string {
  return `${controlIdFromPointer(pointer)}-msg`;
}
