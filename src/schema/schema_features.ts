/**
 * JSON Schema 2020-12 supported-subset matrix.
 *
 * Unsupported mandatory constructs fail visibly. They are never rendered as an
 * unconstrained `any` field. Annotation-only keywords are displayed or ignored
 * without blocking the complete editor.
 */

import type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";
import { formatPointer, parsePointer } from "./schema_pointer.ts";

export const JSON_SCHEMA_DIALECT_2020_12 = "https://json-schema.org/draft/2020-12/schema";

export type FeatureStatus = "supported" | "ignored" | "unsupported";

export interface FeatureMatrixEntry {
  keyword: string;
  status: FeatureStatus;
  notes: string;
}

/** Studio's complete-editor vocabulary. Status is per keyword, not per app. */
export const SCHEMA_FEATURE_MATRIX: readonly FeatureMatrixEntry[] = [
  { keyword: "$schema", status: "ignored", notes: "Dialect is assumed 2020-12." },
  { keyword: "$id", status: "supported", notes: "Local resource identity for same-document $ref." },
  { keyword: "$ref", status: "supported", notes: "Local fragment refs only; no fetch." },
  { keyword: "$anchor", status: "unsupported", notes: "Plain-name fragments are not resolved." },
  { keyword: "$dynamicRef", status: "unsupported", notes: "Dynamic scope refs are not evaluated." },
  { keyword: "$dynamicAnchor", status: "unsupported", notes: "Dynamic scope anchors are not evaluated." },
  { keyword: "$recursiveRef", status: "unsupported", notes: "Draft-2019 recursive refs are not evaluated." },
  { keyword: "$recursiveAnchor", status: "unsupported", notes: "Draft-2019 recursive anchors are not evaluated." },
  { keyword: "$defs", status: "supported", notes: "Local definitions." },
  { keyword: "definitions", status: "supported", notes: "Draft-07 alias of $defs." },
  { keyword: "$comment", status: "ignored", notes: "Author comment; not shown." },
  { keyword: "$vocabulary", status: "ignored", notes: "Vocabularies are not loaded." },
  { keyword: "type", status: "supported", notes: "Including type unions with null." },
  { keyword: "properties", status: "supported", notes: "Object fields." },
  { keyword: "required", status: "supported", notes: "Required marker only; no default injection." },
  { keyword: "additionalProperties", status: "supported", notes: "false, true, or value schema (maps)." },
  { keyword: "patternProperties", status: "supported", notes: "Rendered as additional map entries with a key pattern." },
  { keyword: "propertyNames", status: "ignored", notes: "Key validation is not a separate control." },
  { keyword: "items", status: "supported", notes: "Homogeneous arrays; draft-07 tuple arrays accepted." },
  { keyword: "prefixItems", status: "supported", notes: "Tuples / fixed vectors." },
  { keyword: "minItems", status: "supported", notes: "Constraint annotation on arrays." },
  { keyword: "maxItems", status: "supported", notes: "Constraint annotation on arrays." },
  { keyword: "uniqueItems", status: "ignored", notes: "Validation-only." },
  { keyword: "contains", status: "ignored", notes: "Validation-only." },
  { keyword: "minContains", status: "ignored", notes: "Validation-only." },
  { keyword: "maxContains", status: "ignored", notes: "Validation-only." },
  { keyword: "unevaluatedItems", status: "unsupported", notes: "Changes array meaning; not rendered as any." },
  { keyword: "unevaluatedProperties", status: "unsupported", notes: "Changes object meaning; not rendered as any." },
  { keyword: "enum", status: "supported", notes: "Select control." },
  { keyword: "const", status: "supported", notes: "Read-only const display; not written on render." },
  { keyword: "multipleOf", status: "supported", notes: "Numeric step hint." },
  { keyword: "maximum", status: "supported", notes: "Numeric max." },
  { keyword: "exclusiveMaximum", status: "supported", notes: "Numeric max (exclusive)." },
  { keyword: "minimum", status: "supported", notes: "Numeric min." },
  { keyword: "exclusiveMinimum", status: "supported", notes: "Numeric min (exclusive)." },
  { keyword: "maxLength", status: "supported", notes: "String constraint." },
  { keyword: "minLength", status: "supported", notes: "String constraint." },
  { keyword: "pattern", status: "supported", notes: "String pattern." },
  { keyword: "minProperties", status: "ignored", notes: "Validation-only." },
  { keyword: "maxProperties", status: "ignored", notes: "Validation-only." },
  { keyword: "dependentRequired", status: "ignored", notes: "Validation-only." },
  { keyword: "dependentSchemas", status: "unsupported", notes: "Conditional subschemas are not interpreted." },
  { keyword: "oneOf", status: "supported", notes: "Variant selector." },
  { keyword: "anyOf", status: "supported", notes: "Variant selector." },
  { keyword: "allOf", status: "supported", notes: "Merged into one control tree." },
  { keyword: "not", status: "unsupported", notes: "Negation is not a renderable control." },
  { keyword: "if", status: "unsupported", notes: "Conditionals are not interpreted." },
  { keyword: "then", status: "unsupported", notes: "Conditionals are not interpreted." },
  { keyword: "else", status: "unsupported", notes: "Conditionals are not interpreted." },
  { keyword: "title", status: "supported", notes: "Control label." },
  { keyword: "description", status: "supported", notes: "Accessible hint." },
  { keyword: "default", status: "supported", notes: "Displayed; never injected by render." },
  { keyword: "examples", status: "supported", notes: "Displayed as hint." },
  { keyword: "deprecated", status: "supported", notes: "Visible deprecation." },
  { keyword: "readOnly", status: "supported", notes: "Locked control." },
  { keyword: "writeOnly", status: "ignored", notes: "Still editable." },
  { keyword: "format", status: "ignored", notes: "Hint only; value stays a typed control." },
  { keyword: "contentEncoding", status: "ignored", notes: "Binary encoding is not decoded." },
  { keyword: "contentMediaType", status: "ignored", notes: "Media type is a hint." },
  { keyword: "contentSchema", status: "unsupported", notes: "Encoded-content schemas are not inlined." },
  { keyword: "discriminator", status: "supported", notes: "OpenAPI discriminator on oneOf/anyOf." },
  { keyword: "nullable", status: "supported", notes: "OpenAPI nullable alongside type." },
  { keyword: "unit", status: "supported", notes: "Annotation displayed next to numerics." },
  { keyword: "x-unit", status: "supported", notes: "Vendor unit annotation." },
];

