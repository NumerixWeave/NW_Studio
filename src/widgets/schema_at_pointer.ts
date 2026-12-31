/** Resolve the JSON Schema 2020-12 subschema that describes a document pointer. */

import { jsonEqual } from "../platform/document_store.ts";
import { classifySchema } from "../schema/schema_features.ts";
import { parsePointer } from "../schema/schema_pointer.ts";
import { resolveSchema, type JsonSchema, type JsonSchemaObject } from "../schema/schema_resolver.ts";

/** `start` is the schema that the pointer is relative to; `root` holds the targets of its references. */
export function schemaAtPointer(root: JsonSchema, pointer: string, start: JsonSchema = root): JsonSchema {
  const tokens = parsePointer(pointer === "/" ? "" : pointer);
  let current: JsonSchema = start;
  for (const token of tokens) {
    const resolved = resolveSchema(root, current, { schemaPointer: "" });
    current = descend(root, resolved.schema, token) ?? true;
  }
  return resolveSchema(root, current, { schemaPointer: "" }).schema;
}

export function inferSchema(value: unknown): JsonSchema {
  if (value === null) return { type: "null" };
  if (typeof value === "boolean") return { type: "boolean" };
  if (typeof value === "number") {
    return Number.isInteger(value) ? { type: "integer" } : { type: "number" };
  }
  if (typeof value === "string") return { type: "string" };
  if (Array.isArray(value)) {
    const item = value.length > 0 ? inferSchema(value[0]) : true;
    const nested = value.some((entry) => Array.isArray(entry));
    return nested
      ? { type: "array", items: { type: "array", items: { type: "number" } } }
      : { type: "array", items: item };
  }
  if (value !== null && typeof value === "object") {
    const properties: Record<string, JsonSchema> = {};
    for (const [key, child] of Object.entries(value)) {
      properties[key] = inferSchema(child);
    }
    return { type: "object", properties, additionalProperties: true };
  }
  return true;
}

/** Start value of an editor. An absent value below a document stays absent, which is not null. */
export function editorDocument(value: unknown, schema: JsonSchema, belowDocument = false): unknown {
  if (value !== undefined) return value;
  const classified = classifySchema(schema, "");
  if (classified.kind === "object" || classified.kind === "map") return {};
  if (classified.kind === "array" || classified.kind === "tuple") return [];
  return belowDocument ? undefined : null;
}

/** The schema of one child, or undefined when this schema says nothing about it. */
function descend(root: JsonSchema, schema: JsonSchema, token: string): JsonSchema | undefined {
  if (schema === false) return false;
  if (schema === true) return true;
  const obj = schema as JsonSchemaObject;
  if (obj.properties && Object.prototype.hasOwnProperty.call(obj.properties, token)) {
    return obj.properties[token] as JsonSchema;
  }
  if (Array.isArray(obj.prefixItems) && isIndex(token)) {
    const index = Number(token);
    if (index < obj.prefixItems.length) return obj.prefixItems[index] as JsonSchema;
    if (obj.items !== undefined && !Array.isArray(obj.items)) return obj.items;
    return true;
  }
  if (obj.items !== undefined && !Array.isArray(obj.items) && isIndex(token)) {
    return obj.items;
  }
  if (Array.isArray(obj.items) && isIndex(token)) {
    const index = Number(token);
    if (index < obj.items.length) return obj.items[index] as JsonSchema;
    return true;
  }
  if (obj.additionalProperties !== undefined && obj.additionalProperties !== false) {
    return obj.additionalProperties === true ? true : obj.additionalProperties;
  }
  const children = [...(obj.anyOf ?? []), ...(obj.oneOf ?? [])]
    .map((arm) => descend(root, resolveSchema(root, arm, { schemaPointer: "" }).schema, token))
    .filter((child): child is JsonSchema => child !== undefined);
  return combineChildren(children);
}

/** One schema for a child that several alternatives define, for example a discriminator tag. */
function combineChildren(children: JsonSchema[]): JsonSchema | undefined {
  const [first, ...others] = children;
  if (first === undefined || others.length === 0) return first;
  if (typeof first !== "object" || others.some((child) => typeof child !== "object")) return true;
  const all = children as JsonSchemaObject[];
  const literals = all.map((child) => ("const" in child ? [child.const] : child.enum));
  const { title, description } = first;
  const label = { ...(title ? { title } : {}), ...(description ? { description } : {}) };
  if (literals.every((values) => values !== undefined)) return { ...label, enum: [...new Set(literals.flat())] };
  if (others.every((child) => jsonEqual(shape(child), shape(first)))) return first;
  const type = first.type;
  if (typeof type === "string" && SCALAR_TYPES.has(type) && all.every((child) => child.type === type)) {
    return { ...label, type };
  }
  return { ...label, anyOf: children };
}

const SCALAR_TYPES = new Set(["string", "number", "integer", "boolean"]);

function shape(schema: JsonSchema): unknown {
  if (typeof schema !== "object") return schema;
  const { title: _title, description: _description, default: _default, ...rest } = schema;
  return rest;
}

function isIndex(token: string): boolean {
  return /^(0|[1-9][0-9]*)$/.test(token);
}
