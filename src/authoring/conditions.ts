/**
 * Closed, depth-limited condition AST so a profile cannot become a
 * programming language.
 */

import type { Comparison, Condition, ConditionGroup, ConditionNot } from "./authoring_types.ts";
import { POINTER_ABSENT, pointerExists, resolvePointer } from "./pointers.ts";

export const MAX_CONDITION_DEPTH = 4;
export const MAX_CONDITION_TERMS = 16;

export function isComparison(condition: Condition): condition is Comparison {
  return (
    condition.op === "equals" ||
    condition.op === "not_equals" ||
    condition.op === "in" ||
    condition.op === "not_in" ||
    condition.op === "exists" ||
    condition.op === "not_exists"
  );
}

export function isConditionGroup(condition: Condition): condition is ConditionGroup {
  return condition.op === "all_of" || condition.op === "any_of";
}

export function isConditionNot(condition: Condition): condition is ConditionNot {
  return condition.op === "not";
}

export function conditionDepth(condition: Condition): number {
  if (isConditionGroup(condition)) {
    return 1 + Math.max(...condition.conditions.map(conditionDepth));
  }
  if (isConditionNot(condition)) {
    return 1 + conditionDepth(condition.condition);
  }
  return 1;
}

export function conditionPointers(condition: Condition): string[] {
  if (isConditionGroup(condition)) {
    return condition.conditions.flatMap(conditionPointers);
  }
  if (isConditionNot(condition)) {
    return conditionPointers(condition.condition);
  }
  return [condition.pointer];
}

export function jsonEqual(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (typeof left === "boolean" || typeof right === "boolean") {
    return typeof left === "boolean" && typeof right === "boolean" && left === right;
  }
  if (typeof left === "number" && typeof right === "number") return left === right;
  if (Array.isArray(left) || Array.isArray(right)) {
    if (!Array.isArray(left) || !Array.isArray(right) || left.length !== right.length) return false;
    return left.every((item, i) => jsonEqual(item, right[i]));
  }
  if (left !== null && right !== null && typeof left === "object" && typeof right === "object") {
    const a = left as Record<string, unknown>;
    const b = right as Record<string, unknown>;
    const keys = Object.keys(a);
    if (keys.length !== Object.keys(b).length) return false;
    return keys.every(
      (key) => Object.prototype.hasOwnProperty.call(b, key) && jsonEqual(a[key], b[key])
    );
  }
  return false;
}

/**
 * Total, side-effect-free evaluation. A missing pointer is false (except
 * `not_exists` / `not_equals`, where absence is the point).
 */
export function evaluateCondition(condition: Condition, document: unknown): boolean {
  if (isConditionGroup(condition)) {
    const results = condition.conditions.map((child) => evaluateCondition(child, document));
    return condition.op === "all_of" ? results.every(Boolean) : results.some(Boolean);
  }
  if (isConditionNot(condition)) {
    return !evaluateCondition(condition.condition, document);
  }
  if (condition.op === "exists") return pointerExists(document, condition.pointer);
  if (condition.op === "not_exists") return !pointerExists(document, condition.pointer);

  const actual = resolvePointer(document, condition.pointer, POINTER_ABSENT);
  const present = actual !== POINTER_ABSENT;
  if (condition.op === "equals") return present && jsonEqual(actual, condition.value);
  if (condition.op === "not_equals") return !present || !jsonEqual(actual, condition.value);
  if (condition.op === "in") {
    return (
      present && Array.isArray(condition.value) && condition.value.some((item) => jsonEqual(actual, item))
    );
  }
  return (
    !present ||
    !Array.isArray(condition.value) ||
    !condition.value.some((item) => jsonEqual(actual, item))
  );
}
