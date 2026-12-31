/**
 * Questions of a provider page and the ready setup that the answers lead to.
 *
 * The provider lists, for each workflow, the answers it fits, the values that make the workflow
 * (`identity`) and values to begin with (`starting_values`). Studio knows none of them by name.
 */

import { cloneJson, jsonEqual } from "../platform/document_store.ts";
import { getAtPointer, parsePointer } from "../schema/schema_pointer.ts";

export interface QuestionOption {
  id: string;
  label: string;
  description: string;
}

export interface GuidedQuestion {
  id: string;
  text: string;
  options: QuestionOption[];
}

export interface SeedValue {
  path: string;
  value: unknown;
}

export interface GuidedWorkflow {
  id: string;
  title: string;
  description: string;
  answers: Record<string, string[]>;
  identity: SeedValue[];
  startingValues: SeedValue[];
}

/** Option id by question id. */
export type Answers = Readonly<Record<string, string>>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

/** Questions are an addition to a page: one that Studio cannot read is left out, the page stays. */
export function parseQuestions(raw: unknown): GuidedQuestion[] {
  if (!Array.isArray(raw)) return [];
  return raw.filter(isRecord).flatMap((item) => {
    const options = (Array.isArray(item["options"]) ? item["options"] : [])
      .filter(isRecord)
      .map((option) => ({
        id: text(option["id"]),
        label: text(option["label"]) || text(option["id"]),
        description: text(option["description"]),
      }))
      .filter((option) => option.id !== "");
    const question = { id: text(item["id"]), text: text(item["text"]), options };
    return question.id !== "" && question.text !== "" && options.length > 0 ? [question] : [];
  });
}

/** Workflows that answers can lead to; the others are not for the questions. */
export function parseWorkflows(raw: unknown): GuidedWorkflow[] {
  if (!Array.isArray(raw)) return [];
  return raw.filter(isRecord).flatMap((item) => {
    const answers = isRecord(item["answers"]) ? item["answers"] : {};
    const named = Object.entries(answers).filter(([, options]) => Array.isArray(options));
    const identity = seedValues(item["identity"]);
    const startingValues = seedValues(item["starting_values"]);
    if (text(item["id"]) === "" || named.length === 0 || identity === null || startingValues === null) return [];
    return [
      {
        id: text(item["id"]),
        title: text(item["title"]) || text(item["id"]),
        description: text(item["description"]),
        answers: Object.fromEntries(named.map(([id, options]) => [id, (options as unknown[]).map(String)])),
        identity,
        startingValues,
      },
    ];
  });
}

/** Null when there is an operation that Studio does not know; half a setup would be wrong. */
function seedValues(raw: unknown): SeedValue[] | null {
  if (raw === undefined || raw === null) return [];
  if (!Array.isArray(raw)) return null;
  const values: SeedValue[] = [];
  for (const op of raw) {
    if (!isRecord(op) || op["op"] !== "add" || !text(op["path"]).startsWith("/") || !("value" in op)) return null;
    values.push({ path: text(op["path"]), value: op["value"] });
  }
  return values;
}

/** Workflows that the answers so far leave open. */
export function openWorkflows(workflows: readonly GuidedWorkflow[], answers: Answers): GuidedWorkflow[] {
  return workflows.filter((workflow) =>
    Object.entries(workflow.answers).every(([id, options]) => {
      const answer = answers[id];
      return answer === undefined || options.includes(answer);
    })
  );
}

export interface QuestionView {
  question: GuidedQuestion;
  answer: string | undefined;
  /** Options that lead to no workflow after the answers above. */
  withoutSetup: ReadonlySet<string>;
}

export interface GuidedState {
  questions: QuestionView[];
  /** `open`: an answer is missing. */
  outcome: "open" | "matched" | "unmatched";
  workflow: GuidedWorkflow | null;
}

/** Go through the questions in order; one whose answer changes nothing any more is left out. */
export function guide(
  questions: readonly GuidedQuestion[],
  workflows: readonly GuidedWorkflow[],
  answers: Answers
): GuidedState {
  const views: QuestionView[] = [];
  const given: Record<string, string> = {};
  let missing = false;
  for (const question of questions) {
    const led = question.options.map((option) =>
      openWorkflows(workflows, { ...given, [question.id]: option.id }).map((workflow) => workflow.id).join(" ")
    );
    if (led.every((ids) => ids === led[0])) continue;
    const answer = question.options.some((option) => option.id === answers[question.id]) ? answers[question.id] : undefined;
    views.push({
      question,
      answer,
      withoutSetup: new Set(question.options.filter((_, index) => led[index] === "").map((option) => option.id)),
    });
    if (answer === undefined) missing = true;
    else given[question.id] = answer;
  }
  const left = openWorkflows(workflows, given);
  if (left.length === 0) return { questions: views, outcome: "unmatched", workflow: null };
  if (missing) return { questions: views, outcome: "open", workflow: null };
  const only = left.length === 1 ? left[0]! : null;
  return { questions: views, outcome: only ? "matched" : "unmatched", workflow: only };
}

