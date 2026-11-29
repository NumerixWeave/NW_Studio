/** Resolve the JSON Schema 2020-12 subschema that describes a document pointer. */

import { classifySchema } from "../schema/schema_features.ts";
import { parsePointer } from "../schema/schema_pointer.ts";
import { resolveSchema, type JsonSchema, type JsonSchemaObject } from "../schema/schema_resolver.ts";

export function schemaAtPointer(root: JsonSchema, pointer: string): JsonSchema {
  const tokens = parsePointer(pointer === "/" ? "" : pointer);
  let current: JsonSchema = root;
  for (const token of tokens) {
    const resolved = resolveSchema(root, current, { schemaPointer: "" });
    current = descend(resolved.schema, token);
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

export function editorDocument(value: unknown, schema: JsonSchema): unknown {
  if (value !== undefined) return value;
  const classified = classifySchema(schema, "");
  if (classified.kind === "object" || classified.kind === "map") return {};
  if (classified.kind === "array" || classified.kind === "tuple") return [];
  return null;
}

function descend(schema: JsonSchema, token: string): JsonSchema {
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
  return true;
}

function isIndex(token: string): boolean {
  return /^(0|[1-9][0-9]*)$/.test(token);
}
