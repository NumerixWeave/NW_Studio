/** The section "Toughness JIc": from J and the extension of a crack, or from the record of a test. */

import { messageOf } from "../platform/results_folder.ts";
import type { Series, Taken, ToughnessAsked } from "../platform/run_analysis.ts";
import { createButton, labelledInput, labelledSelect, type Labelled } from "../ui/components.ts";
import { shortNumber } from "../ui/line_chart.ts";
import { STATUS, titleOf, type CurveSection } from "./analysis_curves.ts";
import type { AnalysisOptions, Section } from "./analysis_panel.ts";
import { rowOf } from "./analysis_question.ts";
import { numberIn } from "./analysis_selection.ts";

/** Units that the shell knows. */
const LENGTHS = ["mm", "cm", "m", "um"];
const FORCES = ["N", "kN", "MN"];
const RELEASES = ["kJ/m2", "N/mm", "J/m2", "MPa mm"];
const STRESSES = ["MPa", "GPa", "kPa", "Pa"];
const NOT_SAID = ["", "not said"] as const;

/** A column of the tables that are there, and its unit. */
interface Pick {
  parts: HTMLElement[];
  column: Labelled<HTMLSelectElement>;
  unit: Labelled<HTMLSelectElement>;
}

export function toughnessSection(options: AnalysisOptions, curves: CurveSection): Section & { close(): void } {
  const { shell } = options;
  let isWorking = false;
  let isClosed = false;
  /** The inputs that the line below "Compute" belongs to; empty when it has no answer. */
  let answered = "";

  const pick = (text: string, id: string, units: readonly string[]): Pick => {
    const column = labelledSelect(text, id, [["", "choose a curve"]]);
    const unit = labelledSelect("Unit", `${id}-unit`, [NOT_SAID, ...units.map((name) => [name, name] as const)]);
    unit.control.setAttribute("aria-label", `${text}, unit`);
    return { parts: [column.label, unit.label], column, unit };
  };
  const unitOf = (text: string, id: string, units: readonly string[]) => labelledSelect(text, id, [NOT_SAID, ...units.map((name) => [name, name] as const)]);

  const from = labelledSelect("JIc from", "jic-from", [
    ["", "choose what there is"],
    ["growth", "J and the extension of the crack"],
    ["test", "force and displacement, with the crack of each step"],
  ]);
  const j = pick("J", "jic-j", RELEASES);
  const extension = pick("Extension of the crack", "jic-extension", LENGTHS);
  const force = pick("Force on the specimen", "jic-force", FORCES);
  const displacement = pick("Displacement of the load", "jic-displacement", LENGTHS);
  const crack = pick("Crack", "jic-crack", LENGTHS);
  const crackAs = labelledSelect("This column has", "jic-crack-as", [NOT_SAID, ["size", "the size a of the crack"], ["extension", "what it has grown since a0"]]);
  const forceTimes = labelledInput("Count the force so many times (2 for half the thickness, 2 for half the length of a bend specimen, 4 for both)", "jic-force-times", "number", "1");
  const displacementTimes = labelledInput("Count the displacement so many times (2 for one half of a compact specimen)", "jic-displacement-times", "number", "1");
  const stiffness = labelledSelect("Elastic displacement from", "jic-stiffness", [NOT_SAID, ["young", "E, as the standard has it"], ["plane_strain", "E / (1 - nu²), for a model in plane strain"]]);
  const holds = labelledSelect("The extension holds", "jic-holds", [
    NOT_SAID,
    ["with_blunting", "blunting of the tip and tearing"],
    ["only_tearing", "only tearing, as erased elements or a phase field"],
    ["from_compliance", "sizes from the unloading compliance"],
  ]);
  const before = labelledInput("Points before the maximum force", "jic-before", "number");
  const kind = labelledSelect("Specimen", "jic-kind", [NOT_SAID, ["bend", "SE(B), bend specimen"], ["compact", "C(T), compact specimen"], ["disk", "DC(T), disk-shaped compact specimen"]]);
  const width = labelledInput("Width W", "jic-width", "number");
  const start = labelledInput("Crack at the start a0", "jic-a0", "number");
  const thickness = labelledInput("Thickness B", "jic-thickness", "number");
  const net = labelledInput("Between side grooves BN (B where there are none)", "jic-net", "number");
  const long = unitOf("Unit of these lengths", "jic-length-unit", LENGTHS);
  const yielding = labelledInput("Yield strength", "jic-yield", "number");
  const ultimate = labelledInput("Ultimate strength", "jic-ultimate", "number");
  const strong = unitOf("Unit of the strengths", "jic-strength-unit", STRESSES);
  const young = labelledInput("Young's modulus E", "jic-young", "number");
  const youngUnit = unitOf("Unit of E", "jic-young-unit", STRESSES);
  const poisson = labelledInput("Poisson's ratio", "jic-poisson", "number");
  const fronts = labelledSelect("Crack front", "jic-fronts", [NOT_SAID, ["uniform", "the same over the thickness at all times, as in a plane model"], ["at", "sizes at nine places or more"]]);
  const first = labelledInput("Sizes at the start, from one side to the other", "jic-first", "text");
  const last = labelledInput("Sizes at the end, at the same places", "jic-last", "text");

  const compute = createButton("Compute", { size: "small", onClick: () => void ask() });
  compute.setAttribute("data-jic", "start");
  const about = document.createElement("p");
  about.className = "nw-field__hint";
  about.setAttribute("role", "status");
  about.setAttribute("data-jic-about", "");
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-jic-news", "");
  const ofGrowth = rowOf([...j.parts, ...extension.parts]);
  const ofTest = rowOf([...force.parts, forceTimes.label, ...displacement.parts, displacementTimes.label, ...crack.parts, crackAs.label, stiffness.label]);
  const ofAll = [
    [holds.label, before.label],
    [kind.label, width.label, start.label, thickness.label, net.label, long.label],
    [yielding.label, ultimate.label, strong.label, young.label, youngUnit.label, poisson.label],
    [fronts.label, first.label, last.label],
  ].map(rowOf);
  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", "Toughness JIc");
  const title = document.createElement("h4");
  title.textContent = "Toughness JIc";
  root.append(title, rowOf([from.label]), ofGrowth, ofTest, ...ofAll, about, rowOf([compute]), news);
  root.addEventListener("change", paint);
  root.addEventListener("input", forget);
  curves.listen(paint);
  paint();

  /** The columns that can be chosen now. A choice stays with its column, and goes with it. */
  function fill({ column, unit }: Pick): void {
    const choices = curves.tables().flatMap(({ id, series }) => series.columns.flatMap((one, n) => (one.is_place ? [] : [{ value: `${id} ${n}`, text: `${titleOf(one)}, ${series.title}`, unit: one.unit }])));
    const chosen = column.control.value;
    column.control.replaceChildren(new Option("choose a curve", ""), ...choices.map(({ value, text }) => new Option(text, value)));
    const known = choices.find(({ value }) => value === chosen);
    column.control.value = known ? chosen : "";
    // What was said about another column does not count for this one.
    if (unit.control.dataset["of"] !== column.control.value) unit.control.value = "";
    unit.control.dataset["of"] = column.control.value;
    unit.label.hidden = !known;
    unit.control.options[0]!.textContent = known?.unit ? `as the curve says: ${known.unit}` : "not said";
  }

  /** All that stands in the section. A column of a table that is gone is no longer there. */
  function inputs(): string {
    return JSON.stringify([...root.querySelectorAll<HTMLInputElement | HTMLSelectElement>("input, select")].map(({ value }) => value));
  }

  /** The number beside other inputs would look like their answer. */
  function forget(): void {
    if (answered !== "" && answered !== inputs()) answered = news.textContent = "";
  }

  function paint(): void {
    [j, extension, force, displacement, crack].forEach(fill);
    const way = from.control.value;
    ofGrowth.hidden = way !== "growth";
    ofTest.hidden = way !== "test";
    for (const row of ofAll) row.hidden = way === "";
    before.label.hidden = way !== "growth" || holds.control.value !== "from_compliance";
    first.label.hidden = last.label.hidden = fronts.control.value !== "at";
    forget();
    let reason = "";
    try {
      asked();
    } catch (error) {
      reason = messageOf(error);
    }
    if (about.textContent !== reason) about.textContent = reason;
    about.hidden = reason === "";
    compute.disabled = isWorking || reason !== "";
  }

  /** The question, or an error that names all that is missing. */
  function asked(): ToughnessAsked {
    const missing: string[] = [];
    const tables: Series[] = [];
    const text = ({ control, name }: Labelled<HTMLSelectElement>): string => {
      if (control.value === "") missing.push(name.textContent!);
      return control.value;
    };
    const number = (input: Labelled<HTMLInputElement>): number => {
      try {
        return numberIn(input);
      } catch {
        missing.push(input.name.textContent!);
        return NaN;
      }
    };
    const taken = ({ column, unit }: Pick): Taken => {
      const [id, n] = text(column).split(" ").map(Number);
      const series = curves.tables().find((one) => one.id === id)?.series;
      if (!series) return { table: 0, column: 0, unit: null };
      if (!tables.includes(series)) tables.push(series);
      if (!series.columns[n!]!.unit && unit.control.value === "") missing.push(`unit of "${column.name.textContent}"`);
      return { table: tables.indexOf(series), column: n!, unit: unit.control.value || null };
    };
    const sizes = (input: Labelled<HTMLInputElement>): number[] => {
      const all = input.control.value.trim().split(/[\s,;]+/).map(Number);
      if (all.length < 9 || !all.every(Number.isFinite)) missing.push(`${input.name.textContent} (nine numbers or more)`);
      return all;
    };

    const way = from.control.value;
    if (way === "") {
      throw new Error("Follow a crack for its extension and compute J, or load both from a file. For a crack that grows by eroded elements, take J of a crack without sharp faces, or force and displacement with the crack of each step: J around a sharp front ends where elements in the rings are eroded.");
    }
    const curve: ToughnessAsked["curve"] =
      way === "growth"
        ? { from: "growth", j: taken(j), extension: taken(extension) }
        : {
            from: "test",
            force: taken(force),
            displacement: taken(displacement),
            crack: taken(crack),
            crack_as: text(crackAs) as "size",
            force_times: number(forceTimes),
            displacement_times: number(displacementTimes),
            stiffness: text(stiffness) as "young",
          };
    const question: ToughnessAsked = {
      tables,
      curve,
      extension: text(holds) as "with_blunting",
      before_maximum: before.label.hidden ? null : number(before),
      specimen: { kind: text(kind) as "bend", width: number(width), crack: number(start), thickness: number(thickness), net_thickness: number(net), unit: text(long) },
      metal: { yield_strength: number(yielding), ultimate_strength: number(ultimate), unit: text(strong), young: number(young), young_unit: text(youngUnit), poisson: number(poisson) },
      fronts: text(fronts) === "at" ? { at: { first: sizes(first), last: sizes(last) } } : "uniform",
    };
    if (missing.length > 0) throw new Error(`Still missing: ${missing.join("; ")}.`);
    if (question.before_maximum !== null && (!Number.isInteger(question.before_maximum) || question.before_maximum < 0)) {
      throw new Error(`"${before.name.textContent}" needs a whole number.`);
    }
    return question;
  }

  async function ask(): Promise<void> {
    if (isWorking) return;
    try {
      const question = asked();
      isWorking = true;
      answered = "";
      paint();
      const before = inputs();
      news.textContent = "Computing…";
      const all = await shell.toughness(question);
      if (isClosed) return;
      const { title, left } = all.map((series) => curves.show(series)).pop()!;
      const { singles, status } = all[all.length - 1]!;
      const found = singles.find(({ name }) => name === "JIc");
      const word = `${STATUS[status][0]!.toUpperCase()}${STATUS[status].slice(1)}`;
      const what = found?.value == null ? "There is no JIc" : `${word}: JIc is ${shortNumber(found.value)} ${found.unit}`;
      const isStill = inputs() === before;
      news.textContent = isStill ? `${what}. The checks, the reasons and the curve are in "Curves over time": ${title}.${left}` : `The inputs have changed. The answer to the earlier ones is in "Curves over time": ${title}.`;
      if (isStill) answered = before;
    } catch (error) {
      if (!isClosed) news.textContent = messageOf(error);
    } finally {
      isWorking = false;
      if (!isClosed) paint();
    }
  }

  return {
    root,
    refresh: () => undefined,
    close(): void {
      isClosed = true;
    },
  };
}
