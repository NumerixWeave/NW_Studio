/**
 * Experimental options, read from the markers a provider puts in its JSON Schema.
 *
 * `maturity: "experimental"` marks a whole field, `experimental_values: [...]` marks single
 * values of a stable field. A document that uses either needs `allow_experimental: true` at
 * its top level. The provider's validation stays authoritative; this module only informs.
 */

import { jsonEqual } from "../platform/document_store.ts";
import { formatPointer, parsePointer } from "./schema_pointer.ts";
import { resolveSchema } from "./schema_resolver.ts";
import type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";

/** Top-level field that permits experimental options; the same name in every provider schema. */
export const OPT_IN_FIELD = "allow_experimental";
/** Pointer token that stands for any index of a list or any key of a map. */
export const ANY_TOKEN = "*";

/** Deeper nesting only occurs in schemas that refer to themselves. */
const MAX_DEPTH = 32;

export interface ExperimentalOption {
  /** Pointer with `*` for list positions and map keys. */
  pointer: string;
  description: string;
  /** Empty when the whole field is experimental. */
  values: unknown[];
}

export interface ExperimentalUse {
  pointer: string;
  /** Set when a single value of a stable field is experimental. */
  value?: unknown;
}

export function isExperimentalField(schema: JsonSchemaObject): boolean {
  return schema["maturity"] === "experimental";
}

export function experimentalValues(schema: JsonSchemaObject): unknown[] {
  const values = schema["experimental_values"];
  return Array.isArray(values) ? values : [];
}

export function hasOptIn(root: JsonSchema): boolean {
  return expand(root, root).some((node) => node.properties?.[OPT_IN_FIELD] !== undefined);
}

const listed = new WeakMap<JsonSchemaObject, readonly ExperimentalOption[]>();

/** Every marked field of the schema, in schema order. Provider schemas do not change once loaded. */
export function listExperimentalOptions(root: JsonSchema): readonly ExperimentalOption[] {
  if (typeof root !== "object") return [];
  const known = listed.get(root) ?? collectOptions(root);
  listed.set(root, known);
  return known;
}

function collectOptions(root: JsonSchema): ExperimentalOption[] {
  const found = new Map<string, ExperimentalOption>();

  function visit(schema: JsonSchema, tokens: string[], stack: readonly JsonSchemaObject[]): void {
    if (stack.length > MAX_DEPTH) return;
    for (const node of expand(root, schema)) {
      if (stack.includes(node)) continue;
      const inner = [...stack, node];
      for (const [name, child] of Object.entries(node.properties ?? {})) {
        const path = [...tokens, name];
        const mark = markerOf(root, child);
        if (mark) {
          const pointer = formatPointer(path);
          if (!found.has(pointer)) found.set(pointer, { pointer, ...mark });
        }
        // Everything below an experimental field is experimental as well.
        if (!mark || mark.values.length > 0) visit(child, path, inner);
      }
      for (const child of itemSchemas(node)) visit(child, [...tokens, ANY_TOKEN], inner);
    }
  }

  visit(root, [], []);
  return [...found.values()];
}

/** Experimental options that a document sets away from their default. */
export function experimentalUses(root: JsonSchema, document: unknown): ExperimentalUse[] {
  const found = new Map<string, ExperimentalUse>();

  function visit(schemas: readonly JsonSchema[], value: unknown, tokens: string[]): void {
    if (value === null || typeof value !== "object") return;
    const nodes = schemas.flatMap((schema) => expand(root, schema));
    for (const [key, child] of Object.entries(value)) {
      const path = [...tokens, key];
      const pointer = formatPointer(path);
      const children = Array.isArray(value)
        ? nodes.flatMap((node) => elementSchemas(node, Number(key)))
        : nodes.flatMap((node) => propertySchemas(node, key));
      let stop = false;
      for (const schema of children) {
        const mark = markerOf(root, schema);
        if (!mark) continue;
        if (mark.values.length === 0) {
          stop = true;
          if (differsFromDefault(schema, child)) found.set(pointer, { pointer });
          continue;
        }
        for (const item of Array.isArray(child) ? child : [child]) {
          if (mark.values.some((marked) => jsonEqual(marked, item))) {
            found.set(pointer, { pointer, value: item });
          }
        }
      }
      if (!stop) visit(children, child, path);
    }
  }

  visit([root], document, []);
  return [...found.values()];
}