/** Value that the application uses for a field the document leaves out; undefined when not known. */
export type DefaultAt = (pointer: string) => unknown;

export interface SeedResult {
  document: unknown;
  /** Values in the document that the setup replaces. */
  replaced: { pointer: string; before: unknown; after: unknown }[];
  /** Values to begin with that the document lacks. */
  filled: string[];
  /** Fields where the document has another value than the setup would begin with. */
  kept: string[];
  /** Values that an earlier setup filled in and this one says nothing about. */
  leftOver: string[];
  /** The values to begin with that are in the new document because of a setup. */
  seeded: SeedValue[];
}

/**
 * The identity is set whatever is there; a starting value only where the document has nothing.
 * A value that an earlier setup filled in, and that is still the same, counts as nothing.
 */
export function applySetup(
  document: unknown,
  workflow: GuidedWorkflow,
  defaultAt: DefaultAt = () => undefined,
  earlier: readonly SeedValue[] = []
): SeedResult {
  const next = isRecord(document) ? cloneJson(document) : {};
  const untouched = earlier.filter(({ path, value }) => jsonEqual(getAtPointer(next, path).value, value));
  const result: SeedResult = { document: next, replaced: [], filled: [], kept: [], leftOver: [], seeded: [] };
  for (const { path, value } of workflow.identity) {
    const before = getAtPointer(next, path).value;
    if (before !== undefined && before !== null && !jsonEqual(before, value)) {
      result.replaced.push({ pointer: path, before, after: value });
    }
    setValue(next, path, value);
  }
  for (const entry of workflow.startingValues) {
    const { path, value } = entry;
    const before = getAtPointer(next, path).value;
    const absent = before === undefined || before === null;
    if (!absent && !untouched.some((item) => item.path === path)) {
      if (!jsonEqual(before, value)) result.kept.push(path);
      continue;
    }
    result.seeded.push(entry);
    if (jsonEqual(before, value)) continue;
    setValue(next, path, value);
    if (!absent || !jsonEqual(defaultAt(path), value)) result.filled.push(path);
  }
  const mentioned = [...workflow.identity, ...workflow.startingValues].map((item) => item.path);
  const rest = untouched.filter(({ path }) => !mentioned.includes(path));
  result.leftOver.push(...rest.map((item) => item.path));
  result.seeded.push(...rest);
  return result;
}

function setValue(root: Record<string, unknown>, path: string, value: unknown): void {
  const tokens = parsePointer(path);
  const last = tokens.pop();
  let node = root;
  for (const token of tokens) {
    const child = node[token];
    if (child === undefined || child === null) node[token] = {};
    else if (!isRecord(child)) throw new Error(`${path} cannot be set, because ${token} is not a block`);
    node = node[token] as Record<string, unknown>;
  }
  if (last !== undefined) node[last] = cloneJson(value);
}

/** Whether a configuration already is this workflow, also through the defaults of the application. */
export function usesSetup(document: unknown, workflow: GuidedWorkflow, defaultAt: DefaultAt = () => undefined): boolean {
  return (
    workflow.identity.length > 0 &&
    workflow.identity.every(({ path, value }) =>
      jsonEqual(getAtPointer(document, path).value ?? defaultAt(path) ?? null, value ?? null)
    )
  );
}

/** The answers behind a configuration that already is one of the workflows. */
export function answersOf(
  document: unknown,
  workflows: readonly GuidedWorkflow[],
  defaultAt?: DefaultAt
): Record<string, string> {
  if (!isRecord(document)) return {};
  // Defaults alone are no choice of the user.
  const same = workflows.filter(
    (workflow) =>
      usesSetup(document, workflow, defaultAt) &&
      workflow.identity.some(({ path }) => getAtPointer(document, path).value !== undefined)
  );
  if (same.length !== 1) return {};
  const single = Object.entries(same[0]!.answers).filter(([, options]) => options.length === 1);
  return Object.fromEntries(single.map(([id, options]) => [id, options[0]!]));
}
