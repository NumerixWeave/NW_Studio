/** What the sections "Forces", "Energies" and the two for J have in common: steps, open questions, start, stop, reasons. */

import { messageOf } from "../platform/results_folder.ts";
import type { Facts, Kind, Question, Selection } from "../platform/run_analysis.ts";
import { createButton, labelledInput, labelledSelect } from "../ui/components.ts";
import { muchToRead, STATUS, type CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions, Section } from "./analysis_panel.ts";
import type { SelectionSection } from "./analysis_selection.ts";

export interface QuestionOptions {
  title: string;
  /** Begins the names by which tests and styles find the inputs. */
  id: string;
  controls: HTMLElement[];
  /** Throws an error with the reason while something is missing. */
  question(): Omit<Question, "steps" | "given">;
  /** Another choice needs other inputs. */
  paint(): void;
  /** The answer is for the step on the screen only. */
  isOneStep?(): boolean;
  /** The answer has steps of its own, whatever is saved. */
  hasOwnSteps?(): boolean;
}

export interface QuestionSection extends Section {
  close(): void;
}

/** The selection, when it is one of nodes or of elements as wanted. */
export function selectedOf(selection: SelectionSection, of: Kind): Selection {
  const now = selection.now();
  if (!now) throw new Error(`Select ${of} above.`);
  if (now.of !== of) throw new Error(`The selection above is one of ${now.of}. Select ${of}.`);
  return now;
}

