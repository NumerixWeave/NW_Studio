/** The section "Selection": rules that choose nodes or elements, one after the other. */

import { messageOf } from "../platform/results_folder.ts";
import { readSelected, type Change, type Kind, type Rule, type Selection } from "../platform/run_analysis.ts";
import { NO_REGION, wordsOfRegion } from "../platform/run_results.ts";
import { createButton, labelledInput, labelledSelect, type Labelled } from "../ui/components.ts";
import type { AnalysisOptions, Click, Section } from "./analysis_panel.ts";

type Way = "face" | "surface" | "place" | "end" | "plane" | "box" | "sphere" | "region" | "set" | "element_set" | "face_set" | "value";
const AXES = ["x", "y", "z"];
/** In degrees. The meshed side of a hole bends more than a flat face, and less than most parts at their edges. */
const ANGLES = { face: 5, surface: 20 };

function takesClicks(way: Way): boolean {
  return way === "face" || way === "surface" || way === "place";
}

export interface SelectionSection extends Section {
  /** Null when there is none. */
  now(): Selection | null;
  /** The picture has lost the colour of the selection, so the next refresh asks for it again. */
  forgetMarks(): void;
  picked(click: Click): void;
}

export function selectionSection(options: AnalysisOptions, onChange: () => void): SelectionSection {
  const { shell, runId, overview } = options;
  const { grid } = overview;
  /** Without eroded elements all steps have the same picture. */
  const canErode = Object.values(overview.fields).some(({ quantity }) => quantity === "eroded");
  let changes: Change[] = [];
  /** The last changes that the shell could make. */
  let accepted: Change[] = [];
  let lastFace: { element: number; nodes: number[] } | null = null;
  /** The picture and the selection that the marks belong to. */
  let markedFor = "";
  let asking = 0;

  const kind = labelledSelect("Select", "select-kind", grid ? [["elements", "cells"]] : [["nodes", "nodes"], ["elements", "elements"]]);
  const ways: [Way, string][] = grid
    ? [["place", "clicked or typed cells"], ["box", "in a box"], ["sphere", "in a sphere"], ["value", "by the value on the screen"]]
    : [
        ["face", "a flat face"],
        ["surface", "a surface up to its edges"],
        ["place", "clicked or typed numbers"],
        ["end", "at an end of the part"],
        ["plane", "on a plane"],
        ["box", "in a box"],
        ["sphere", "in a sphere"],
        ...(overview.node_sets.length > 0 ? ([["set", "a node set"]] as [Way, string][]) : []),
        ...(overview.element_sets.length > 0 ? ([["element_set", "an element set"]] as [Way, string][]) : []),
        ...(overview.face_sets.length > 0 ? ([["face_set", "a face set"]] as [Way, string][]) : []),
        ...(overview.has_regions ? ([["region", "a region"]] as [Way, string][]) : []),
        ["value", "by the value on the screen"],
      ];
  const way = labelledSelect("Which", "select-way", ways);
  const numbers = labelledInput(grid ? "Cells (x y z, …)" : "Numbers", "select-numbers", "text");
  const angle = labelledInput("Bends up to an angle of (degrees)", "select-angle", "number", String(ANGLES.face));
  const axis = labelledSelect("Across", "select-axis", AXES.map((name, n) => [String(n), name]));
  const end = labelledSelect("End", "select-end", [["high", "highest"], ["low", "lowest"]]);
  const at = labelledInput(`At${unitText()}`, "select-at", "number", "0");
  const low = labelledInput(`From (x y z)${unitText()}`, "select-low", "text", "0 0 0");
  const high = labelledInput(`To (x y z)${unitText()}`, "select-high", "text", "1 1 1");
  const middle = labelledInput(`Middle (x y z)${unitText()}`, "select-middle", "text", "0 0 0");
  const radius = labelledInput(`Radius${unitText()}`, "select-radius", "number", "1");
  const set = labelledSelect("Node set", "select-set", overview.node_sets.map((name) => [name, name]));
  const elementSet = labelledSelect("Element set", "select-element-set", overview.element_sets.map((name) => [name, name]));
  const faceSet = labelledSelect("Face set", "select-face-set", overview.face_sets.map((name) => [name, name]));
  const region: Labelled<HTMLInputElement | HTMLSelectElement> =
    overview.regions.length > 0
      ? labelledSelect("Region", "select-region", [...overview.regions, [NO_REGION, wordsOfRegion(overview, NO_REGION)] as const].map(([number, words]) => [String(number), words]))
      : labelledInput("Region", "select-region", "number", "1");
  const side = labelledSelect("Value", "select-side", [["above", "above"], ["below", "below"]]);
  const limit = labelledInput("Limit", "select-limit", "number", "0");
  const inputs: Record<Way, { label: HTMLElement }[]> = {
    face: [angle],
    surface: [angle],
    place: [numbers],
    end: [axis, end],
    plane: [axis, at],
    box: [low, high],
    sphere: [middle, radius],
    set: [set],
    element_set: [elementSet],
    face_set: [faceSet],
    region: [region],
    value: [side, limit],
  };

  const atOnce = document.createElement("input");
  atOnce.type = "checkbox";
  atOnce.checked = true;
  atOnce.setAttribute("data-result-control", "select-at-once");
  const atOnceLabel = document.createElement("label");
  atOnceLabel.className = "nw-results__check";
  atOnceLabel.append(atOnce, "Add with each click in the picture");

  const button = (text: string, id: string, onClick: () => void): HTMLButtonElement => {
    const made = createButton(text, { size: "small", onClick });
    made.setAttribute("data-select", id);
    return made;
  };
  const add = button("Add", "add", () => change((rule) => ({ add: rule })));
  const remove = button("Remove", "remove", () => change((rule) => ({ remove: rule })));
  const invert = button("Invert", "invert", () => set_([...changes, "invert"]));
  const undo = button("Undo", "undo", () => set_(changes.slice(0, -1)));
  const clear = button("Clear", "clear", () => set_([]));
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-select-news", "");
  const list = document.createElement("ol");
  list.className = "nw-analysis__changes";

  const rows = [[kind.label, way.label, ...new Set(Object.values(inputs).flat().map(({ label }) => label)), atOnceLabel], [add, remove, invert, undo, clear]].map((parts) => {
    const row = document.createElement("div");
    row.className = "nw-results__row";
    row.append(...parts);
    return row;
  });
  kind.label.hidden = grid !== null;
  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", "Selection");
  const title = document.createElement("h4");
  title.textContent = "Selection";
  root.append(title, ...rows, list, news);

  way.control.addEventListener("change", () => {
    const chosen = way.control.value;
    if (chosen === "face" || chosen === "surface") angle.control.value = String(ANGLES[chosen]);
    paint();
  });
  kind.control.addEventListener("change", () => set_(changes));
  paint();

  function unitText(): string {
    return overview.length_unit ? ` (${overview.length_unit})` : "";
  }

  function paint(): void {
    const chosen = way.control.value as Way;
    for (const { label } of Object.values(inputs).flat()) label.hidden = !inputs[chosen].some((one) => one.label === label);
    atOnceLabel.hidden = !takesClicks(chosen);
    undo.disabled = clear.disabled = changes.length === 0;
    list.hidden = changes.length === 0;
    list.replaceChildren(
      ...changes.map((one) => {
        const item = document.createElement("li");
        item.textContent = textOf(one);
        return item;
      })
    );
  }

  /** The rule that the inputs name. */
  function rule(): Rule {
    const across = Number(axis.control.value);
    switch (way.control.value as Way) {
      case "face":
      case "surface":
        if (!lastFace) throw new Error("Click a face in the picture first.");
        return { face: { ...lastFace, angle: numberIn(angle), is_flat: way.control.value === "face" } };
      case "place": {
        const typed = wholeNumbers(numbers.control.value);
        if (!grid) return kind.control.value === "nodes" ? { nodes: typed } : { elements: typed };
        if (typed.length % 3 !== 0) throw new Error("A cell has three numbers, such as 3 5 7.");
        return { elements: typed.flatMap((x, n) => (n % 3 === 0 ? [cellNumber([x, typed[n + 1]!, typed[n + 2]!])] : [])) };
      }
      case "end":
        return { end: { axis: across, is_high: end.control.value === "high" } };
      case "plane":
        return { plane: { axis: across, at: numberIn(at) } };
      case "box":
        return { box: { low: pointIn(low), high: pointIn(high) } };
      case "sphere":
        return { sphere: { middle: pointIn(middle), radius: numberIn(radius) } };
      case "set":
        return { node_set: set.control.value };
      case "element_set":
        return { element_set: elementSet.control.value };
      case "face_set":
        return { face_set: faceSet.control.value };
      case "region":
        return { region: numberIn(region) };
      case "value": {
        const shown = options.shown();
        if (!shown) throw new Error("There is no field on the screen.");
        const { step, field, reduce, over, without_eroded } = shown.wanted;
        return { value: { step, field, reduce, over, is_above: side.control.value === "above", limit: numberIn(limit), without_eroded } };
      }
    }
  }

  function cellNumber([x, y, z]: [number, number, number]): number {
    const [nx, ny, nz] = grid!.shape;
    if (x >= nx || y >= ny || z >= nz) throw new Error(`There is no cell ${x} ${y} ${z} in this grid.`);
    return (x * ny + y) * nz + z;
  }

  function change(make: (rule: Rule) => Change): void {
    try {
      set_([...changes, make(rule())]);
    } catch (error) {
      news.textContent = messageOf(error);
    }
  }

  /** A change that cannot be made is taken back. */
  function set_(next: Change[]): void {
    changes = next;
    markedFor = "";
    paint();
    void ask();
    onChange();
  }

  function now(): Selection | null {
    return changes.length > 0 ? { of: kind.control.value as Kind, changes } : null;
  }

  /** `problem` is the reason why the last change was taken back. */
  async function ask(problem = ""): Promise<void> {
    const say = (text: string): void => void (news.textContent = `${problem} ${text}`.trim());
    const selection = now();
    const shown = options.shown();
    if (!shown) return;
    const { step, cut, without_eroded, layer } = shown.wanted;
    const key = JSON.stringify([selection, cut, without_eroded, layer, canErode ? step : null]);
    if (key === markedFor) return;
    markedFor = key;
    const token = ++asking;
    const asked = changes;
    if (!selection) {
      accepted = asked;
      options.highlight("elements", null);
      say("Nothing is selected.");
      return;
    }
    say("Looking for it…");
    try {
      const found = readSelected(await shell.select(runId, overview.version, selection, { step, cut, without_eroded, layer }));
      if (token !== asking) return;
      const { count } = found;
      accepted = asked;
      const isSeen = options.highlight(selection.of, found.marks);
      const parts = [`${nounOf(selection.of, count)} selected.`];
      if (found.eroded > 0) parts.push(`${found.eroded} of them ${found.eroded === 1 ? "is" : "are"} eroded by step ${step}.`);
      if (count > 0 && !found.marks.includes(1)) parts.push("None of them is on the drawn faces.");
      if (shown.wanted.recovered && asked.some((one) => one !== "invert" && "value" in ("add" in one ? one.add : one.remove))) {
        parts.push("A limit is compared with the raw values, not with the recovered ones on the screen.");
      }
      if (!isSeen) parts.push("They are too many to be marked in the picture.");
      say(parts.join(" "));
      onChange();
    } catch (error) {
      if (token !== asking) return;
      if (asked === accepted) {
        say(messageOf(error));
        return;
      }
      changes = accepted;
      markedFor = "";
      paint();
      await ask(messageOf(error));
      onChange();
    }
  }

  function nounOf(of: Kind, many: number): string {
    const one = grid ? "cell" : of === "nodes" ? "node" : "element";
    return `${many} ${many === 1 ? `${one} is` : `${one}s are`}`;
  }

  function textOf(one: Change): string {
    if (one === "invert") return "Invert";
    return "add" in one ? `Add ${ruleText(one.add)}` : `Remove ${ruleText(one.remove)}`;
  }

  function ruleText(one: Rule): string {
    if ("nodes" in one) return some("node", one.nodes);
    if ("elements" in one) return some(grid ? "cell" : "element", one.elements);
    if ("node_set" in one) return `the node set "${one.node_set}"`;
    if ("element_set" in one) return `the element set "${one.element_set}"`;
    if ("face_set" in one) return `the face set "${one.face_set}"`;
    if ("region" in one) return wordsOfRegion(overview, one.region);
    if ("box" in one) return `the box from ${one.box.low.join(" ")} to ${one.box.high.join(" ")}`;
    if ("sphere" in one) return `the sphere around ${one.sphere.middle.join(" ")} with radius ${one.sphere.radius}`;
    if ("plane" in one) return `the plane ${AXES[one.plane.axis]} = ${one.plane.at}`;
    if ("end" in one) return `the ${one.end.is_high ? "highest" : "lowest"} end along ${AXES[one.end.axis]}`;
    if ("face" in one) return `the ${one.face.is_flat ? "flat face" : "surface"} at element ${one.face.element}, over bends up to ${one.face.angle}°`;
    const { step, field, reduce, over, is_above, limit: number } = one.value;
    const { choices, can_recover } = overview.fields[field]!;
    const choice = choices.find((each) => JSON.stringify(each.reduce) === JSON.stringify(reduce))!;
    const what = [field, choice.name, over === "mean" ? (can_recover ? "raw" : "") : `${over} at a point`].filter(Boolean).join(", ");
    return `where ${what} is ${is_above ? "above" : "below"} ${number}${choice.unit ? ` ${choice.unit}` : ""} in step ${step}`;
  }

  return {
    root,
    now,
    forgetMarks: () => void (markedFor = ""),
    refresh(): void {
      const shown = options.shown();
      limit.name.textContent = `Limit${shown?.wanted.recovered ? " for the raw value" : ""}${shown?.choice.unit ? ` (${shown.choice.unit})` : ""}`;
      void ask();
    },
    picked(click): void {
      const chosen = way.control.value as Way;
      if ("cell" in click) numbers.control.value = click.cell.join(" ");
      else {
        lastFace = { element: click.element, nodes: click.nodes };
        numbers.control.value = String(kind.control.value === "nodes" ? click.node : click.element);
      }
      if (atOnce.checked && takesClicks(chosen)) change((one) => ({ add: one }));
    },
  };
}

function some(noun: string, numbers: readonly number[]): string {
  const more = numbers.length > 8 ? ` and ${numbers.length - 8} more` : "";
  return `${noun}${numbers.length === 1 ? "" : "s"} ${numbers.slice(0, 8).join(", ")}${more}`;
}

function wholeNumbers(text: string): number[] {
  const parts = text.trim().split(/[\s,;]+/);
  if (!parts.every((part) => /^\d{1,9}$/.test(part))) throw new Error("Type whole numbers, such as 3 17 20.");
  return parts.map(Number);
}

export function numberIn({ control, name }: Labelled<HTMLInputElement | HTMLSelectElement>): number {
  const typed = Number(control.value);
  if (control.value.trim() === "" || !Number.isFinite(typed)) throw new Error(`"${name.textContent}" needs a number.`);
  return typed;
}

export function pointIn({ control, name }: Labelled<HTMLInputElement>): [number, number, number] {
  const typed = control.value.trim().split(/[\s,;]+/).map(Number);
  if (typed.length !== 3 || !typed.every(Number.isFinite)) throw new Error(`"${name.textContent}" needs three numbers.`);
  return typed as [number, number, number];
}
