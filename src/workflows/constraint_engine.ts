/**
 * Option enablement from an injected constraint manifest; no hard-coded rules.
 * Precedence (first match wins): `disabled_options`; a triggered config-scope
 * rule whose `requires` fails (warning, or disabled when `rejected`);
 * `allowed_options` (experimental); `exposure_levels`; otherwise enabled.
 * `material`-scope rules are skipped: their relative paths never match a form path.
 */

import type {
  ClauseValue,
  ConstraintManifest,
  ConstraintRule,
  FormState,
} from "./workflow_types.ts";
import type { FormStateValue } from "../types.ts";

export type EvidenceRef = string;

export type OptionValue = string | number | boolean | null;

/** The state of one option value in the current form; components never invent their own. */
export type OptionState =
  | { kind: "enabled" }
  | { kind: "disabled"; reason: string; ruleId: string }
  | { kind: "warning"; message: string; ruleId: string }
  | { kind: "experimental"; message: string; evidence: EvidenceRef[] };

export interface ConstraintEngine {
  /** The `OptionState` for setting `path` to `value`; enabled when nothing in the manifest gates it. */
  optionState(
    path: string,
    value: OptionValue,
    formState: FormState,
    workflowId: string | null
  ): OptionState;
}

// Dotted-path helpers shared with patch.ts, so the engine reads a path exactly
// as a patch writes it. `undefined` marks a missing key, distinct from `null`
// (the backend's `_MISSING` sentinel).

const ARRAY_WILDCARD_SEGMENT_RE = /^([^[\]]+)\[\]$/;

function hasOwn(obj: object, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

/** Resolve a plain dotted `path` (no `[]`); `undefined` if any segment is missing. */
export function readDottedPath(obj: unknown, path: string): FormStateValue | undefined {
  let cur: unknown = obj;
  for (const part of path.split(".")) {
    if (cur !== null && typeof cur === "object" && !Array.isArray(cur) && hasOwn(cur, part)) {
      cur = (cur as Record<string, unknown>)[part];
    } else {
      return undefined;
    }
  }
  return cur as FormStateValue;
}

/**
 * Write `value` at `dottedPath` in place, creating intermediate objects. A
 * trailing-`[]` segment resolves to index 0 (created if absent); any other
 * bracket shape throws.
 */
export function writeDottedPath(
  root: Record<string, unknown>,
  dottedPath: string,
  value: FormStateValue
): void {
  const parts = dottedPath.split(".");
  const isIndex = (segment: string): boolean => /^\d+$/.test(segment);
  let cur: Record<string, unknown> | unknown[] = root;
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i] as string;
    const isLast = i === parts.length - 1;

    const arrayMatch = ARRAY_WILDCARD_SEGMENT_RE.exec(part);
    if (arrayMatch) {
      if (isLast) {
        throw new Error(
          `writeDottedPath: array-wildcard segment "${part}" cannot be the terminal ` +
            `path component in "${dottedPath}"`
        );
      }
      const container = cur as Record<string, unknown>;
      const key = arrayMatch[1] as string;
      const existing = container[key];
      const arr: unknown[] = Array.isArray(existing) ? existing : [];
      if (!Array.isArray(existing)) container[key] = arr;
      let elem = arr[0];
      if (!elem || typeof elem !== "object" || Array.isArray(elem)) {
        elem = {};
        arr[0] = elem;
      }
      cur = elem as Record<string, unknown>;
      continue;
    }

    if (part.includes("[") || part.includes("]")) {
      throw new Error(`writeDottedPath: unsupported bracket segment "${part}" in "${dottedPath}"`);
    }

    // A numeric segment indexes the existing array instead of replacing it with an
    // object keyed "0".
    if (Array.isArray(cur) && isIndex(part)) {
      const idx = Number(part);
      if (isLast) {
        cur[idx] = value;
        return;
      }
      const wantArray = isIndex(parts[i + 1] as string);
      const child = cur[idx];
      if (child && typeof child === "object" && Array.isArray(child) === wantArray) {
        cur = child as Record<string, unknown> | unknown[];
      } else {
        const created: Record<string, unknown> | unknown[] = wantArray ? [] : {};
        cur[idx] = created;
        cur = created;
      }
      continue;
    }

    const container = cur as Record<string, unknown>;
    if (isLast) {
      container[part] = value;
      return;
    }
    const wantArray = isIndex(parts[i + 1] as string);
    const next = container[part];
    if (next && typeof next === "object" && Array.isArray(next) === wantArray) {
      cur = next as Record<string, unknown> | unknown[];
    } else {
      const created: Record<string, unknown> | unknown[] = wantArray ? [] : {};
      container[part] = created;
      cur = created;
    }
  }
}

function isPredicate(spec: ClauseValue): boolean {
  return spec !== null && typeof spec === "object" && !Array.isArray(spec);
}

