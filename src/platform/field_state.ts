/**
 * Project provider-resolved evaluation state onto Studio controls.
 *
 * Visibility, enabled/read-only, option availability, maturity, and reason
 * come from EvaluationResult.ui_state. This module never re-evaluates
 * application rules, constraint manifests, or schema validators.
 */

import type {
  Diagnostic,
  DiagnosticSource,
  RecoveryHint,
  Severity,
  SuggestedFix,
  SupportMaturity,
  SupportState,
} from "./api.generated.ts";

/** Minimal provider ui_state row. Extra fields are projected, never interpreted as rules. */
export interface FieldStateRef {
  pointer: string;
  state?: string;
  enabled?: boolean;
  visible?: boolean;
  reason?: string;
}
import { jsonEqual, toJsonPointer } from "./document_store.ts";
import type { ResolvedFieldState } from "../widgets/widget_contract.ts";

export type { SupportMaturity, SupportState };

export const SUPPORT_STATES: readonly SupportState[] = [
  "supported",
  "experimental",
  "unavailable",
  "unsupported",
];

export const SUPPORT_MATURITIES: readonly SupportMaturity[] = [
  "experimental",
  "beta",
  "stable",
  "deprecated",
];

export type DiagnosticKind =
  | "structural"
  | "semantic"
  | "support"
  | "resource"
  | "compatibility";

export const DIAGNOSTIC_KINDS: readonly DiagnosticKind[] = [
  "structural",
  "semantic",
  "support",
  "resource",
  "compatibility",
];

export type OptionChipKind = "enabled" | "disabled" | "warning" | "experimental";

export interface ProjectedOptionState {
  value: unknown;
  available: boolean;
  enabled: boolean;
  state: SupportState;
  maturity: SupportMaturity | null;
  reason: string;
  source: string;
  recoveryHints: RecoveryHint[];
  evidence: string[];
  kind: OptionChipKind;
  ruleId: string;
}

export interface ProjectedFieldState extends ResolvedFieldState {
  state: SupportState;
  maturity: SupportMaturity | null;
  source: string;
  recoveryHints: RecoveryHint[];
  options: ProjectedOptionState[];
}

export interface FieldStateFallback {
  visible?: boolean;
  enabled?: boolean;
  readOnly?: boolean;
  required?: boolean;
}

export interface UnifiedDiagnostic {
  code: string;
  message: string;
  pointer: string;
  normalizedPointer: string | null;
  severity: Severity;
  source: DiagnosticSource;
  kind: DiagnosticKind;
  span: Diagnostic["span"];
  fixes: SuggestedFix[];
  details: Record<string, unknown>;
  recoveryHints: RecoveryHint[];
}

export function normalizePointer(pointer: string): string {
  if (pointer === "/" || pointer === "") return "";
  return pointer.startsWith("/") ? pointer : toJsonPointer(pointer);
}

export function projectFieldState(
  uiState: readonly FieldStateRef[] | null | undefined,
  pointer: string,
  fallback: FieldStateFallback = {}
): ProjectedFieldState {
  const normalized = normalizePointer(pointer);
  const refs = uiState ?? [];
  const fieldRef = findFieldRef(refs, normalized);
  const options = collectOptions(refs, normalized, fieldRef);
  const extra = extras(fieldRef);
  const state = readSupportState(fieldRef?.state) ?? "supported";
  const enabled =
    fieldRef && typeof fieldRef.enabled === "boolean"
      ? fieldRef.enabled
      : (fallback.enabled ?? true);
  const visible =
    fieldRef && typeof fieldRef.visible === "boolean"
      ? fieldRef.visible
      : (fallback.visible ?? true);
  const readOnly = readBoolean(extra, ["read_only", "readOnly"]) ?? (fallback.readOnly ?? false);
  const reason = (fieldRef?.reason ?? "").trim();
  return {
    pointer: normalized || pointer,
    visible,
    enabled,
    required: fallback.required ?? false,
    readOnly,
    reason,
    state,
    maturity: readMaturity(extra.maturity),
    source: readString(extra.source) || (fieldRef ? "provider" : ""),
    recoveryHints: readRecoveryHints(extra),
    options,
  };
}

export function projectOptionState(
  uiState: readonly FieldStateRef[] | null | undefined,
  pointer: string,
  value: unknown
): ProjectedOptionState {
  const field = projectFieldState(uiState, pointer);
  const match = field.options.find((option) => valuesMatch(option.value, value));
  if (match) return match;
  return defaultOption(value);
}

