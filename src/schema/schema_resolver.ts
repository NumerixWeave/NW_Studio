/**
 * Local JSON Schema 2020-12 $ref / $defs resolution.
 *
 * Remote refs are never fetched. Cyclic refs that never reach a structured
 * schema fail; recursive types (a $ref back to a structured ancestor) are
 * flagged so the editor can stop expanding empty branches.
 */

import {
  collectUnsupportedKeywords,
  type SchemaCompatibilityIssue,
} from "./schema_features.ts";
import { getAtPointer, parsePointer } from "./schema_pointer.ts";
import type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";

export type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";

export class SchemaResolveError extends Error {
  readonly issues: SchemaCompatibilityIssue[];

  constructor(message: string, issues: SchemaCompatibilityIssue[] = []) {
    super(message);
    this.name = "SchemaResolveError";
    this.issues = issues;
  }
}

export interface ResolveResult {
  schema: JsonSchema;
  targetPointer: string;
  recursive: boolean;
  issues: SchemaCompatibilityIssue[];
}

export function rootSchemaId(root: JsonSchema): string {
  if (typeof root !== "object" || root === null) return "";
  return typeof root.$id === "string" ? root.$id : "";
}

export function splitSchemaRef(ref: string): { absolute: string; fragment: string } {
  const hash = ref.indexOf("#");
  if (hash === -1) return { absolute: ref, fragment: "" };
  return { absolute: ref.slice(0, hash), fragment: ref.slice(hash + 1) };
}

export function isRemoteRef(ref: string, rootId = ""): boolean {
  const { absolute } = splitSchemaRef(ref);
  if (!absolute) return false;
  const base = rootId.split("#")[0] ?? "";
  if (base && (absolute === base || absolute === rootId)) return false;
  return true;
}

function pointerFromRef(ref: string, root: JsonSchema): string {
  const { absolute, fragment } = splitSchemaRef(ref);
  const rootId = rootSchemaId(root);
  if (isRemoteRef(ref, rootId) || (absolute && absolute !== (rootId.split("#")[0] ?? "") && absolute !== rootId)) {
    throw new SchemaResolveError(`remote $ref is not fetched: ${ref}`, [
      {
        keyword: "$ref",
        pointer: "",
        message: `Remote $ref ${JSON.stringify(ref)} is not fetched. Studio only resolves local fragments.`,
      },
    ]);
  }
  if (fragment && !fragment.startsWith("/")) {
    throw new SchemaResolveError(`plain-name $ref fragment is unsupported: ${ref}`, [
      {
        keyword: "$anchor",
        pointer: "",
        message: `Plain-name $ref fragment ${JSON.stringify(ref)} is not resolved.`,
      },
    ]);
  }
  return fragment === "" ? "" : fragment;
}

function asObject(schema: JsonSchema): JsonSchemaObject | null {
  return typeof schema === "object" && schema !== null ? schema : null;
}

function mergeRequired(a?: string[], b?: string[]): string[] | undefined {
  if (!a && !b) return undefined;
  return [...new Set([...(a ?? []), ...(b ?? [])])];
}

function mergeType(
  a?: string | string[],
  b?: string | string[]
): string | string[] | undefined {
  if (a === undefined) return b;
  if (b === undefined) return a;
  const left = Array.isArray(a) ? a : [a];
  const right = Array.isArray(b) ? b : [b];
  const both = left.filter((t) => right.includes(t));
  if (both.length === 1) return both[0];
  if (both.length === 0) return [...left, ...right];
  return both;
}

function mergeRecord(
  a?: Record<string, JsonSchema>,
  b?: Record<string, JsonSchema>
): Record<string, JsonSchema> | undefined {
  if (!a && !b) return undefined;
  const out: Record<string, JsonSchema> = { ...(a ?? {}) };
  for (const [key, schema] of Object.entries(b ?? {})) {
    out[key] = key in out ? mergeSchemas(out[key] as JsonSchema, schema) : schema;
  }
  return out;
}