/** Whether a concrete document pointer is an instance of an option's pointer. */
export function matchesOption(option: string, pointer: string): boolean {
  const left = parsePointer(option);
  const right = parsePointer(pointer);
  return left.length === right.length && left.every((token, i) => token === ANY_TOKEN || token === right[i]);
}

function differsFromDefault(schema: JsonSchema, value: unknown): boolean {
  if (typeof schema !== "object") return true;
  if (Object.prototype.hasOwnProperty.call(schema, "default")) return !jsonEqual(schema.default, value);
  // A default built at run time is not in the schema; an empty value then counts as unset.
  if (value === null || value === undefined) return false;
  if (typeof value === "object") return Object.keys(value).length > 0;
  return true;
}

function markerOf(root: JsonSchema, schema: JsonSchema): Omit<ExperimentalOption, "pointer"> | null {
  const nodes = [...(typeof schema === "object" ? [schema] : []), ...expand(root, schema)];
  const description = nodes.find((node) => typeof node.description === "string")?.description ?? "";
  if (nodes.some(isExperimentalField)) return { description, values: [] };
  const values = nodes.flatMap(experimentalValues);
  return values.length > 0 ? { description, values: [...new Set(values)] } : null;
}

export interface ChildSchema {
  /** Property name, or `ANY_TOKEN` for the items of a list and the values of a map. */
  name: string;
  schema: JsonSchema;
  title: string;
  description: string;
  /** The object that declares the child; it repeats when a schema refers to itself. */
  owner: JsonSchemaObject;
}

/** The fields directly below a schema, through references and the branches of its unions. */
export function childSchemas(root: JsonSchema, schema: JsonSchema): ChildSchema[] {
  return expand(root, schema).flatMap((owner) => [
    ...Object.entries(owner.properties ?? {}).map(([name, child]) => {
      const own = typeof child === "object" ? child : {};
      const description = own.description ?? expand(root, child).find((node) => node.description)?.description ?? "";
      return { name, schema: child, title: own.title ?? "", description, owner };
    }),
    ...itemSchemas(owner).map((child) => ({ name: ANY_TOKEN, schema: child, title: "", description: "", owner })),
  ]);
}

function itemSchemas(node: JsonSchemaObject): JsonSchema[] {
  const items = node.items === undefined ? [] : Array.isArray(node.items) ? node.items : [node.items];
  const extra = typeof node.additionalProperties === "object" ? [node.additionalProperties] : [];
  return [...items, ...(node.prefixItems ?? []), ...extra];
}

function elementSchemas(node: JsonSchemaObject, index: number): JsonSchema[] {
  const prefix = node.prefixItems ?? (Array.isArray(node.items) ? node.items : []);
  const fixed = prefix[index];
  if (fixed !== undefined) return [fixed];
  return node.items !== undefined && !Array.isArray(node.items) ? [node.items] : [];
}

function propertySchemas(node: JsonSchemaObject, key: string): JsonSchema[] {
  if (node.properties && Object.prototype.hasOwnProperty.call(node.properties, key)) {
    return [node.properties[key] as JsonSchema];
  }
  return typeof node.additionalProperties === "object" ? [node.additionalProperties] : [];
}

/** The node behind a reference, plus the branches of its unions. */
function expand(root: JsonSchema, schema: JsonSchema): JsonSchemaObject[] {
  const out: JsonSchemaObject[] = [];
  const pending: JsonSchema[] = [schema];
  while (pending.length > 0) {
    let node = pending.shift() as JsonSchema;
    if (typeof node !== "object" || node === null) continue;
    if (typeof node.$ref === "string") {
      const resolved = resolveReference(root, node);
      if (resolved === null) continue;
      node = resolved;
    }
    if (out.includes(node)) continue;
    out.push(node);
    pending.push(...(node.anyOf ?? []), ...(node.oneOf ?? []), ...(node.allOf ?? []));
  }
  return out;
}

/** Look the target up without its siblings, so repeated visits see the same object. */
function resolveReference(root: JsonSchema, node: JsonSchemaObject): JsonSchemaObject | null {
  const resolved = resolveSchema(root, { $ref: node.$ref }, { schemaPointer: "" });
  if (resolved.issues.length > 0 || typeof resolved.schema !== "object") return null;
  return resolved.schema;
}