export function questionSection(options: AnalysisOptions, curves: CurveSection, answers: Answers, own: QuestionOptions): QuestionSection {
  const { shell, runId, overview } = options;
  const { version } = overview;
  let facts: Facts | null = null;
  /** The question that the facts belong to, also while they are looked up. */
  let factsFor = "";
  let problem = "";
  let asking = 0;
  let isLooking = false;
  let isWorking = false;
  let isStopped = false;
  let isClosed = false;
  let agreed = "";
  /** The question about much data that "Read it" answers. */
  let offered = "";
  /** Forces did not balance, or were refused, so the user may have to correct what the run says. */
  let isDoubted = false;

  const which = labelledSelect("Steps", `${own.id}-steps`, [["all", "all steps"], ["shown", "the step on the screen"], ["some", "some steps"]]);
  const from = labelledInput("From step", `${own.id}-from`, "number");
  const to = labelledInput("to step", `${own.id}-to`, "number");
  const every = labelledInput("Every so many saved steps", `${own.id}-every`, "number", "1");
  const button = (text: string, id: string, onClick: () => void): HTMLButtonElement => {
    const made = createButton(text, { size: "small", onClick });
    made.setAttribute(`data-${own.id}`, id);
    return made;
  };
  const start = button("Compute", "start", () => void compute());
  const stop = button("Stop", "stop", () => {
    isStopped = true;
    void shell.stop().catch(say);
  });
  const again = button("Look again", "again", () => void look(true));
  const form = answers.form();
  const about = document.createElement("p");
  about.className = "nw-field__hint";
  about.setAttribute("role", "status");
  about.setAttribute(`data-${own.id}-about`, "");
  const missing = document.createElement("ul");
  missing.className = "nw-analysis__changes";
  missing.setAttribute("aria-live", "polite");
  missing.setAttribute(`data-${own.id}-missing`, "");
  const found = document.createElement("p");
  found.className = "nw-field__hint";
  found.setAttribute(`data-${own.id}-found`, "");
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute(`data-${own.id}-news`, "");
  const rows = [own.controls, [which.label, from.label, to.label, every.label]].map(rowOf);
  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", own.title);
  const title = document.createElement("h4");
  title.textContent = own.title;
  root.append(title, ...rows, form.root, found, about, missing, rowOf([start, stop, again]), news);
  for (const row of rows) row.addEventListener("change", refresh);
  paint();

  function say(error: unknown): void {
    if (!isClosed) news.textContent = messageOf(error);
  }

  /** Without the steps, which change nothing about what is needed. */
  function asked(): Question {
    if (overview.grid) throw new Error("This analysis needs a mesh of elements. This run has a grid.");
    return { ...own.question(), steps: null, given: answers.given() };
  }

  function steps(): number[] | null {
    if (own.hasOwnSteps?.()) return null;
    const all = overview.steps.map(({ step }) => step);
    const isOne = own.isOneStep?.() ?? false;
    if (!isOne && which.control.value === "all") return null;
    if (isOne || which.control.value === "shown") {
      const shown = options.shown();
      if (!shown) throw new Error("There is no step on the screen.");
      return [shown.wanted.step];
    }
    const typed = ({ control, name }: typeof from, other: number): number => {
      if (control.value.trim() === "") return other;
      const number = Number(control.value);
      if (!Number.isInteger(number) || number < 0) throw new Error(`"${name.textContent}" needs a whole number.`);
      return number;
    };
    const [low, high, each] = [typed(from, -Infinity), typed(to, Infinity), typed(every, 1)];
    if (each < 1) throw new Error(`"${every.name.textContent}" needs a whole number from 1 on.`);
    const some = all.filter((step) => step >= low && step <= high).filter((_, n) => n % each === 0);
    if (some.length === 0) throw new Error("The run has no saved step from there to there.");
    return some;
  }

  function refresh(): void {
    own.paint();
    if (offered && offered !== nowReady()) {
      offered = "";
      news.textContent = "";
    }
    paint();
    void look();
  }

  /** Ask what the run allows, unless that is known. */
  async function look(isAgain = false): Promise<void> {
    let question: Question;
    try {
      question = asked();
    } catch {
      return;
    }
    const key = JSON.stringify(question);
    if (key === factsFor && !(isAgain && problem)) return;
    factsFor = key;
    problem = "";
    const token = ++asking;
    isLooking = true;
    paint();
    try {
      const next = await shell.facts(runId, version, question);
      if (isClosed || token !== asking) return;
      facts = next;
    } catch (error) {
      if (isClosed || token !== asking) return;
      // The questions stay, because one of the answers can be the reason.
      problem = messageOf(error);
    }
    isLooking = false;
    paint();
  }

  /** The question, when nothing keeps it from being asked. */
  function ready(): Question {
    const question = asked();
    if (JSON.stringify(question) !== factsFor || isLooking) throw new Error("Looking at what the run says…");
    if (problem) throw new Error(problem);
    if (facts!.analyses.every((one) => one.missing.length > 0)) throw new Error("This run does not allow it yet:");
    return { ...question, steps: steps() };
  }

  /** The same as a text, empty while something is missing. */
  function nowReady(): string {
    try {
      return JSON.stringify(ready());
    } catch {
      return "";
    }
  }

  function paint(): void {
    const isOne = (own.isOneStep?.() || own.hasOwnSteps?.()) ?? false;
    const isSome = !isOne && which.control.value === "some";
    which.label.hidden = isOne;
    for (const { label } of [from, to, every]) label.hidden = !isSome;
    let isAsked = true;
    try {
      asked();
    } catch {
      isAsked = false;
    }
    let reason = "";
    try {
      ready();
    } catch (error) {
      reason = messageOf(error);
    }
    // The same text again would be read out again.
    if (about.textContent !== reason) about.textContent = reason;
    about.hidden = reason === "";
    start.disabled = isWorking || reason !== "";
    start.textContent = offered ? "Read it" : "Compute";
    stop.hidden = !isWorking;
    again.hidden = !isAsked || !problem;
    // The inputs stay while the answer to the last one is looked up.
    // A correction counts in all sections, so it is seen in all of them.
    isDoubted ||= facts?.corrections.some(({ what }) => answers.has(what)) ?? false;
    form.paint(isAsked && facts ? [...facts.asks, ...(isDoubted ? facts.corrections : [])] : []);
    const lines = isAsked && facts && !problem ? facts.found : [];
    found.hidden = lines.length === 0;
    found.textContent = lines.join(" ");
    const lacking = isAsked && facts && !problem ? facts.analyses.filter((one) => one.missing.length > 0) : [];
    missing.hidden = lacking.length === 0;
    missing.replaceChildren(
      ...lacking.map(({ name, missing: reasons }) => {
        const item = document.createElement("li");
        item.textContent = `No ${name}: ${reasons.join(" ")}`;
        return item;
      })
    );
  }

  async function compute(): Promise<void> {
    if (isWorking) return;
    offered = "";
    try {
      const question = ready();
      isWorking = true;
      isStopped = false;
      paint();
      news.textContent = "Reading…";
      const size = await shell.questionSize(runId, version, question);
      if (isClosed) return;
      if (isStopped) {
        news.textContent = "Stopped.";
        return;
      }
      const key = JSON.stringify(question);
      const count = question.steps?.length ?? overview.steps.length;
      const much = muchToRead(size, count);
      if (much && agreed !== key) {
        // Another question may have been chosen while the size was looked up.
        const isStill = nowReady() === key;
        if (isStill) agreed = offered = key;
        news.textContent = isStill ? much : "";
        return;
      }
      let all = 0;
      let done = 0;
      const series = await shell.question(runId, version, question, (progress) => {
        if (isClosed) return;
        if (progress.stage === "start") all = progress.steps;
        else news.textContent = `Step ${++done} of ${all}…`;
      }).catch((error: unknown) => {
        isDoubted ||= !isStopped;
        throw error;
      });
      if (isClosed) return;
      isDoubted ||= series.status === "not_balanced";
      const { title, left } = curves.show(series);
      const end = !own.hasOwnSteps?.() && series.rows.length < count ? "Stopped, with the steps so far" : "Done";
      news.textContent = `${end}, status: ${STATUS[series.status]}. The numbers are in "Curves over time": ${title}.${left}`;
    } catch (error) {
      say(error);
    } finally {
      const hadFocus = document.activeElement === stop;
      isWorking = false;
      if (!isClosed) {
        paint();
        if (hadFocus) start.focus();
      }
    }
  }

  return {
    root,
    refresh,
    close(): void {
      isClosed = true;
      if (isWorking) void shell.stop().catch((error: unknown) => console.warn("[analysis] the work was not stopped:", error));
    },
  };
}

export function rowOf(parts: HTMLElement[]): HTMLElement {
  const row = document.createElement("div");
  row.className = "nw-results__row";
  row.append(...parts);
  return row;
}