export const UNSUPPORTED_MANDATORY_KEYWORDS: readonly string[] = SCHEMA_FEATURE_MATRIX.filter(
  (entry) => entry.status === "unsupported"
).map((entry) => entry.keyword);

export interface SchemaCompatibilityIssue {
  keyword: string;
  pointer: string;
  message: string;
}

export interface NumberConstraints {
  minimum?: number;
  maximum?: number;
  exclusiveMinimum?: number;
  exclusiveMaximum?: number;
  multipleOf?: number;
}

export interface StringConstraints {
  minLength?: number;
  maxLength?: number;
  pattern?: string;
  format?: string;
}

export type ClassifiedSchema =
  | { kind: "unsupported"; issues: SchemaCompatibilityIssue[] }
  | { kind: "forbidden" }
  | { kind: "json"; nullable: boolean }
  | { kind: "const"; value: unknown; nullable: boolean }
  | { kind: "enum"; values: unknown[]; nullable: boolean }
  | {
      kind: "scalar";
      type: "string" | "number" | "integer" | "boolean" | "null";
      nullable: boolean;
      number?: NumberConstraints;
      string?: StringConstraints;
    }
  | {
      kind: "object";
      properties: Record<string, JsonSchema>;
      required: string[];
      additional: JsonSchema | boolean;
      patternProperties: Record<string, JsonSchema>;
      nullable: boolean;
    }
  | {
      kind: "array";
      items: JsonSchema;
      minItems?: number;
      maxItems?: number;
      nullable: boolean;
    }
  | {
      kind: "tuple";
      prefix: JsonSchema[];
      rest: JsonSchema | boolean;
      nullable: boolean;
    }
  | {
      kind: "map";
      values: JsonSchema;
      keyPattern?: string;
      nullable: boolean;
    }
  | {
      kind: "union";
      mode: "oneOf" | "anyOf";
      variants: JsonSchema[];
      discriminator: { propertyName: string; mapping?: Record<string, string> } | null;
      nullable: boolean;
      scalar: boolean;
    };

const FEATURE_STATUS: ReadonlyMap<string, FeatureStatus> = new Map(
  SCHEMA_FEATURE_MATRIX.map((entry) => [entry.keyword, entry.status])
);

export function featureStatus(keyword: string): FeatureStatus | undefined {
  return FEATURE_STATUS.get(keyword);
}

export function isObjectSchema(schema: JsonSchema): schema is JsonSchemaObject {
  return typeof schema === "object" && schema !== null;
}

