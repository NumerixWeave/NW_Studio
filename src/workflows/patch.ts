/**
 * Visible auto-fixes: a `suggested_patch` becomes `VisiblePatch` entries shown
 * before `applyPatch`. Unlike `applyDefaultPatch` (seed defaults, no diff), the
 * user sees every change. Both share the dotted-path helpers.
 */

import { readDottedPath, writeDottedPath } from "./constraint_engine.ts";
import type {
  ClauseMap,
  ClauseValue,
  ConstraintRule,
  DisabledOption,
  FormState,
} from "./workflow_types.ts";
import type { FormStateValue } from "../types.ts";

/** One inspectable change; `from` is `undefined` when the form has not set `path`. */
export interface VisiblePatch {
  path: string;
  from: FormStateValue | undefined;
  to: FormStateValue;
  ruleId: string | null;
  reason: string;
}

function isScalarClauseValue(v: ClauseValue): v is string | number | boolean {
  return typeof v === "string" || typeof v === "number" || typeof v === "boolean";
}

/** Turn a `suggested_patch` into visible entries; a predicate value has no write target and throws. */
export function buildPatch(
  suggested: ClauseMap,
  meta: { ruleId: string | null; reason: string },
  formState: FormState
): VisiblePatch[] {
  const patch: VisiblePatch[] = [];
  for (const [path, to] of Object.entries(suggested)) {
    if (!isScalarClauseValue(to)) {
      throw new Error(
        `patch.ts: suggested_patch value at "${path}" must be a concrete scalar, ` +
          `got predicate ${JSON.stringify(to)}`
      );
    }
    patch.push({
      path,
      from: readDottedPath(formState, path),
      to,
      ruleId: meta.ruleId,
      reason: meta.reason,
    });
  }
  return patch;
}

/** The auto-fix for a `disabled_options` entry, labelled as `optionState` labels it; `[]` without a patch. */
export function patchForDisabledOption(
  option: DisabledOption,
  formState: FormState
): VisiblePatch[] {
  if (!option.suggested_patch) return [];
  return buildPatch(
    option.suggested_patch,
    { ruleId: option.source, reason: option.reason },
    formState
  );
}

/** The auto-fix for a fired `rule`; `[]` when it carries no `suggested_patch`. */
export function patchForRule(rule: ConstraintRule, formState: FormState): VisiblePatch[] {
  if (!rule.suggested_patch) return [];
  return buildPatch(rule.suggested_patch, { ruleId: rule.id, reason: rule.message }, formState);
}

/** Apply an inspected `patch`, returning a new `FormState`. */
export function applyPatch(formState: FormState, patch: VisiblePatch[]): FormState {
  const next = JSON.parse(JSON.stringify(formState)) as Record<string, unknown>;
  for (const entry of patch) {
    writeDottedPath(next, entry.path, entry.to);
  }
  return next as FormState;
}

/** One-line summary of a change for a diff chip; an unset `from` renders as `"(unset)"`. */
export function formatPatchEntry(entry: VisiblePatch): string {
  const from = entry.from === undefined ? "(unset)" : JSON.stringify(entry.from);
  return `${entry.path}: ${from} → ${JSON.stringify(entry.to)} — ${entry.reason}`;
}
