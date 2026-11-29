/**
 * Shared types mirroring sidecar JSON: provider form metadata, the
 * `POST /api/validate` response and `POST /api/mesh` facts. Keep them aligned
 * with the backend.
 */

/**
 * Normalized field type tags. `Literal[...]` is emitted as `"enum"` with an
 * `enum` array; `any` is the fallthrough for unresolved annotations.
 */
export type FieldType =
  | "int"
  | "float"
  | "str"
  | "bool"
  | "enum"
  | "object"
  | "array"
  | "union"
  | "path"
  | "any";

/** Numeric / length constraints harvested from `annotated_types` metadata. */
export interface FieldConstraints {
  gt?: number;
  ge?: number;
  lt?: number;
  le?: number;
  min_length?: number;
  max_length?: number;
}

/**
 * A field spec, with the resolved type spec merged in: `enum` for "enum",
 * `fields` + `model` for "object", `items` for "array", `discriminator` +
 * `variants` for "union", `nullable` for `X | None`. `constraints` is always
 * present; `name` is absent on `items` and union variant specs.
 */
export interface FieldSpec {
  name?: string;
  type: FieldType;
  required?: boolean;
  default?: unknown;
  constraints?: FieldConstraints;
  enum?: (string | number | boolean)[];
  fields?: FieldSpec[];
  model?: string;
  items?: FieldSpec;
  discriminator?: string;
  variants?: Record<string, FieldSpec>;
  nullable?: boolean;
}

/** Single-condition reveal rule: when `when` equals `equals`, reveal `reveals` (dotted paths). */
export interface RevealRule {
  when: string;
  equals: string | number | boolean;
  reveals: string;
}

/** The full provider form specification used by the complete editor. */
export interface FormSpec {
  model: string;
  fields: FieldSpec[];
  reveals: RevealRule[];
}

/** Mutable form state: a plain nested object mirroring the SimConfig dict, sent as-is to `/api/validate`. */
export type FormStateValue =
  | string
  | number
  | boolean
  | null
  | FormState
  | FormStateValue[];

export interface FormState {
  [key: string]: FormStateValue;
}

/**
 * One Pydantic validation error. `loc` is the Pydantic location tuple with
 * integer list indices (e.g. `["materials", 0, "Elastic", "E"]`); joined with
 * `/` it is the matching input's data-path.
 */
export interface ErrorEntry {
  loc: (string | number)[];
  type: string;
  msg: string;
  input: unknown;
}

/** A guidance hint from the validate response lessons catalogue. */
export interface Lesson {
  id: number;
  title: string;
  trigger: Record<string, unknown> | null;
  severity: "error" | "warning" | "info";
  message: string;
  affected_demos: string[];
}

/** Opt-in execution-trace preview; `null` unless requested and validation succeeded. */
export interface Flowtrace {
  mermaid_src: string;
  decisions: unknown[];
  evidence: unknown;
}

/** The full `POST /api/validate` response. */
export interface ValidateResponse {
  yaml: string;
  errors: ErrorEntry[];
  lessons_hits: Lesson[];
  flowtrace: Flowtrace | null;
}

/** Mesh metadata returned by `POST /api/mesh`. */
export interface MeshFacts {
  path: string;
  element_type: string;
  volume_tags: number[];
  node_sets: string[];
  warnings: string[];
}
