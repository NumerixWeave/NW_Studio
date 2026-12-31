/**
 * Bounded authoring-profile types. Page ids are opaque strings, not a union.
 * The profile is provider data; Studio renders it.
 */

import type { GuidedQuestion } from "./guided_questions.ts";

export type PageId = string;

export type ExposureLevel = "essential" | "common" | "advanced" | "expert";

export type FallbackPolicy = "optional" | "mandatory";

export type ConditionOp =
  | "equals"
  | "not_equals"
  | "in"
  | "not_in"
  | "exists"
  | "not_exists"
  | "all_of"
  | "any_of"
  | "not";

export const CONDITION_OPS: readonly ConditionOp[] = [
  "equals",
  "not_equals",
  "in",
  "not_in",
  "exists",
  "not_exists",
  "all_of",
  "any_of",
  "not",
];

export interface SemanticVersion {
  major: number;
  minor: number;
  patch: number;
}

export interface SchemaRef {
  schema_id: string;
  version: SemanticVersion;
  revision: string;
}

export interface WidgetRef {
  name: string;
  major: number;
  fallback: FallbackPolicy;
  /** Requested minor; Studio matches major and ignores compatible unknown fields. */
  minor?: number;
  /** Compatible unknown minor fields from the profile. Never executed. */
  extras?: Record<string, unknown>;
}

export interface Comparison {
  op: "equals" | "not_equals" | "in" | "not_in" | "exists" | "not_exists";
  pointer: string;
  value: unknown;
}

export interface ConditionGroup {
  op: "all_of" | "any_of";
  conditions: Condition[];
}

export interface ConditionNot {
  op: "not";
  condition: Condition;
}

export type Condition = Comparison | ConditionGroup | ConditionNot;

export interface ActionRef {
  action_id: string;
  title: string;
  operation_id: string;
  requires_capability: string;
  confirm: boolean;
}

export interface CompletionHint {
  pointer: string;
  message: string;
  required: boolean;
}

export interface AuthoringField {
  pointer: string;
  label: string;
  description: string;
  exposure: ExposureLevel;
  widget: WidgetRef | null;
  catalog_id: string;
  visible_when: Condition | null;
  enabled_when: Condition | null;
}

export interface AuthoringBlock {
  id: string;
  title: string;
  fields: AuthoringField[];
  description: string;
  exposure: ExposureLevel;
  visible_when: Condition | null;
  completion: CompletionHint[];
  /** Block kind (`extra="allow"`). Absent means the field-group builtin. */
  kind: string;
  fallback: FallbackPolicy;
}

export interface AuthoringPage {
  id: PageId;
  title: string;
  blocks: AuthoringBlock[];
  description: string;
  actions: ActionRef[];
  visible_when: Condition | null;
  /** Asked at the top of the page; the answers lead to a ready setup. */
  questions: GuidedQuestion[];
  /** What to say when the answers lead to no setup. */
  questions_unmatched: string;
}

export interface AuthoringView {
  id: string;
  title: string;
  pages: AuthoringPage[];
  description: string;
}

export interface AuthoringProfile {
  app_id: string;
  profile_version: SemanticVersion;
  widget_vocabulary_version: SemanticVersion;
  document_schema: SchemaRef;
  views: AuthoringView[];
}

export interface ReferenceViolation {
  pointer: string;
  kind: string;
  missing_id: string;
  message: string;
  fatal: boolean;
}

export interface AuthoringNotice {
  kind: "unknown-optional-widget" | "unknown-optional-block" | "profile-fallback";
  message: string;
  pointer: string;
  widgetId?: string;
  blockId?: string;
}

export interface AuthoringCompatibilityError {
  code: string;
  message: string;
  pointer: string;
  details: Record<string, unknown>;
  /** `name@major` when a mandatory widget is missing. */
  widgetId?: string;
}

export interface ManifestIdentity {
  app_id: string;
  versions: {
    authoring_profile: SemanticVersion;
    widget: SemanticVersion;
  };
  document_schemas?: ReadonlyArray<{ schema_id: string }>;
}

export interface UiStateRef {
  pointer: string;
  visible: boolean;
  enabled: boolean;
  reason: string;
  state: string;
}

export interface CatalogChoice {
  id: string;
  entries: ReadonlyArray<{
    label: string;
    value: unknown;
    available?: boolean;
    experimental?: boolean;
  }>;
}

export const EXPOSURE_LEVELS: readonly ExposureLevel[] = [
  "essential",
  "common",
  "advanced",
  "expert",
];

export const ErrorCode = {
  INCOMPATIBLE_WIDGET_MAJOR: "incompatible_widget_major",
  INCOMPATIBLE_AUTHORING_PROFILE_MAJOR: "incompatible_authoring_profile_major",
  PROVIDER_DEGRADED: "provider_degraded",
} as const;

export const FAIL_BEFORE_DOCUMENT_MUTATION: ReadonlySet<string> = new Set([
  ErrorCode.INCOMPATIBLE_WIDGET_MAJOR,
  ErrorCode.INCOMPATIBLE_AUTHORING_PROFILE_MAJOR,
]);

export function widgetId(ref: WidgetRef): string {
  return `${ref.name}@${ref.major}`;
}

export function formatVersion(version: SemanticVersion): string {
  return `${version.major}.${version.minor}.${version.patch}`;
}

export function isIncompatibleMajor(provided: SemanticVersion, required: SemanticVersion): boolean {
  return provided.major !== required.major;
}

export function failsBeforeDocumentMutation(code: string): boolean {
  return FAIL_BEFORE_DOCUMENT_MUTATION.has(code);
}

export class AuthoringValidationError extends Error {
  readonly pointer: string;
  readonly code: string;
  readonly details: Record<string, unknown>;

  constructor(
    message: string,
    extras: { pointer?: string; code?: string; details?: Record<string, unknown> } = {}
  ) {
    super(message);
    this.name = "AuthoringValidationError";
    this.pointer = extras.pointer ?? "";
    this.code = extras.code ?? "authoring_profile_invalid";
    this.details = extras.details ?? {};
  }
}

/** Field-group and Studio renderings of field groups. There are no first-class layout types beyond these builtins. */
export const BUILTIN_BLOCK_KINDS: ReadonlySet<string> = new Set([
  "field-group",
  "section",
  "tab",
  "disclosure",
  "callout",
  "table",
]);