/** Intersect two schemas. Boolean false dominates; true is identity. */
export function mergeSchemas(a: JsonSchema, b: JsonSchema): JsonSchema {
  if (a === false || b === false) return false;
  if (a === true) return b;
  if (b === true) return a;
  const left = a;
  const right = b;
  const merged: JsonSchemaObject = { ...left, ...right };
  const type = mergeType(left.type, right.type);
  if (type !== undefined) merged.type = type;
  else delete merged.type;
  const properties = mergeRecord(left.properties, right.properties);
  if (properties) merged.properties = properties;
  const patternProperties = mergeRecord(left.patternProperties, right.patternProperties);
  if (patternProperties) merged.patternProperties = patternProperties;
  const required = mergeRequired(left.required, right.required);
  if (required) merged.required = required;
  const defs = mergeRecord(left.$defs, right.$defs);
  if (defs) merged.$defs = defs;
  const definitions = mergeRecord(left.definitions, right.definitions);
  if (definitions) merged.definitions = definitions;
  if (left.prefixItems && right.prefixItems) {
    const len = Math.max(left.prefixItems.length, right.prefixItems.length);
    const prefix: JsonSchema[] = [];
    for (let i = 0; i < len; i += 1) {
      const l = left.prefixItems[i];
      const r = right.prefixItems[i];
      if (l === undefined) prefix.push(r as JsonSchema);
      else if (r === undefined) prefix.push(l);
      else prefix.push(mergeSchemas(l, r));
    }
    merged.prefixItems = prefix;
  }
  if (Array.isArray(left.enum) && Array.isArray(right.enum)) {
    merged.enum = left.enum.filter((v) => right.enum!.some((x) => Object.is(x, v)));
  }
  if (left.oneOf && right.oneOf) {
    merged.allOf = [left, right];
    delete merged.oneOf;
  }
  if (left.anyOf && right.anyOf && left.anyOf !== right.anyOf) {
    merged.allOf = [left, right];
    delete merged.anyOf;
  }
  return merged;
}

function siblingsWithout(
  schema: JsonSchemaObject,
  keys: string[]
): JsonSchemaObject | null {
  const out: JsonSchemaObject = {};
  let count = 0;
  for (const [key, value] of Object.entries(schema)) {
    if (keys.includes(key)) continue;
    out[key] = value;
    count += 1;
  }
  return count > 0 ? out : null;
}

function schemaHasStructure(schema: JsonSchema): boolean {
  if (schema === false || schema === true) return true;
  const keys = [
    "type",
    "properties",
    "items",
    "prefixItems",
    "enum",
    "const",
    "oneOf",
    "anyOf",
    "allOf",
    "additionalProperties",
    "patternProperties",
  ];
  return keys.some((key) => Object.prototype.hasOwnProperty.call(schema, key));
}

export function resolveSchema(
  root: JsonSchema,
  schema: JsonSchema,
  options: { schemaPointer?: string; refStack?: string[] } = {}
): ResolveResult {
  const schemaPointer = options.schemaPointer ?? "";
  const refStack = options.refStack ?? [];
  const issues: SchemaCompatibilityIssue[] = [];

  if (typeof schema === "boolean") {
    return { schema, targetPointer: schemaPointer, recursive: false, issues };
  }

  if (typeof schema.$ref === "string") {
    const ref = schema.$ref;
    const rootId = rootSchemaId(root);
    if (isRemoteRef(ref, rootId)) {
      const issue: SchemaCompatibilityIssue = {
        keyword: "$ref",
        pointer: schemaPointer,
        message: `Remote $ref ${JSON.stringify(ref)} is not fetched. Studio only resolves local fragments.`,
      };
      return { schema, targetPointer: schemaPointer, recursive: false, issues: [issue] };
    }

    let targetPointer: string;
    try {
      targetPointer = pointerFromRef(ref, root);
    } catch (err) {
      if (err instanceof SchemaResolveError) {
        return {
          schema,
          targetPointer: schemaPointer,
          recursive: false,
          issues: err.issues.map((issue) => ({ ...issue, pointer: schemaPointer })),
        };
      }
      throw err;
    }

    if (refStack.includes(targetPointer)) {
      const target = getAtPointer(root, targetPointer);
      const targetSchema = target.exists ? (target.value as JsonSchema) : schema;
      const siblings = siblingsWithout(schema, ["$ref"]);
      if (schemaHasStructure(targetSchema) || (siblings && schemaHasStructure(siblings))) {
        const merged = siblings ? mergeSchemas(targetSchema, siblings) : targetSchema;
        return { schema: merged, targetPointer, recursive: true, issues };
      }
      const issue: SchemaCompatibilityIssue = {
        keyword: "$ref",
        pointer: schemaPointer,
        message: `Cyclic $ref ${JSON.stringify(ref)} at ${schemaPointer || "/"} never reaches a structured schema.`,
      };
      return { schema, targetPointer, recursive: true, issues: [issue] };
    }

    const found = getAtPointer(root, targetPointer);
    if (!found.exists) {
      const issue: SchemaCompatibilityIssue = {
        keyword: "$ref",
        pointer: schemaPointer,
        message: `Unresolved local $ref ${JSON.stringify(ref)} at ${schemaPointer || "/"}.`,
      };
      return { schema, targetPointer, recursive: false, issues: [issue] };
    }

    const inner = resolveSchema(root, found.value as JsonSchema, {
      schemaPointer: targetPointer,
      refStack: [...refStack, targetPointer],
    });
    const siblings = siblingsWithout(schema, ["$ref"]);
    const merged = siblings ? mergeSchemas(inner.schema, siblings) : inner.schema;
    return {
      schema: merged,
      targetPointer: inner.targetPointer,
      recursive: inner.recursive,
      issues: [...inner.issues],
    };
  }

  if (Array.isArray(schema.allOf) && schema.allOf.length > 0) {
    let acc: JsonSchema = true;
    for (let i = 0; i < schema.allOf.length; i += 1) {
      const part = resolveSchema(root, schema.allOf[i] as JsonSchema, {
        schemaPointer: `${schemaPointer}/allOf/${i}`,
        refStack,
      });
      issues.push(...part.issues);
      acc = mergeSchemas(acc, part.schema);
    }
    const rest = siblingsWithout(schema, ["allOf"]);
    const merged = rest ? mergeSchemas(acc, rest) : acc;
    issues.push(...collectUnsupportedKeywords(typeof merged === "object" && merged ? merged : {}, schemaPointer));
    return { schema: merged, targetPointer: schemaPointer, recursive: false, issues };
  }

  issues.push(...collectUnsupportedKeywords(schema, schemaPointer));
  return { schema, targetPointer: schemaPointer, recursive: false, issues };
}