/**
 * True iff `actual` (`undefined` = missing) satisfies clause `spec`: scalar
 * equality, `{present}`, or a numeric bound. Non-numbers, booleans included,
 * never satisfy a bound. Mirrors `constraint_manifest._match_scalar`.
 */
function matchScalar(actual: FormStateValue | undefined, spec: ClauseValue): boolean {
  if (isPredicate(spec)) {
    const pred = spec as Record<string, unknown>;
    if ("present" in pred) {
      const present = actual !== undefined && actual !== null;
      return present === Boolean(pred["present"]);
    }
    if (typeof actual !== "number") return false;
    if ("gt" in pred) return actual > (pred["gt"] as number);
    if ("gte" in pred) return actual >= (pred["gte"] as number);
    if ("lt" in pred) return actual < (pred["lt"] as number);
    if ("lte" in pred) return actual <= (pred["lte"] as number);
    return false;
  }
  if (actual === undefined) return false;
  return actual === spec;
}

/** True iff `obj` satisfies clause `(path, spec)`; a `[]` wildcard holds if any element does. */
function clauseHolds(obj: unknown, path: string, spec: ClauseValue): boolean {
  const wildcard = path.indexOf("[]");
  if (wildcard !== -1) {
    const head = path.slice(0, wildcard).replace(/\.$/, "");
    const tail = path.slice(wildcard + 2).replace(/^\./, "");
    const seq = readDottedPath(obj, head);
    if (!Array.isArray(seq)) return false;
    return seq.some((elem) =>
      matchScalar(tail ? readDottedPath(elem, tail) : (elem as FormStateValue), spec)
    );
  }
  return matchScalar(readDottedPath(obj, path), spec);
}

/** True iff a config-scope rule fires: every `when` holds and some `requires` does not. */
function configRuleFires(rule: ConstraintRule, config: FormState): boolean {
  for (const [p, spec] of Object.entries(rule.when)) {
    if (!clauseHolds(config, p, spec)) return false;
  }
  for (const [p, spec] of Object.entries(rule.requires)) {
    if (!clauseHolds(config, p, spec)) return true;
  }
  return false;
}

/** True iff `String(value)` equals the manifest's (always-string) option value. */
function sameOptionValue(manifestValue: string, value: OptionValue): boolean {
  return String(value) === manifestValue;
}

function withOption(formState: FormState, path: string, value: OptionValue): FormState {
  const next = JSON.parse(JSON.stringify(formState)) as Record<string, unknown>;
  writeDottedPath(next, path, value);
  return next as FormState;
}

/** Build an engine over `manifest`; a `null` manifest reports every option enabled. */
export function createConstraintEngine(manifest: ConstraintManifest | null): ConstraintEngine {
  return {
    optionState(
      path: string,
      value: OptionValue,
      formState: FormState,
      // Not consulted: current manifests are not keyed by workflow.
      _workflowId: string | null
    ): OptionState {
      if (manifest === null) return { kind: "enabled" };

      // 1. Hard disable.
      const disabled = manifest.disabled_options.find(
        (o) => o.path === path && sameOptionValue(o.value, value)
      );
      if (disabled) {
        return { kind: "disabled", reason: disabled.reason, ruleId: disabled.source };
      }

      // 2. A config rule this choice triggers whose requirement is unmet. The
      //    what-if form is cloned only when some rule's `when` names this path.
      let hypothetical: FormState | null = null;
      for (const rule of manifest.rules) {
        if (rule.scope !== "config" || rule.severity !== "error") continue;
        if (!hasOwn(rule.when, path)) continue;
        if (hypothetical === null) hypothetical = withOption(formState, path, value);
        if (!configRuleFires(rule, hypothetical)) continue;
        return rule.kind === "rejected"
          ? { kind: "disabled", reason: rule.message, ruleId: rule.id }
          : { kind: "warning", message: rule.message, ruleId: rule.id };
      }

      // 3. Source-backed advanced option.
      const allowed = manifest.allowed_options.find(
        (o) => o.path === path && sameOptionValue(o.value, value)
      );
      if (allowed) {
        return {
          kind: "experimental",
          message: allowed.corrects_claim,
          evidence: [...allowed.evidence],
        };
      }

      // 4. Exposure-gated option.
      const exposure = manifest.exposure_levels.find(
        (e) => e.path === path && sameOptionValue(e.value, value)
      );
      if (exposure) {
        if (exposure.exposure === "advanced" || exposure.exposure === "experimental") {
          return { kind: "experimental", message: exposure.note ?? "", evidence: [] };
        }
        // An exposure "disabled" with no `disabled_options` twin is still honored.
        if (exposure.exposure === "disabled") {
          return {
            kind: "disabled",
            reason:
              exposure.note ?? `exposure_levels marks ${exposure.path}=${exposure.value} disabled`,
            ruleId: `exposure:${exposure.path}=${exposure.value}`,
          };
        }
      }

      // 5. Nothing gates this option.
      return { kind: "enabled" };
    },
  };
}