export function annotationUnit(schema: JsonSchemaObject): string | undefined {
  if (typeof schema["x-unit"] === "string" && schema["x-unit"].length > 0) return schema["x-unit"];
  if (typeof schema.unit === "string" && schema.unit.length > 0) return schema.unit;
  return undefined;
}

function typeList(schema: JsonSchemaObject): string[] {
  if (typeof schema.type === "string") return [schema.type];
  if (Array.isArray(schema.type)) return schema.type.filter((t): t is string => typeof t === "string");
  return [];
}

function stripNullType(types: string[]): { types: string[]; nullable: boolean } {
  const nullable = types.includes("null");
  return { types: types.filter((t) => t !== "null"), nullable };
}

function schemaHas(schema: JsonSchemaObject, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(schema, key);
}

export function collectUnsupportedKeywords(
  schema: JsonSchema,
  schemaPointer: string
): SchemaCompatibilityIssue[] {
  if (!isObjectSchema(schema)) return [];
  const issues: SchemaCompatibilityIssue[] = [];
  for (const keyword of UNSUPPORTED_MANDATORY_KEYWORDS) {
    if (!schemaHas(schema, keyword)) continue;
    issues.push({
      keyword,
      pointer: schemaPointer,
      message: `Unsupported JSON Schema construct \`${keyword}\` at ${schemaPointer || "/"}. Studio cannot render this as a generic field.`,
    });
  }
  if (typeof schema.$ref === "string") {
    const hash = schema.$ref.indexOf("#");
    const fragment = hash === -1 ? "" : schema.$ref.slice(hash + 1);
    if (fragment && !fragment.startsWith("/")) {
      issues.push({
        keyword: "$anchor",
        pointer: schemaPointer,
        message: `Plain-name $ref fragment ${JSON.stringify(schema.$ref)} is not resolved (no $anchor support).`,
      });
    }
  }
  return issues;
}

function splitNullableArms(variants: JsonSchema[]): { variants: JsonSchema[]; nullable: boolean } {
  const remaining: JsonSchema[] = [];
  let nullable = false;
  for (const variant of variants) {
    if (variant === true) {
      remaining.push(variant);
      continue;
    }
    if (variant === false) continue;
    const types = typeList(variant);
    const onlyNull =
      (types.length === 1 && types[0] === "null") ||
      (schemaHas(variant, "const") && variant.const === null);
    if (onlyNull && !variant.properties && !variant.enum && !variant.oneOf && !variant.anyOf) {
      nullable = true;
      continue;
    }
    remaining.push(variant);
  }
  return { variants: remaining, nullable };
}

function isScalarSchema(schema: JsonSchema): boolean {
  if (schema === true || schema === false) return false;
  // What a reference stands for is unknown here; the editor resolves it.
  if (schema.$ref) return false;
  if (schema.properties || schema.prefixItems || schema.oneOf || schema.anyOf) return false;
  if (schema.type === "object" || schema.type === "array") return false;
  if (Array.isArray(schema.type) && (schema.type.includes("object") || schema.type.includes("array"))) {
    return false;
  }
  if (schema.items !== undefined || schema.additionalProperties !== undefined) {
    if (schema.type === "array") return false;
  }
  return true;
}

