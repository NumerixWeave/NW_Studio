/** The questions at the top of a guided page, and the ready setup they lead to. */

import {
  applySetup,
  guide,
  usesSetup,
  type Answers,
  type DefaultAt,
  type GuidedQuestion,
  type GuidedWorkflow,
  type SeedResult,
  type SeedValue,
} from "../authoring/guided_questions.ts";
import { OPT_IN_FIELD } from "../schema/experimental.ts";
import { valueText } from "../platform/value_summary.ts";

export interface QuestionsPanelOptions {
  questions: readonly GuidedQuestion[];
  workflows: readonly GuidedWorkflow[];
  /** What the provider says when no setup fits. */
  unmatched: string;
  answers: Answers;
  document: unknown;
  defaultAt: DefaultAt;
  /** Values that an earlier setup filled in. */
  earlier: readonly SeedValue[];
  /** The user pressed the button for changes that are no longer the right ones. */
  outdated: boolean;
  /** Name of a field, for the list of values that change. */
  labelOf: (pointer: string) => string;
  onAnswer: (questionId: string, optionId: string) => void;
  /** `changes` is what the panel showed, see `changesOf`. */
  onApply: (workflow: GuidedWorkflow, changes: string) => void;
}

export function renderQuestionsPanel(options: QuestionsPanelOptions): HTMLElement {
  const state = guide(options.questions, options.workflows, options.answers);
  const root = document.createElement("section");
  root.className = "nw-questions";
  root.setAttribute("data-guided-questions", "");
  root.setAttribute("aria-label", "Questions about the case");
  for (const { question, answer, withoutSetup } of state.questions) {
    const group = document.createElement("fieldset");
    group.setAttribute("data-question", question.id);
    const legend = document.createElement("legend");
    legend.textContent = question.text;
    const choices = document.createElement("div");
    choices.className = "nw-questions__options";
    for (const option of question.options) {
      const label = document.createElement("label");
      const input = document.createElement("input");
      input.type = "radio";
      input.name = `nw-question-${question.id}`;
      input.id = `nw-question-${question.id}-${option.id}`;
      input.value = option.id;
      input.checked = option.id === answer;
      input.addEventListener("change", () => options.onAnswer(question.id, option.id));
      const copy = document.createElement("span");
      const name = document.createElement("strong");
      name.textContent = option.label;
      const description = document.createElement("small");
      description.textContent = withoutSetup.has(option.id)
        ? `${option.description} No ready setup with the answers above.`.trim()
        : option.description;
      if (withoutSetup.has(option.id)) label.setAttribute("data-without-setup", "");
      copy.append(name, description);
      label.append(input, copy);
      choices.appendChild(label);
    }
    group.append(legend, choices);
    root.appendChild(group);
  }
  const outcome = document.createElement("div");
  outcome.className = "nw-questions__outcome";
  outcome.setAttribute("role", "status");
  outcome.tabIndex = -1;
  outcome.setAttribute("data-question-outcome", state.outcome);
  root.appendChild(outcome);
  if (state.outcome === "unmatched") {
    outcome.textContent = options.unmatched || "There is no ready setup for these answers. Set the fields below yourself.";
  } else if (state.workflow) {
    renderSetup(outcome, state.workflow, options);
  }
  return root;
}

function renderSetup(host: HTMLElement, workflow: GuidedWorkflow, options: QuestionsPanelOptions): void {
  const title = document.createElement("strong");
  title.textContent = workflow.title;
  host.appendChild(title);
  const say = (text: string, mark: string): void => {
    if (text === "") return;
    const line = document.createElement("p");
    line.setAttribute(mark, "");
    line.textContent = text;
    host.appendChild(line);
  };
  const names = (pointers: readonly string[]): string => pointers.map(options.labelOf).join(", ");
  say(workflow.description, "data-setup-description");
  let result: SeedResult;
  try {
    result = applySetup(options.document, workflow, options.defaultAt, options.earlier);
  } catch (error) {
    say(`This setup does not fit the configuration: ${error instanceof Error ? error.message : String(error)}.`, "data-setup-error");
    return;
  }
  const inUse = usesSetup(options.document, workflow, options.defaultAt);
  if (inUse) say("The configuration uses this setup.", "data-setup-in-use");
  if (options.outdated) say("The configuration has changed since. Look at the changes again.", "data-setup-outdated");
  if (result.replaced.length > 0) {
    say("It replaces these values:", "data-setup-replaces-title");
    const list = document.createElement("ul");
    list.setAttribute("data-setup-replaces", "");
    for (const change of result.replaced) {
      const item = document.createElement("li");
      item.textContent = `${options.labelOf(change.pointer)}: ${valueText(change.before)} → ${valueText(change.after)}`;
      list.appendChild(item);
    }
    host.appendChild(list);
  }
  if (result.filled.length > 0) {
    const intro = inUse ? "These values to begin with are missing" : "It fills in values to begin with, which you can change";
    say(`${intro}: ${names(result.filled)}.`, "data-setup-fills");
  }
  if (result.kept.length > 0) say(`Your own values stay: ${names(result.kept)}.`, "data-setup-keeps");
  if (result.leftOver.length > 0) {
    say(`These values came with an earlier setup and stay; check them: ${names(result.leftOver)}.`, "data-setup-left-over");
  }
  if (inUse && result.filled.length === 0) return;
  if (!inUse && workflow.identity.some(({ path, value }) => path === `/${OPT_IN_FIELD}` && value === true)) {
    say("It uses experimental options and permits them in this configuration.", "data-setup-experimental");
  }
  const apply = document.createElement("button");
  apply.type = "button";
  apply.id = "nw-use-setup";
  apply.className = "nw-button nw-button--primary";
  apply.setAttribute("data-use-setup", workflow.id);
  apply.textContent = inUse ? "Fill in the missing values" : "Use this setup";
  apply.addEventListener("click", () => options.onApply(workflow, changesOf(result)));
  host.appendChild(apply);
}

/** What the user was told about; the same text means the same changes. */
export function changesOf({ replaced, filled, kept, leftOver }: SeedResult): string {
  return JSON.stringify([replaced, filled, kept, leftOver]);
}