export function indexFieldState(
  uiState: readonly FieldStateRef[] | null | undefined
): Map<string, ProjectedFieldState> {
  const indexed = new Map<string, ProjectedFieldState>();
  for (const pointer of uniqueFieldPointers(uiState ?? [])) {
    indexed.set(pointer, projectFieldState(uiState, pointer));
  }
  return indexed;
}

export function toWidgetFieldState(projected: ProjectedFieldState): ResolvedFieldState {
  return {
    pointer: projected.pointer,
    visible: projected.visible,
    enabled: projected.enabled,
    required: projected.required,
    readOnly: projected.readOnly,
    reason: projected.reason,
  };
}

export function optionChipState(option: ProjectedOptionState): {
  kind: OptionChipKind;
  reason: string;
  message: string;
  ruleId: string;
  evidence: string[];
} {
  return {
    kind: option.kind,
    reason: option.reason,
    message: option.reason,
    ruleId: option.ruleId,
    evidence: option.evidence,
  };
}

export function unifyDiagnostics(
  diagnostics: readonly Diagnostic[] | null | undefined
): UnifiedDiagnostic[] {
  return (diagnostics ?? []).map((diagnostic) => {
    const details = isRecord(diagnostic.details) ? diagnostic.details : {};
    const extra = extras(diagnostic);
    return {
      code: diagnostic.code,
      message: diagnostic.message,
      pointer: diagnostic.pointer ?? "",
      normalizedPointer: diagnostic.normalized_pointer ?? null,
      severity: diagnostic.severity,
      source: diagnostic.source,
      kind: diagnosticKind(diagnostic),
      span: diagnostic.span ?? null,
      fixes: [...(diagnostic.fixes ?? [])],
      details,
      recoveryHints: readRecoveryHints({ ...details, ...extra }),
    } satisfies UnifiedDiagnostic;
  });
}

export function diagnosticKind(diagnostic: Diagnostic): DiagnosticKind {
  const extra = extras(diagnostic);
  const details = isRecord(diagnostic.details) ? diagnostic.details : {};
  const declared = extra.kind ?? details.kind;
  if (typeof declared === "string" && isDiagnosticKind(declared)) return declared;
  if (diagnostic.source === "schema") return "structural";
  if (diagnostic.source === "migration" || diagnostic.source === "service") return "compatibility";
  const haystack = `${diagnostic.code} ${diagnostic.message}`.toLowerCase();
  if (/\bresource\b/.test(haystack)) return "resource";
  if (/\b(unsupported|unavailable|support)\b/.test(haystack)) return "support";
  if (/\bcompat/.test(haystack)) return "compatibility";
  return "semantic";
}

export function valuesMatch(left: unknown, right: unknown): boolean {
  if (jsonEqual(left, right)) return true;
  if (left == null || right == null) return left === right;
  if (typeof left === "object" || typeof right === "object") return false;
  return String(left) === String(right);
}

function uniqueFieldPointers(uiState: readonly FieldStateRef[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const entry of uiState) {
    const pointer = fieldPointerOf(entry);
    if (seen.has(pointer)) continue;
    seen.add(pointer);
    out.push(pointer);
  }
  return out;
}

function findFieldRef(uiState: readonly FieldStateRef[], pointer: string): FieldStateRef | undefined {
  return uiState.find((entry) => fieldPointerOf(entry) === pointer && optionValueOf(entry) === undefined);
}

function collectOptions(
  uiState: readonly FieldStateRef[],
  pointer: string,
  fieldRef: FieldStateRef | undefined
): ProjectedOptionState[] {
  const options: ProjectedOptionState[] = [];
  const seen = new Set<string>();
  const push = (option: ProjectedOptionState): void => {
    const key = optionKey(option.value);
    if (seen.has(key)) return;
    seen.add(key);
    options.push(option);
  };

  const embedded = extras(fieldRef).options;
  if (Array.isArray(embedded)) {
    for (const raw of embedded) {
      if (isRecord(raw) && "value" in raw) push(projectRawOption(raw, fieldRef));
    }
  }

  for (const entry of uiState) {
    if (fieldPointerOf(entry) !== pointer) continue;
    const value = optionValueOf(entry);
    if (value === undefined) continue;
    push(projectRawOption({ ...extras(entry), value, ...entry }, entry));
  }
  return options;
}