export function walkSchemaGraph(
  root: JsonSchema,
  visit: (schema: JsonSchema, pointer: string, resolved: ResolveResult) => void
): void {
  const seen = new Set<string>();

  function walk(schema: JsonSchema, pointer: string): void {
    if (seen.has(pointer)) return;
    seen.add(pointer);
    const resolved = resolveSchema(root, schema, { schemaPointer: pointer });
    visit(schema, pointer, resolved);

    // Walk the authored schema tree only. $ref targets are visited at their
    // definition pointer so recursive types cannot expand forever.
    const node = asObject(schema);
    if (!node) return;

    const mapKeys: Array<[string, Record<string, JsonSchema> | undefined]> = [
      ["properties", node.properties],
      ["patternProperties", node.patternProperties],
      ["$defs", node.$defs],
      ["definitions", node.definitions],
      ["dependentSchemas", node.dependentSchemas],
    ];
    for (const [key, record] of mapKeys) {
      if (!record) continue;
      for (const [name, child] of Object.entries(record)) {
        walk(child, `${pointer}/${key}/${encodePointerToken(name)}`);
      }
    }

    const nested: Array<[string, JsonSchema | undefined]> = [
      ["additionalProperties", typeof node.additionalProperties === "boolean" ? undefined : node.additionalProperties],
      ["items", Array.isArray(node.items) ? undefined : (node.items as JsonSchema | undefined)],
      ["not", node.not],
      ["if", node.if],
      ["then", node.then],
      ["else", node.else],
      ["propertyNames", node.propertyNames],
      ["contains", node.contains],
      ["contentSchema", node.contentSchema],
      ["unevaluatedItems", typeof node.unevaluatedItems === "boolean" ? undefined : node.unevaluatedItems],
      ["unevaluatedProperties", typeof node.unevaluatedProperties === "boolean" ? undefined : node.unevaluatedProperties],
    ];
    for (const [key, child] of nested) {
      if (child !== undefined) walk(child, `${pointer}/${key}`);
    }

    const lists: Array<[string, JsonSchema[] | undefined]> = [
      ["allOf", node.allOf],
      ["anyOf", node.anyOf],
      ["oneOf", node.oneOf],
      ["prefixItems", node.prefixItems],
      ["items", Array.isArray(node.items) ? node.items : undefined],
    ];
    for (const [key, list] of lists) {
      if (!list) continue;
      list.forEach((child, index) => walk(child, `${pointer}/${key}/${index}`));
    }
  }

  walk(root, "");
}

function encodePointerToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

export function findUnsupportedMandatory(root: JsonSchema): SchemaCompatibilityIssue[] {
  const issues: SchemaCompatibilityIssue[] = [];
  const seen = new Set<string>();
  walkSchemaGraph(root, (_schema, pointer, resolved) => {
    for (const issue of resolved.issues) {
      const key = `${issue.keyword}@${issue.pointer || pointer}`;
      if (seen.has(key)) continue;
      seen.add(key);
      issues.push(issue);
    }
  });
  return issues;
}

export function assertLocalRef(ref: string, root: JsonSchema): void {
  parsePointer(pointerFromRef(ref, root));
}
