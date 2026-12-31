/** The section "Compare with another run": the difference of the number on the screen, in the picture, in a list and over the steps. */

import { messageOf } from "../platform/results_folder.ts";
import type { CompareAsked, CompareFound, CurveAsked, RunKey, Series } from "../platform/run_analysis.ts";
import { wordsOfRegion, type Overview, type Wanted } from "../platform/run_results.ts";
import { createButton, labelledSelect } from "../ui/components.ts";
import { shortNumber } from "../ui/line_chart.ts";
import { listOf, muchToRead, STATUS, type CurveSection } from "./analysis_curves.ts";
import { answersOf, type Answers } from "./analysis_given.ts";
import type { AnalysisOptions, Instead, OtherRun, Section } from "./analysis_panel.ts";
import { rowOf } from "./analysis_question.ts";
import type { SelectionSection } from "./analysis_selection.ts";

/** The shell ends its question with this when only one run names something. */
const ASKS = "Say that it is the same in both.";

export interface CompareSection extends Section {
  /** Other numbers than these take the place of the field from now on. */
  letGo(numbers: Instead): void;
  close(): void;
}

export function compareSection(options: AnalysisOptions, selection: SelectionSection, curves: CurveSection, answers: Answers): CompareSection {
  const { shell, runId, overview } = options;
  const own: RunKey = { id: runId, version: overview.version };
  /** Null until they were looked up. */
  let runs: OtherRun[] | null = null;
  let isLooking = false;
  let other: { run: OtherRun; overview: Overview; answers: Answers; form: ReturnType<Answers["form"]> } | null = null;
  let opening = 0;
  /** The field for which one of the other run is chosen. */
  let fieldFor = "";
  let found: CompareFound | null = null;
  /** What the picture shows of this section. */
  let source: Instead | null = null;
  /** The answers with which the picture was asked for last. */
  let drawnFor = "";
  /** The question to which the open questions about both runs belong. */
  let asksFor = "";
  let isWorking = false;
  let isStopped = false;
  let isClosed = false;
  /** A question about much data that the next click answers. */
  let agreed = "";

  const which = labelledSelect("Other run", "compare-run", [["", "choose a run"]]);
  const field = labelledSelect("Its field", "compare-field", []);
  const matching = labelledSelect("Steps go together", "compare-steps", []);
  const as = labelledSelect("Shown as", "compare-as", [["difference", "difference: this run less the other"], ["relative", "difference in % of the other run"]]);
  const same = document.createElement("input");
  same.type = "checkbox";
  same.setAttribute("data-result-control", "compare-agreed");
  const sameLabel = document.createElement("label");
  sameLabel.className = "nw-results__check";
  sameLabel.append(same, "What only one of the runs names is the same in both");
  sameLabel.hidden = true;
  const button = (text: string, id: string, onClick: () => void): HTMLButtonElement => {
    const made = createButton(text, { size: "small", onClick });
    made.setAttribute("data-compare", id);
    return made;
  };
  const show = button("Show the difference", "show", () => draw(source === null));
  const all = button("Compute over all steps", "all", () => void compute(false));
  const of = labelledSelect("Curve of the other run", "compare-of", [["whole", "of its whole part"], ["place", "at the marked place"], ["selection", "of the selection"]]);
  const curve = button("Draw the curve", "curve", () => void compute(true));
  const stop = button("Stop", "stop", () => {
    isStopped = true;
    void shell.stop().catch(say);
  });
  const form = answers.form("About this run");
  /** Of the other run, which can change. */
  const otherForm = document.createElement("div");
  const about = document.createElement("p");
  about.className = "nw-field__hint";
  about.setAttribute("data-compare-about", "");
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-compare-news", "");
  const result = document.createElement("div");
  result.className = "nw-results__saving nw-analysis__result";
  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", "Compare with another run");
  const title = document.createElement("h4");
  title.textContent = "Compare with another run";
  root.append(title, rowOf([which.label, field.label, matching.label, as.label, sameLabel]), form.root, otherForm, rowOf([show, all, stop]), rowOf([of.label, curve]), about, news, result);
  which.control.addEventListener("change", () => void choose());
  for (const { control } of [field, matching, as]) control.addEventListener("change", again);
  same.addEventListener("change", again);
  of.control.addEventListener("change", paint);
  paint();

  function say(error: unknown): void {
    if (isClosed) return;
    const text = messageOf(error);
    news.textContent = text;
    if (text.includes(ASKS)) sameLabel.hidden = false;
  }

  /** The list of runs is read when the section is seen for the first time. */
  async function lookUp(): Promise<void> {
    if (runs || isLooking) return;
    isLooking = true;
    try {
      runs = await options.others();
      if (isClosed) return;
      for (const run of runs) which.control.add(new Option(run.name, run.id));
      paint();
    } catch (error) {
      say(error);
    } finally {
      isLooking = false;
    }
  }

  async function choose(): Promise<void> {
    const token = ++opening;
    const run = runs?.find(({ id }) => id === which.control.value) ?? null;
    draw(false);
    other = null;
    asksFor = "";
    form.paint([]);
    otherForm.replaceChildren();
    same.checked = false;
    sameLabel.hidden = true;
    news.textContent = run ? "Reading the other run…" : "";
    paint();
    if (!run) return;
    try {
      const next = await options.open(run.id);
      if (isClosed || token !== opening) return;
      const said = answersOf(options.answered, run.id, next.version, refresh);
      other = { run, overview: next, answers: said, form: said.form("About the other run") };
      otherForm.replaceChildren(other.form.root);
      news.textContent = "";
      const hasTimes = [overview, next].every(({ steps }) => steps.length > 0 && steps.every(({ time }) => time !== null));
      const steps = next.steps.map(({ step, time }): [string, string] => [String(step), `all with its step ${step}${time === null ? "" : `, time ${shortNumber(time)}`}`]);
      const ways: [string, string][] = [...(hasTimes ? [["time", "nearest in time"] as [string, string]] : []), ["number", "with the same number"], ...steps];
      matching.control.replaceChildren(...ways.map(([value, text]) => new Option(text, value)));
      field.control.replaceChildren(...Object.keys(next.fields).map((name) => new Option(name, name)));
      fieldFor = "";
      refresh();
    } catch (error) {
      if (token === opening) say(error);
    }
  }

  function refresh(): void {
    paint();
    void look();
    // Another unit is seen at once.
    if (source && givenNow() !== drawnFor) draw(true);
  }

  const givenNow = (): string => JSON.stringify([answers.given(), other?.answers.given()]);

  /** What the runs do not say, unless that is known. */
  async function look(): Promise<void> {
    const shown = options.shown();
    if (!other || !shown) return;
    let question: CompareAsked;
    try {
      question = asked(shown.wanted);
    } catch {
      form.paint([]);
      other.form.paint([]);
      asksFor = "";
      return;
    }
    const key = JSON.stringify([other.run.id, question]);
    if (key === asksFor) return;
    asksFor = key;
    try {
      const asks = await shell.compareFacts(own, keyOf(), question);
      if (isClosed || key !== asksFor) return;
      form.paint(asks.own);
      other.form.paint(asks.other);
    } catch (error) {
      if (key === asksFor) say(error);
    }
  }

  function asked(wanted: Wanted): CompareAsked {
    if (!other) throw new Error("Choose the other run first.");
    if (field.control.value === "") throw new Error(`The other run has no field "${wanted.field}". Choose the one that is the same.`);
    const way = matching.control.value;
    const { reduce, over, recovered } = wanted;
    return {
      field: wanted.field, reduce, over, recovered,
      other_field: field.control.value,
      matching: way === "time" || way === "number" ? way : { step: Number(way) },
      is_relative: as.control.value === "relative",
      is_agreed: same.checked,
      given: answers.given(),
      other_given: other.answers.given(),
      other_name: other.run.name,
    };
  }

  function keyOf(): RunKey {
    return { id: other!.run.id, version: other!.overview.version };
  }

  /** Another choice is seen at once, when the difference is in the picture. */
  function again(): void {
    news.textContent = "";
    paint();
    void look();
    if (source) draw(true);
  }

  function draw(isWanted: boolean): void {
    if (!isWanted && !source) return;
    source = isWanted ? difference() : null;
    drawnFor = givenNow();
    found = null;
    news.textContent = "";
    paint();
    options.drawInstead(source);
  }

  function difference(): Instead {
    let last: { key: string; found: CompareFound } | null = null;
    const numbers: Instead = {
      async read(wanted) {
        followField(wanted.field);
        try {
          const question = asked(wanted);
          const key = JSON.stringify([question, wanted.step]);
          // A cut or another layer changes only what is drawn.
          const next = last?.key === key ? last.found : await shell.compareStep(own, keyOf(), question, wanted.step);
          last = { key, found: next };
          const bytes = await shell.compareNumbers(own, keyOf(), question, wanted);
          if (!isClosed && source === numbers) {
            found = next;
            news.textContent = "";
            paint();
          }
          const words = {
            title: next.title,
            unit: question.is_relative ? "%" : next.unit,
            isSigned: true,
            notes: [pairOf(next), gapsOf(next), ...next.doubts].filter((text) => text !== ""),
          };
          return { bytes, words };
        } catch (error) {
          if (source === numbers) {
            found = null;
            paint();
            say(error);
          }
          throw error;
        }
      },
      async probe(wanted, place) {
        const all = await shell.compareAt(own, keyOf(), asked(wanted), wanted.step, place);
        const number = (value: number | null): string => `${shortNumber(value)}${value !== null && found?.unit ? ` ${found.unit}` : ""}`;
        const texts = all.map(({ region, own: here, other: there, gap }) => {
          const of = region === null ? "" : `in ${wordsOfRegion(overview, region)} `;
          const both = `this run ${number(here)}, the other ${number(there)}`;
          return gap ? `${of}no difference, because ${gap}; ${both}` : `${of}difference ${number(here! - there!)}; ${both}`;
        });
        return `${texts.join("; ")}.`;
      },
      has: (step) => found?.steps.includes(step) ?? false,
    };
    return numbers;
  }

  /** The field of the same name, until the user chooses another one for this field. */
  function followField(name: string): void {
    if (!other || fieldFor === name) return;
    fieldFor = name;
    field.control.value = name in other.overview.fields ? name : "";
  }

  function pairOf({ step, time, other_step, other_time, is_same_mesh }: CompareFound): string {
    const at = (value: number | null): string => (value === null ? "" : ` (time ${shortNumber(value)})`);
    return `Step ${step}${at(time)} less step ${other_step}${at(other_time)} of "${other!.run.name}". ${is_same_mesh ? "Both have the same mesh." : "The meshes differ."}`;
  }

  function gapsOf({ summary: { outside, eroded, crack, empty, small } }: CompareFound): string {
    const gaps = [[outside, "outside of the other body"], [eroded, "eroded in one of the runs"], [crack, "on a crack of the other run, whose two sides have different values"], [empty, "without a number in one of the runs"], [small, "where the other run is too near to zero for a percentage"]] as const;
    const there = gaps.filter(([count]) => count > 0).map(([count, why]) => `${count} ${why}`);
    return there.length > 0 ? `Places without a difference: ${there.join(", ")}.` : "";
  }

  function paint(): void {
    const shown = options.shown();
    if (shown) followField(shown.wanted.field);
    const isReady = other !== null && !isWorking;
    for (const { label } of [field, matching, as]) label.hidden = other === null;
    show.hidden = all.hidden = curve.hidden = of.label.hidden = other === null;
    show.textContent = source ? "Show the field again" : "Show the difference";
    show.setAttribute("aria-pressed", String(source !== null));
    all.disabled = curve.disabled = !isReady;
    all.textContent = agreed === "" ? "Compute over all steps" : "Read it";
    stop.hidden = !isWorking;
    if (runs?.length === 0) about.textContent = "There is no other run in the list.";
    else if (!other) about.textContent = "Takes the number on the screen of both runs. Different meshes can be compared too.";
    else about.textContent = shown ? `Takes the number on the screen: ${[shown.wanted.field, shown.choice.name, shown.wanted.recovered ? "recovered (SPR)" : ""].filter(Boolean).join(", ")}.` : "";
    result.hidden = found === null;
    result.replaceChildren(...(found ? partsOf(found) : []));
  }

  function partsOf(now: CompareFound): HTMLElement[] {
    const { summary, unit, largest } = now;
    const number = (value: number | null): string => `${shortNumber(value)}${value !== null && unit ? ` ${unit}` : ""}`;
    const text = document.createElement("p");
    text.setAttribute("data-compare-summary", "");
    const parts = [pairOf(now), `Mean of the difference ${number(summary.mean)}, root mean square ${number(summary.mean_square)}`];
    parts[1] += summary.relative === null ? "." : `, which is ${shortNumber(summary.relative)} % of the root mean square of the other run.`;
    parts.push(`Means: ${number(summary.own_mean)} here, ${number(summary.other_mean)} in the other run.`, gapsOf(now));
    text.textContent = parts.filter((part) => part !== "").join(" ");
    const doubts = document.createElement("p");
    doubts.className = "nw-analysis__status nw-analysis__status--estimate";
    doubts.setAttribute("data-compare-doubts", "");
    doubts.textContent = now.doubts.join(" ");
    doubts.hidden = now.doubts.length === 0;
    const notes = document.createElement("p");
    notes.className = "nw-field__hint";
    notes.textContent = [...now.notes, "The places of the list are at least 5 % of the size of the part away from each other."].join(" ");
    return [text, doubts, ...listOf(largest), notes];
  }

  /** What the curve of the other run is of. */
  function partOf(): CurveAsked["of"] {
    const { value } = of.control;
    if (value === "whole") return "whole";
    if (value === "place") {
      const place = options.shown()?.place;
      if (!place) throw new Error("Click a place in the picture, or type its number below it.");
      return { place };
    }
    const now = selection.now();
    if (!now) throw new Error("Select something above.");
    return { selection: now };
  }

  /** Over all steps: the difference, or a curve of the other run. */
  async function compute(isCurve: boolean): Promise<void> {
    if (isWorking) return;
    isWorking = true;
    isStopped = false;
    try {
      const shown = options.shown();
      if (!shown) throw new Error("There is no field on the screen.");
      const { wanted } = shown;
      const part = isCurve ? partOf() : null;
      const isMany = part !== null && !(typeof part === "object" && "place" in part);
      // Recovered values of many places are not there for a curve.
      const question = { ...asked(wanted), ...(isMany ? { recovered: false } : {}) };
      const key = JSON.stringify(question);
      const isAsked = agreed === key;
      agreed = "";
      paint();
      news.textContent = "Reading…";
      const other = keyOf();
      const much = part === null && !isAsked ? muchToRead(await shell.compareSize(own, other, question), overview.steps.length) : null;
      if (isClosed) return;
      if (isStopped) throw new Error("Stopped.");
      if (much) {
        agreed = key;
        news.textContent = much;
        return;
      }
      let steps = 0;
      let done = 0;
      const series: Series = await shell.compareSeries(own, other, question, part, (progress) => {
        if (isClosed) return;
        if (progress.stage === "start") steps = progress.steps;
        else news.textContent = `Step ${++done} of ${steps}…`;
      });
      if (isClosed) return;
      const { title, left } = curves.show(series);
      news.textContent = `${isStopped ? "Stopped, with the steps so far" : "Done"}, status: ${STATUS[series.status]}. The numbers are in "Curves over time": ${title}.${left}`;
    } catch (error) {
      say(error);
    } finally {
      isWorking = false;
      if (!isClosed) paint();
    }
  }

  return {
    root,
    refresh(): void {
      void lookUp();
      refresh();
    },
    letGo(numbers): void {
      if (source === numbers) return;
      source = null;
      found = null;
      paint();
    },
    close(): void {
      isClosed = true;
      if (isWorking) void shell.stop().catch((error: unknown) => console.warn("[analysis] the work was not stopped:", error));
    },
  };
}