function projectRawOption(raw: Record<string, unknown>, owner?: FieldStateRef): ProjectedOptionState {
  const state = readSupportState(raw.state) ?? readSupportState(owner?.state) ?? "supported";
  const available = typeof raw.available === "boolean" ? raw.available : state !== "unsupported" && state !== "unavailable";
  const enabled = typeof raw.enabled === "boolean" ? raw.enabled : available && state !== "unsupported";
  const reason = (readString(raw.reason) || owner?.reason || "").trim();
  const kind = optionKind({ state, available, enabled, raw });
  return {
    value: raw.value,
    available,
    enabled,
    state,
    maturity: readMaturity(raw.maturity),
    reason,
    source: readString(raw.source) || "provider",
    recoveryHints: readRecoveryHints(raw),
    evidence: readEvidence(raw),
    kind,
    ruleId: readString(raw.rule_id) || readString(raw.ruleId) || readString(raw.source) || "",
  };
}

function optionKind(input: {
  state: SupportState;
  available: boolean;
  enabled: boolean;
  raw: Record<string, unknown>;
}): OptionChipKind {
  const declared = input.raw.kind;
  if (declared === "warning" || declared === "disabled" || declared === "experimental" || declared === "enabled") {
    return declared;
  }
  if (input.raw.severity === "warning") return "warning";
  if (!input.available || !input.enabled || input.state === "unsupported" || input.state === "unavailable") {
    return "disabled";
  }
  if (input.state === "experimental" || input.raw.maturity === "experimental") return "experimental";
  return "enabled";
}

function defaultOption(value: unknown): ProjectedOptionState {
  return {
    value,
    available: true,
    enabled: true,
    state: "supported",
    maturity: null,
    reason: "",
    source: "",
    recoveryHints: [],
    evidence: [],
    kind: "enabled",
    ruleId: "",
  };
}

function fieldPointerOf(entry: FieldStateRef): string {
  const extra = extras(entry);
  const explicit = extra.field_pointer ?? extra.fieldPointer;
  if (typeof explicit === "string" && explicit.length > 0) return normalizePointer(explicit);
  const pointer = normalizePointer(entry.pointer);
  const hash = pointer.indexOf("#");
  if (hash > 0) return pointer.slice(0, hash);
  const split = pointer.indexOf("::");
  if (split > 0) return pointer.slice(0, split);
  return pointer;
}

function optionValueOf(entry: FieldStateRef): unknown {
  const extra = extras(entry);
  if ("option" in extra) return extra.option;
  if ("option_value" in extra) return extra.option_value;
  if ("optionValue" in extra) return extra.optionValue;
  const pointer = entry.pointer ?? "";
  const hash = pointer.indexOf("#");
  if (hash > 0) return decodeOptionToken(pointer.slice(hash + 1));
  const split = pointer.indexOf("::");
  if (split > 0) return decodeOptionToken(pointer.slice(split + 2));
  return undefined;
}

function decodeOptionToken(token: string): unknown {
  try {
    return JSON.parse(token) as unknown;
  } catch {
    try {
      return JSON.parse(decodeURIComponent(token)) as unknown;
    } catch {
      return token;
    }
  }
}

function optionKey(value: unknown): string {
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function extras(value: object | undefined): Record<string, unknown> {
  return isRecord(value) ? value : {};
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function readSupportState(value: unknown): SupportState | null {
  return typeof value === "string" && (SUPPORT_STATES as readonly string[]).includes(value)
    ? (value as SupportState)
    : null;
}

function readMaturity(value: unknown): SupportMaturity | null {
  return typeof value === "string" && (SUPPORT_MATURITIES as readonly string[]).includes(value)
    ? (value as SupportMaturity)
    : null;
}

function readBoolean(record: Record<string, unknown>, keys: string[]): boolean | undefined {
  for (const key of keys) {
    if (typeof record[key] === "boolean") return record[key] as boolean;
  }
  return undefined;
}

function readString(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function readRecoveryHints(record: Record<string, unknown>): RecoveryHint[] {
  const raw = record.recovery_hints ?? record.recoveryHints;
  if (!Array.isArray(raw)) return [];
  return raw.filter((item): item is RecoveryHint => {
    return isRecord(item) && typeof item.action === "string";
  }).map((item) => ({
    action: item.action,
    message: typeof item.message === "string" ? item.message : "",
  }));
}

function readEvidence(record: Record<string, unknown>): string[] {
  const raw = record.evidence;
  if (!Array.isArray(raw)) return [];
  return raw.map((item) => {
    if (typeof item === "string") return item;
    if (isRecord(item) && typeof item.reference === "string") return item.reference;
    return String(item);
  });
}

function isDiagnosticKind(value: string): value is DiagnosticKind {
  return (DIAGNOSTIC_KINDS as readonly string[]).includes(value);
}
