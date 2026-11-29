/** RFC 6901 JSON Pointer helpers for authoring bindings and conditions. */

const MISSING = Symbol("missing");
const ABSENT = Symbol("absent");

export class PointerError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "PointerError";
  }
}

export function unescapePointerToken(token: string): string {
  let index = token.indexOf("~");
  while (index !== -1) {
    const next = token[index + 1];
    if (next !== "0" && next !== "1") {
      throw new PointerError(
        `invalid escape in reference token ${JSON.stringify(token)}: '~' must be followed by '0' or '1'`
      );
    }
    index = token.indexOf("~", index + 2);
  }
  return token.replace(/~1/g, "/").replace(/~0/g, "~");
}

export function parsePointer(pointer: string): string[] {
  if (pointer === "") return [];
  if (!pointer.startsWith("/")) {
    const hint = pointer.includes(".") ? " — this looks like a legacy dotted path" : "";
    throw new PointerError(
      `JSON Pointer must be empty or start with '/', got ${JSON.stringify(pointer)}${hint}`
    );
  }
  return pointer.slice(1).split("/").map(unescapePointerToken);
}

export function validateJsonPointer(pointer: string): string {
  parsePointer(pointer);
  return pointer;
}

export function pointerExists(document: unknown, pointer: string): boolean {
  return resolvePointer(document, pointer, ABSENT) !== ABSENT;
}

export function resolvePointer(
  document: unknown,
  pointer: string,
  defaultValue: unknown = MISSING
): unknown {
  const tokens = parsePointer(pointer);
  let node: unknown = document;
  for (const token of tokens) {
    if (Array.isArray(node)) {
      if (!/^(0|[1-9][0-9]*)$/.test(token)) {
        if (defaultValue !== MISSING) return defaultValue;
        throw new PointerError(`array index must be a decimal integer, got ${JSON.stringify(token)}`);
      }
      const index = Number(token);
      if (index < 0 || index >= node.length) {
        if (defaultValue !== MISSING) return defaultValue;
        throw new PointerError(`array index ${index} is out of range`);
      }
      node = node[index];
      continue;
    }
    if (node === null || typeof node !== "object") {
      if (defaultValue !== MISSING) return defaultValue;
      throw new PointerError(`cannot descend into ${typeof node}`);
    }
    const obj = node as Record<string, unknown>;
    if (!Object.prototype.hasOwnProperty.call(obj, token)) {
      if (defaultValue !== MISSING) return defaultValue;
      throw new PointerError(`object has no member ${JSON.stringify(token)}`);
    }
    node = obj[token];
  }
  return node;
}

export function assignPointer(document: unknown, pointer: string, value: unknown): unknown {
  const tokens = parsePointer(pointer);
  if (tokens.length === 0) return cloneJson(value);
  const root =
    document !== null && typeof document === "object" && !Array.isArray(document)
      ? cloneJson(document)
      : {};
  let cursor: Record<string, unknown> | unknown[] = root as Record<string, unknown>;
  for (let i = 0; i < tokens.length - 1; i += 1) {
    const token = tokens[i] as string;
    if (Array.isArray(cursor)) {
      const index = Number(token);
      const next = cursor[index];
      if (next === null || typeof next !== "object") {
        cursor[index] = {};
      } else {
        cursor[index] = Array.isArray(next) ? next.slice() : { ...(next as Record<string, unknown>) };
      }
      cursor = cursor[index] as Record<string, unknown> | unknown[];
      continue;
    }
    const obj = cursor;
    const next = obj[token];
    if (next === null || typeof next !== "object") {
      obj[token] = {};
    } else {
      obj[token] = Array.isArray(next) ? next.slice() : { ...(next as Record<string, unknown>) };
    }
    cursor = obj[token] as Record<string, unknown> | unknown[];
  }
  const last = tokens[tokens.length - 1] as string;
  if (Array.isArray(cursor)) {
    cursor[Number(last)] = cloneJson(value);
  } else {
    cursor[last] = cloneJson(value);
  }
  return root;
}

export const POINTER_ABSENT = ABSENT;

function cloneJson<T>(value: T): T {
  return structuredClone(value);
}
