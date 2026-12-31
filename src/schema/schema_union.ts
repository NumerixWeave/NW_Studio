/**
 * Which alternative of a `oneOf`/`anyOf` a value belongs to.
 *
 * Order of evidence: the discriminator tag, the user's own choice while the value still fits
 * it, then the alternative whose shape matches the value best. A tie between object
 * alternatives stays undecided, so the user chooses.
 */

import type { ClassifiedSchema } from "./schema_features.ts";
import type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";

export type UnionSchema = Extract<ClassifiedSchema, { kind: "union" }>;

export interface VariantInfo {
  authored: JsonSchema;
  schema: JsonSchemaObject;
  kind: ClassifiedSchema;
}

export type DescribeVariant = (schema: JsonSchema) => VariantInfo;

export function inferVariant(
  union: UnionSchema,
  variants: readonly VariantInfo[],
  value: unknown,
  chosen: number | undefined,
  describe: DescribeVariant
): number {
  if (value === undefined || value === null) return chosen ?? -1;
  const tagged = variantOfTag(union, variants, value);
  if (tagged >= 0) return tagged;
  const scores = variants.map((variant) => fitScore(variant, value, describe));
  if (chosen !== undefined && (scores[chosen] ?? NO_FIT) >= MAP_FIT) return chosen;
  const best = Math.max(...scores);
  if (best === NO_FIT) return -1;
  if (isRecord(value) && scores.filter((score) => score === best).length > 1) {
    return chosen !== undefined && scores[chosen] === best ? chosen : -1;
  }
  return scores.indexOf(best);
}

/** The value of the discriminator property that selects a variant. */
export function tagOfVariant(union: UnionSchema, variants: readonly VariantInfo[], index: number): unknown {
  const disc = union.discriminator;
  const variant = variants[index];
  if (!disc || !variant) return undefined;
  const ref = typeof variant.authored === "object" ? variant.authored.$ref : undefined;
  if (ref !== undefined) {
    // Mapping keys are not in the order of the variants.
    const entry = Object.entries(disc.mapping ?? {}).find(([, target]) => target === ref);
    if (entry) return entry[0];
  }
  const property = variant.schema.properties?.[disc.propertyName];
  if (typeof property === "object") {
    if ("const" in property) return property.const;
    if (Array.isArray(property.enum) && property.enum.length === 1) return property.enum[0];
  }
  return variant.schema.title;
}

/** Whether the value can be kept when the user picks this variant. */
export function fitsVariant(variant: VariantInfo, value: unknown, describe: DescribeVariant): boolean {
  return fitScore(variant, value, describe) >= FULL_FIT;
}

/** Whether a field of fixed values takes this one. Fields of any other kind keep what they hold, for the user to see. */
export function isLiteralAllowed(kind: ClassifiedSchema, value: unknown): boolean {
  if (kind.kind === "const") return Object.is(kind.value, value);
  if (kind.kind === "enum") return kind.values.some((entry) => Object.is(entry, value));
  return true;
}

function variantOfTag(union: UnionSchema, variants: readonly VariantInfo[], value: unknown): number {
  if (!union.discriminator || !isRecord(value)) return -1;
  const tag = value[union.discriminator.propertyName];
  if (tag === undefined) return -1;
  return variants.findIndex((_, index) => String(tagOfVariant(union, variants, index)) === String(tag));
}

/** An object that takes unknown keys: also below one that knows all of them, but above a map. */
const OPEN_FIT = 1.96;
const NO_FIT = 0;
const PARTIAL_FIT = 1;
/** A map takes any object: better than an object with unknown keys, worse than one that knows all. */
const MAP_FIT = 1.95;
const FULL_FIT = 2;

/** 0 when the JSON type is wrong, 1 when only parts match, 2 and more when everything does. */
function fitScore(variant: VariantInfo, value: unknown, describe: DescribeVariant): number {
  const kind = variant.kind;
  switch (kind.kind) {
    case "const":
      return Object.is(kind.value, value) ? FULL_FIT + 1 : NO_FIT;
    case "enum":
      return kind.values.some((entry) => Object.is(entry, value)) ? FULL_FIT + 1 : NO_FIT;
    case "scalar":
      if (kind.type === "integer") return Number.isInteger(value) ? FULL_FIT + 0.5 : NO_FIT;
      return (kind.type === "null" ? value === null : typeof value === kind.type) ? FULL_FIT : NO_FIT;
    case "json":
      return PARTIAL_FIT;
    case "union":
      return Math.max(NO_FIT, ...kind.variants.map((entry) => fitScore(describe(entry), value, describe)));
    case "array":
      return Array.isArray(value) ? elementScore(value, () => kind.items, describe) : NO_FIT;
    case "tuple": {
      if (!Array.isArray(value)) return NO_FIT;
      const rest = kind.rest;
      if (value.length > kind.prefix.length && rest === false) return NO_FIT;
      const score = elementScore(value, (index) => kind.prefix[index] ?? (rest === false ? true : rest), describe);
      return value.length === kind.prefix.length && score >= FULL_FIT ? score + 0.5 : score;
    }
    case "map":
      return isRecord(value) ? MAP_FIT : NO_FIT;
    case "object":
      return isRecord(value) ? objectScore(variant.schema, kind, value) : NO_FIT;
    default:
      return NO_FIT;
  }
}

function elementScore(
  value: readonly unknown[],
  schemaOf: (index: number) => JsonSchema,
  describe: DescribeVariant
): number {
  const fits = value.every(
    (item, index) => item === null || fitScore(describe(schemaOf(index)), item, describe) !== NO_FIT
  );
  return fits ? FULL_FIT : PARTIAL_FIT;
}

/** Known keys raise the score below a full fit; a complete set of known keys is a full fit. */
function objectScore(
  schema: JsonSchemaObject,
  kind: Extract<ClassifiedSchema, { kind: "object" }>,
  value: Record<string, unknown>
): number {
  const keys = Object.keys(value);
  const known = keys.filter((key) => Object.prototype.hasOwnProperty.call(kind.properties, key)).length;
  if (known < keys.length) {
    const share = known / keys.length;
    // Only a schema that says so is meant to hold other keys; without the keyword they are likely a mistake.
    const open = schema.additionalProperties !== undefined && schema.additionalProperties !== false;
    return open ? OPEN_FIT + share * 0.03 : PARTIAL_FIT + share * 0.9;
  }
  if (keys.length === 0) return FULL_FIT;
  const required = kind.required.filter((key) => key in value).length;
  return FULL_FIT + (kind.required.length === 0 ? 0 : required / kind.required.length);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