export function classifySchema(
  schema: JsonSchema,
  schemaPointer: string
): ClassifiedSchema {
  if (schema === false) return { kind: "forbidden" };
  if (schema === true) return { kind: "json", nullable: false };

  const issues = collectUnsupportedKeywords(schema, schemaPointer);
  if (issues.length > 0) return { kind: "unsupported", issues };

  const nullableFlag = schema.nullable === true;
  const types = stripNullType(typeList(schema));
  let nullable = nullableFlag || types.nullable;

  if (schemaHas(schema, "const")) {
    return { kind: "const", value: schema.const, nullable: nullable || schema.const === null };
  }

  if (Array.isArray(schema.enum) && schema.enum.length > 0) {
    const values = schema.enum.filter((v) => v !== null);
    if (schema.enum.some((v) => v === null)) nullable = true;
    return { kind: "enum", values, nullable };
  }

  const oneOf = Array.isArray(schema.oneOf) ? schema.oneOf : null;
  const anyOf = Array.isArray(schema.anyOf) ? schema.anyOf : null;
  const union = oneOf ?? anyOf;
  if (union && union.length > 0) {
    const split = splitNullableArms(union);
    nullable = nullable || split.nullable;
    const variants = split.variants.length > 0 ? split.variants : union;
    if (variants.length === 1 && !schema.discriminator) {
      return classifySchema(variants[0] as JsonSchema, joinSchemaPointer(schemaPointer, oneOf ? "oneOf" : "anyOf", 0));
    }
    const discriminator =
      schema.discriminator && typeof schema.discriminator === "object"
        ? {
            propertyName: String(schema.discriminator.propertyName ?? ""),
            mapping: schema.discriminator.mapping,
          }
        : null;
    return {
      kind: "union",
      mode: oneOf ? "oneOf" : "anyOf",
      variants,
      discriminator: discriminator && discriminator.propertyName ? discriminator : null,
      nullable,
      scalar: variants.every(isScalarSchema),
    };
  }

  const prefixItems = Array.isArray(schema.prefixItems)
    ? schema.prefixItems
    : Array.isArray(schema.items)
      ? schema.items
      : null;
  if (prefixItems && (types.types.length === 0 || types.types.includes("array"))) {
    const rest: JsonSchema | boolean =
      Array.isArray(schema.items) || schema.items === undefined
        ? false
        : (schema.items as JsonSchema);
    return { kind: "tuple", prefix: prefixItems, rest, nullable };
  }

  if (types.types.includes("array") || schema.items !== undefined) {
    const items: JsonSchema = isObjectSchema(schema) && schema.items !== undefined && !Array.isArray(schema.items)
      ? (schema.items as JsonSchema)
      : true;
    return {
      kind: "array",
      items,
      minItems: schema.minItems,
      maxItems: schema.maxItems,
      nullable,
    };
  }

  const properties = schema.properties ?? {};
  const hasProperties = Object.keys(properties).length > 0;
  const additional = schema.additionalProperties === undefined ? true : schema.additionalProperties;
  const patternProperties = schema.patternProperties ?? {};
  const patternKeys = Object.keys(patternProperties);
  const objectLike =
    types.types.includes("object") ||
    hasProperties ||
    schema.additionalProperties !== undefined ||
    patternKeys.length > 0;

  if (objectLike) {
    if (!hasProperties && additional !== false && additional !== true) {
      return {
        kind: "map",
        values: additional,
        keyPattern: patternKeys.length === 1 ? patternKeys[0] : undefined,
        nullable,
      };
    }
    if (!hasProperties && patternKeys.length > 0 && (additional === true || additional === false)) {
      const first = patternProperties[patternKeys[0] as string] as JsonSchema;
      return { kind: "map", values: first, keyPattern: patternKeys[0], nullable };
    }
    if (!hasProperties && additional === true && types.types.includes("object")) {
      return { kind: "map", values: true, nullable };
    }
    return {
      kind: "object",
      properties,
      required: Array.isArray(schema.required) ? schema.required.map(String) : [],
      additional,
      patternProperties,
      nullable,
    };
  }

  if (types.types.length === 1) {
    const t = types.types[0];
    if (t === "string" || t === "number" || t === "integer" || t === "boolean" || t === "null") {
      return {
        kind: "scalar",
        type: t,
        nullable,
        number:
          t === "number" || t === "integer"
            ? {
                minimum: schema.minimum,
                maximum: schema.maximum,
                exclusiveMinimum: schema.exclusiveMinimum,
                exclusiveMaximum: schema.exclusiveMaximum,
                multipleOf: schema.multipleOf,
              }
            : undefined,
        string:
          t === "string"
            ? {
                minLength: schema.minLength,
                maxLength: schema.maxLength,
                pattern: schema.pattern,
                format: schema.format,
              }
            : undefined,
      };
    }
  }

  if (types.types.length > 1) {
    return {
      kind: "union",
      mode: "anyOf",
      variants: types.types.map((t) => ({ type: t })),
      discriminator: null,
      nullable,
      scalar: types.types.every((t) => t !== "object" && t !== "array"),
    };
  }

  if (types.types.length === 0 && nullable) {
    return { kind: "scalar", type: "null", nullable: true };
  }

  return { kind: "json", nullable };
}

function joinSchemaPointer(parent: string, token: string, index?: number): string {
  const tokens = parent ? parsePointer(parent) : [];
  tokens.push(token);
  if (index !== undefined) tokens.push(String(index));
  return formatPointer(tokens);
}

export function emptyValueForKind(classified: ClassifiedSchema): unknown {
  switch (classified.kind) {
    case "object":
      return {};
    case "array":
    case "tuple":
      return [];
    case "map":
      return {};
    case "scalar":
      if (classified.type === "boolean") return false;
      if (classified.type === "null") return null;
      return null;
    case "enum":
      return null;
    case "const":
      return classified.value;
    case "json":
      return null;
    case "union":
      return null;
    default:
      return null;
  }
}
