/** What the run does not say about itself, asked from the user: units, constants, what a field is. */

import type { Ask, Given } from "../platform/run_analysis.ts";
import { createButton, labelledInput, labelledSelect } from "../ui/components.ts";

export interface Answer {
  what: Ask["what"];
  /** As typed; empty while there is no answer. */
  value: string;
  unit: string;
  /** A number that has a unit counts only with it. */
  needsUnit: boolean;
  isNumber: boolean;
}

/** The answers about each run, by the run and its version. They stay while the window is open. */
export type Answered = Map<string, Map<string, Answer>>;

/** The answers for one run. All analyses share them, so nothing is asked twice. */
export interface Answers {
  /** Only what the user has answered in full. */
  given(): Given;
  /** Whether the user has answered it in full. */
  has(what: Ask["what"]): boolean;
  /** Inputs for some questions. They keep their elements, so that the focus stays. */
  form(title?: string): { root: HTMLElement; paint(asks: readonly Ask[]): void };
}

/** Two forms can have the same question, and each input names its own hint. */
let hints = 0;

export function answersOf(answered: Answered, runId: string, version: string, onChange: () => void): Answers {
  const run = JSON.stringify([runId, version]);
  const answers = answered.get(run) ?? new Map<string, Answer>();
  answered.set(run, answers);
  const isFull = ({ value, unit, needsUnit, isNumber }: Answer): boolean => value.trim() !== "" && (!isNumber || Number.isFinite(Number(value))) && (!needsUnit || unit !== "");

  function given(): Given {
    const all: Given = {};
    const fields: NonNullable<Given["fields"]> = {};
    const full = [...answers.values()].filter(isFull);
    for (const { what, value } of full) if (what.kind === "field") fields[what.quantity] = { name: value };
    for (const { what, value } of full) {
      if (what.kind !== "unit" && what.kind !== "measure") continue;
      const quantity = what.kind === "unit" ? what.quantity : "stress";
      const field = (fields[quantity] ??= { name: what.name });
      // It was said about another field, which the user has left again.
      if (field.name === what.name) field[what.kind] = value;
    }
    if (Object.keys(fields).length > 0) all.fields = fields;
    const materials = new Map<number | null, NonNullable<Given["materials"]>[number]>();
    for (const { what, value, unit, isNumber } of full) {
      if (what.kind === "units" || what.kind === "analysis" || what.kind === "length_unit" || what.kind === "point_order" || what.kind === "corrected_order") all[what.kind] = value;
      if (what.kind !== "material") continue;
      const material = materials.get(what.region) ?? { region: what.region };
      material[what.key] = isNumber ? Number(value) : what.key.startsWith("has_") ? value === "true" : value;
      if (unit) material[what.key === "density" ? "density_unit" : "modulus_unit"] = unit;
      materials.set(what.region, material);
    }
    if (materials.size > 0) all.materials = [...materials.values()];
    return all;
  }

  function form(title = "About the run"): ReturnType<Answers["form"]> {
    const root = document.createElement("fieldset");
    root.className = "nw-analysis__asks";
    root.hidden = true;
    const legend = document.createElement("legend");
    legend.textContent = title;
    const place = document.createElement("div");
    place.className = "nw-results__row";
    root.append(legend, place);
    /** By the question. */
    const known = new Map<string, { root: HTMLElement; paint(ask: Ask): void }>();
    let shown = "";

    function paint(asks: readonly Ask[]): void {
      const keys = asks.map(({ what }) => JSON.stringify(what));
      asks.forEach((ask, n) => {
        const one = known.get(keys[n]!) ?? inputFor(ask, keys[n]!);
        known.set(keys[n]!, one);
        one.paint(ask);
      });
      root.hidden = asks.length === 0;
      if (shown === keys.join()) return;
      shown = keys.join();
      const wanted = keys.map((key) => known.get(key)!.root);
      for (const old of [...place.children]) if (!wanted.includes(old as HTMLElement)) old.remove();
      // An input that is taken out and put back loses the focus, and what is typed in it may never count.
      wanted.forEach((one, n) => {
        if (place.children[n] !== one) place.insertBefore(one, place.children[n] ?? null);
      });
    }

    function inputFor(ask: Ask, key: string): { root: HTMLElement; paint(ask: Ask): void } {
      const isNumber = ask.choices.length === 0;
      const answer: Answer = answers.get(key) ?? { what: ask.what, value: "", unit: "", needsUnit: ask.units.length > 0, isNumber };
      answers.set(key, answer);
      const id = `given-${Object.values(ask.what).join("-")}`;
      const value = isNumber ? labelledInput(ask.label, id, "number") : labelledSelect(ask.label, id, [["", "not said"], ...ask.choices]);
      const unit = isNumber && ask.units.length > 0 ? labelledSelect("Unit", `${id}-unit`, [["", "not said"], ...ask.units.map((name) => [name, name] as const)]) : null;
      const hint = document.createElement("small");
      hint.className = "nw-field__hint";
      hint.id = `given-hint-${++hints}`;
      for (const control of [value.control, ...(unit ? [unit.control] : [])]) control.setAttribute("aria-describedby", hint.id);
      const one = document.createElement("div");
      one.className = "nw-analysis__ask";
      one.setAttribute("data-ask", id);
      // Only one field can be it. That is a suggestion, and counts only after a click.
      // The same for a number of the run, which only lacks its unit.
      const only = isNumber && ask.said != null ? [String(ask.said), String(ask.said)] as const : ask.what.kind === "field" && ask.choices.length === 1 ? ask.choices[0]! : null;
      const take = only && createButton(`Use "${only[1]}"`, { size: "small", onClick: () => {
        answer.value = only[0];
        onChange();
        value.control.focus();
      } });
      take?.setAttribute("data-ask-take", id);
      one.append(value.label, ...(unit ? [unit.label] : []), ...(take ? [take] : []), hint);
      value.control.addEventListener("change", () => {
        answer.value = value.control.value;
        onChange();
      });
      unit?.control.addEventListener("change", () => {
        answer.unit = unit.control.value;
        onChange();
      });
      return {
        root: one,
        paint({ label, about, is_needed }): void {
          // Another section may have changed it. What is being typed is not an answer yet, and stays.
          const isTyping = document.activeElement === value.control;
          if (!isTyping && value.control.value !== answer.value) value.control.value = answer.value;
          if (unit && unit.control.value !== answer.unit) unit.control.value = answer.unit;
          unit?.control.setAttribute("aria-label", `${label}, unit`);
          if (take) take.hidden = answer.value !== "";
          value.name.textContent = is_needed ? `${label} (needed)` : label;
          const isHalf = answer.value.trim() !== "" && !isFull(answer);
          hint.textContent = isHalf ? "It counts only with its unit." : about;
          hint.hidden = hint.textContent === "";
        },
      };
    }

    return { root, paint };
  }

  const has = (what: Ask["what"]): boolean => {
    const answer = answers.get(JSON.stringify(what));
    return answer !== undefined && isFull(answer);
  };

  return { given, has, form };
}
