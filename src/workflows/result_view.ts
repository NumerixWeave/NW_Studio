/** Results of a run in the window: one field, one step, its colours, and the value at a place. */

import { messageOf } from "../platform/results_folder.ts";
import {
  cellOfLayer,
  firstField,
  readNumbers,
  readShift,
  readSurface,
  wordsOfRegion,
  type Choice,
  type Cut,
  type FieldInfo,
  type Grid,
  type Numbers,
  type Over,
  type Overview,
  type Range,
  type Recovered,
  type ResultShell,
  type Shift,
  type ShiftOf,
  type Surface,
  type Wanted,
} from "../platform/run_results.ts";
import { createButton, labelledInput, labelledSelect, decorateControl, labelControl } from "../ui/components.ts";
import type { AnalysisShell, Kind } from "../platform/run_analysis.ts";
import type { Answered } from "./analysis_given.ts";
import { analysisPanel, type Inside, type Instead, type InsteadWords, type OtherRun } from "./analysis_panel.ts";
import { blenderControls, titleFrom, type BlenderShell, type Look } from "./result_blender.ts";
import { movedPlaces, onFace, placeOf, shapeControls, type OnFace } from "./result_shape.ts";
import { savingControls, type Frame, type PictureShell, type Texts } from "./result_saving.ts";

/** Colours of a scale, from the lowest number (0) to the highest (1). */
export type Colours = readonly { at: number; rgb: readonly [number, number, number] }[];

export const COLOURS: Colours = [
  { at: 0, rgb: [47, 111, 120] },
  { at: 0.6, rgb: [216, 170, 85] },
  { at: 1, rgb: [224, 138, 74] },
];

/** For numbers with a sign: zero in the middle, and as many colours for minus as for plus. */
export const SIGNED_COLOURS: Colours = [
  { at: 0, rgb: [58, 120, 224] },
  { at: 0.5, rgb: [238, 232, 220] },
  { at: 1, rgb: [214, 74, 52] },
];

/** The texts of other numbers than those of the field, and what a value belongs to. */
type Words = InsteadWords & Pick<Instead, "at">;

/** A place that the user clicked. */
export type Spot = { point: [number, number, number] } & ({ face: number } | { cell: number[] });

export interface Picture {
  /** The scale for the next numbers. It stays until the next call. */
  useColours(colours: Colours): void;
  /** Whether faces have lines along their edges, from the next numbers on. */
  showLines(isShown: boolean): void;
  /** Faces with the same `nodes` as before are the same ones, perhaps at other places. */
  showSurface(surface: Surface, values: Float32Array, low: number, high: number): void;
  showLayer(grid: Grid, axis: number, place: number, values: Float32Array, low: number, high: number): void;
  mark(point: [number, number, number] | null): void;
  /**
   * Lay a colour over some nodes or elements: a mark for each corner of the faces, or for each cell of
   * the layer. Other faces or another layer take it away. False when these are too many to draw.
   */
  highlight(of: Kind, marks: Uint8Array | null): boolean;
  /** Draw lines, each by x, y and z of its two ends. They stay until the next call. */
  outline(places: Float32Array | null): void;
  /** Draw faces inside of the part, which can be looked through meanwhile. They stay until the next call. */
  drawInside(faces: Pick<Inside, "places" | "colours"> | null): void;
  onPick(listener: (spot: Spot) => void): void;
  /** Look at the whole part again. */
  whole(): void;
  /** The drawing as large as now, or so many times larger. */
  frame(times: number): Frame;
  /** A PNG of what is drawn, seen as now. The screen stays as it is. */
  png(frame: Frame, texts: Texts, withMark: boolean): Promise<Uint8Array>;
  /** How the part is seen now. */
  look(): Look;
  destroy(): void;
}

export interface ResultViewOptions {
  shell: ResultShell;
  pictures: PictureShell;
  blender: BlenderShell;
  analysis: AnalysisShell;
  runId: string;
  draw: (host: HTMLElement) => Promise<Picture>;
  /** Other runs, for a comparison. */
  others: () => Promise<OtherRun[]>;
  /** What the user has said about runs in this window. */
  answered?: Answered;
}

const AXES = ["x", "y", "z"];
/** What is said of the numbers of elements that are not those of the means. */
const OVER: Record<Over, string> = { mean: "", largest: "largest at a point", smallest: "smallest at a point" };
/**
 * A few elements at a crack tip have most of a difference or of an error, and would leave the rest of the
 * part in one colour. So the colours end where this part of the drawn values is reached.
 */
const MOST_OF_BODY = 0.98;
/** Of so many values the end is found. */
const LOOKED_AT = 200_000;
/** Places of a cut between the two ends of the part. */
const CUTS = 200;
/** With more faces in the window the lines between them cover the colours. */
const FACES_WITH_LINES = 4_000;
/** Side that is shown first across x, y and z, so that the picture opens with a look at the cut. */
const ABOVE = [false, true, false];
/** The shell closes all runs at once, so nothing opens before the last closing is done. */
let closing: Promise<void> = Promise.resolve();

/** Show the results in `host`; gives back what closes them. */
export function mountResultView(host: HTMLElement, options: ResultViewOptions): () => void {
  const { shell, runId } = options;
  const root = document.createElement("section");
  root.className = "nw-results";
  root.setAttribute("aria-label", "Results");
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  status.className = "nw-results__status";
  status.textContent = "Reading the results…";
  root.appendChild(status);
  host.replaceChildren(root);

  let isClosed = false;
  let picture: Picture | null = null;
  let stopWork = (): void => {};
  void start().catch((error: unknown) => {
    if (!isClosed) status.textContent = messageOf(error);
  });

  async function start(): Promise<void> {
    await closing;
    if (isClosed) return;
    const overview = await shell.open(runId);
    if (isClosed) return;
    if (Object.keys(overview.fields).length === 0) {
      status.textContent = "This run wrote no fields.";
      return;
    }
    const canvas = document.createElement("div");
    const panel = panelOf(overview, canvas);
    root.append(...panel.parts);
    stopWork = panel.stopWork;
    try {
      const drawn = await options.draw(canvas);
      if (isClosed) {
        drawn.destroy();
        return;
      }
      picture = drawn;
    } catch (error) {
      if (isClosed) return;
      canvas.remove();
      panel.useWithoutPicture(messageOf(error));
    }
    await panel.show();
  }

  function panelOf(overview: Overview, canvas: HTMLElement) {
    const { grid, steps, version } = overview;
    const names = Object.keys(overview.fields);
    let field = firstField(overview.fields);
    let choice = overview.fields[field]!.choices[0]!;
    let over: Over = "mean";
    let at = lastStepWith(field);
    let axis = 2;
    let layer = grid ? Math.floor(grid.shape[axis]! / 2) : 0;
    /** Set by the user; else each picture has a range of its own. */
    let fixed: { low: number; high: number } | null = null;
    /** Wished for, for the numbers of an analysis. Without it their colours end where most of the part does. */
    let isFull = false;
    /** What the colours leave out, as a sentence. */
    let beyond = "";
    let surface: Surface | null = null;
    /** The cut and the eroded elements that `surface` belongs to. */
    let surfaceOf = "";
    const erosion = names.find((name) => overview.fields[name]!.quantity === "eroded");
    let showsEroded = false;
    /** Set by the user; else it depends on the number of faces. */
    let hasLines: boolean | null = null;
    /** Wished for. Fields without recovered values are shown raw all the same. */
    let wantsRecovered = false;
    /** Lowest and highest x, y and z of the whole part. */
    let ends: [number, number][] = [];
    let cut: Cut | null = null;
    /** `movedBy` is the field that was read for the shape, null for none. `problem` says why it could not be read. */
    let shown: { numbers: Numbers; wanted: Wanted; eroded: number; movedBy: string | null; shift: Shift | null; problem: string; words: Words | null } | null = null;
    /** What is drawn in place of the field. `words` in `shown` are its texts. */
    let instead: Instead | null = null;
    /** The faces as they were drawn last, and what their places were made of. */
    let drawnFaces: { faces: Surface; of: Surface; shift: Shift | null; factor: number } | null = null;
    /** Sharp edges before the displacement, for the cut and the eroded elements that `of` names. */
    let edges: { of: string; places: Float32Array } | null = null;
    let drawnEdges: Float32Array | null = null;
    /** What an analysis draws inside of the part, and how its corners move. */
    let inside: Inside | null = null;
    let insideShift: { of: string; shift: Shift | null; problem: string } | null = null;
    let place: number[] | null = null;
    /** The mark in a mesh, which stays on its face when that moves. */
    let marked: OnFace | null = null;
    let withoutPicture = "";
    let isReading = false;
    let isStale = false;
    let probing = 0;
    /** All steps are being saved. The marked place and its value wait for the end. */
    let isSeries = false;

    function lastStepWith(name: string): number {
      for (let n = steps.length - 1; n >= 0; n--) if (steps[n]!.fields.includes(name)) return n;
      return 0;
    }
    const info = (): FieldInfo => overview.fields[field]!;
    const wanted = (): Wanted => ({ step: steps[at]!.step, field, reduce: choice.reduce, layer: grid ? [axis, layer] : null, cut, without_eroded: false, recovered: recovers(), over: recovers() || info().points < 2 ? "mean" : over });
    const recovers = (): boolean => wantsRecovered && info().can_recover && choice.can_recover;
    /** What a value belongs to. */
    const fieldKind = (): FieldInfo["at"] => (recovers() ? "node" : info().at);
    const placeKind = (): FieldInfo["at"] => instead?.at ?? fieldKind();

    // Field and component
    const fieldGroup = document.createElement("div");
    fieldGroup.className = "nw-results__fields";
    fieldGroup.setAttribute("role", "group");
    fieldGroup.setAttribute("aria-label", "Field");
    for (const name of names) {
      const button = createButton(titleOf(name), {
        size: "small",
        variant: "quiet",
        onClick: () => {
          const before = placeKind();
          field = name;
          choice = info().choices[0]!;
          fixed = null;
          if (!steps[at]!.fields.includes(name)) at = lastStepWith(name);
          if (placeKind() !== before) forgetPlace();
          paintControls();
          void show();
        },
      });
      button.setAttribute("data-result-field", name);
      fieldGroup.appendChild(button);
    }
    const part = labelledSelect("Value", "part");
    part.control.addEventListener("change", () => {
      const before = placeKind();
      choice = info().choices[Number(part.control.value)]!;
      fixed = null;
      if (placeKind() !== before) forgetPlace();
      paintControls();
      void show();
    });

    const recovery = labelledSelect("Shown as", "recovery");
    recovery.control.addEventListener("change", () => {
      const before = placeKind();
      wantsRecovered = recovery.control.value === "spr";
      over = wantsRecovered || recovery.control.value === "raw" ? "mean" : (recovery.control.value as Over);
      if (placeKind() !== before) forgetPlace();
      paintControls();
      void show();
    });
    const whyNot = document.createElement("p");
    whyNot.className = "nw-field__hint";
    whyNot.setAttribute("data-result-why-not", "");

    // Step, and the layer of a grid
    const step = sliderOf("step", steps.length - 1, (value) => {
      at = value;
      paintControls();
      void show();
    });
    const layerAxis = labelledSelect("Layer across", "axis");
    AXES.forEach((name, n) => layerAxis.control.add(new Option(name, String(n), n === axis, n === axis)));
    const layerPlace = sliderOf("layer", 0, (value) => {
      layer = value;
      paintControls();
      void show();
    });
    layerAxis.control.addEventListener("change", () => {
      axis = Number(layerAxis.control.value);
      layer = Math.floor(grid!.shape[axis]! / 2);
      paintControls();
      void show();
    });

    // Cut through a mesh
    const cutAxis = labelledSelect("Cut", "cut");
    cutAxis.control.add(new Option("none", ""));
    AXES.forEach((name, n) => cutAxis.control.add(new Option(`across ${name}`, String(n))));
    const cutPlace = sliderOf("cut-place", CUTS, moveCut);
    cutPlace.control.value = String(CUTS / 2);
    const cutSide = document.createElement("input");
    cutSide.type = "checkbox";
    cutSide.setAttribute("data-result-control", "cut-side");
    const cutSideLabel = document.createElement("label");
    cutSideLabel.className = "nw-results__check";
    cutSideLabel.append(cutSide, "Show the other side");
    cutAxis.control.addEventListener("change", moveCut);
    cutSide.addEventListener("change", moveCut);

    function moveCut(): void {
      const across = cutAxis.control.value;
      if (across === "") cut = null;
      else {
        const [from, to] = ends[Number(across)]!;
        const axis = Number(across);
        const at = from + ((to - from) * Number(cutPlace.control.value)) / CUTS;
        cut = { axis, at, above: ABOVE[axis] !== cutSide.checked };
      }
      paintControls();
      void show();
    }

    const erodedBox = document.createElement("input");
    erodedBox.type = "checkbox";
    erodedBox.setAttribute("data-result-control", "eroded");
    const erodedLabel = document.createElement("label");
    erodedLabel.className = "nw-results__check";
    erodedLabel.append(erodedBox, "Show eroded elements");
    erodedLabel.hidden = erosion === undefined || grid !== null;
    erodedBox.addEventListener("change", () => {
      showsEroded = erodedBox.checked;
      void show();
    });

    const linesBox = document.createElement("input");
    linesBox.type = "checkbox";
    linesBox.setAttribute("data-result-control", "lines");
    const linesLabel = document.createElement("label");
    linesLabel.className = "nw-results__check";
    linesLabel.append(linesBox, "Show element lines");
    linesLabel.hidden = grid !== null;
    linesBox.addEventListener("change", () => {
      hasLines = linesBox.checked;
      paint();
    });

    const shape = shapeControls({
      displacements: overview.displacements,
      lengthUnit: overview.length_unit,
      read: () => void show(),
      // Nothing is shown after a problem, which may be gone with the new choice.
      paint: () => (shown ? paint() : void show()),
    });

    // Picture and scale of colours
    canvas.className = "nw-results__canvas";
    canvas.tabIndex = 0;
    canvas.setAttribute("role", "application");
    canvas.setAttribute("aria-label", "Picture of the results. The arrow keys turn it, plus and minus zoom.");
    const highest = document.createElement("span");
    const lowest = document.createElement("span");
    const bar = document.createElement("div");
    bar.className = "nw-results__bar";
    bar.style.background = gradientOf(COLOURS);
    const scale = document.createElement("div");
    scale.className = "nw-results__scale";
    scale.append(highest, bar, lowest);
    const stage = document.createElement("div");
    stage.className = "nw-results__stage";
    stage.append(canvas, scale);
    const legend = document.createElement("p");
    legend.className = "nw-field__hint";
    legend.textContent = "Drag to turn, scroll to zoom, click for the value. Axes: x red, y yellow, z green.";

    const low = labelledInput("Lowest colour at", "low", "number");
    const high = labelledInput("Highest colour at", "high", "number");
    for (const { control } of [low, high]) control.addEventListener("change", () => fixRange(Number(control.value)));
    const fit = createButton("Fit to each step", {
      size: "small",
      variant: "quiet",
      onClick: () => {
        fixed = null;
        paint();
      },
    });
    fit.setAttribute("data-result-fit", "");
    const full = createButton("Full range", {
      size: "small",
      variant: "quiet",
      onClick: () => {
        isFull = fixed !== null || !isFull;
        fixed = null;
        paint();
      },
    });
    full.setAttribute("data-result-full", "");
    const whole = createButton("See the whole part", { size: "small", onClick: () => picture?.whole() });
    const range = document.createElement("div");
    range.className = "nw-results__row";
    range.append(low.label, high.label, fit, full, whole);

    // Value at a place
    const placeInput = document.createElement("input");
    placeInput.type = "text";
    placeInput.inputMode = "numeric";
    placeInput.setAttribute("data-result-place", "");
    decorateControl(placeInput);
    const placeLabel = document.createElement("label");
    const placeName = document.createElement("span");
    placeLabel.append(placeName, placeInput);
    const read = createButton("Read the value", { size: "small" });
    const form = document.createElement("form");
    form.className = "nw-results__row";
    form.append(placeLabel, read);
    read.type = "submit";
    const answer = document.createElement("p");
    answer.setAttribute("role", "status");
    answer.setAttribute("data-result-value", "");
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      const parts = placeInput.value.trim().split(/[\s,;]+/);
      const isWhole = parts.every((text) => /^\d+$/.test(text));
      if (!isWhole || parts.length !== (info().at === "cell" ? 3 : 1)) {
        forgetPlace();
        answer.textContent = info().at === "cell" ? "Type three whole numbers, such as 3 5 7." : "Type one whole number.";
        return;
      }
      place = parts.map(Number);
      marked = null;
      picture?.mark(grid ? middleOf(grid, place) : null);
      void probe();
      analysis.refresh();
    });

    const stepsWithField = (all?: string[]): number[] =>
      steps.flatMap(({ step, fields }, n) => ((all ? all.every((name) => fields.includes(name)) : instead ? instead.has(step) : fields.includes(field)) ? [n] : []));

    function fileName(isAll: boolean): string {
      const { wanted: of, words } = shown!;
      const parts = words ? [words.title, isAll ? "" : `step ${of.step}`] : [of.field, choiceOf(of).name, shown!.numbers.recovered ? "recovered" : OVER[of.over], shape.name(isAll || isMoved()), isAll ? "" : `step ${of.step}`].filter((text) => text !== "");
      return parts.join(" ").trim().replace(/[^A-Za-z0-9-]+/g, "_");
    }

    const saving = savingControls({
      shell: options.pictures,
      name: fileName,
      frame: (times) => picture!.frame(times),
      png: async (frame, isAll) => picture!.png(frame, textsOf(isAll), !isAll),
      steps: stepsWithField,
      now: () => ({ at, colours: fixed }),
      async show(n, colours) {
        [at, fixed] = [n, colours];
        paintControls();
        await show();
        if (!shown && !isClosed) throw new Error(status.textContent!);
        return shown && rangeOf(shown.numbers, shown.words, isFull);
      },
      hold(isHeld) {
        isSeries = isHeld;
        // The step from before the series could not be shown again.
        if (!isHeld && !shown) answer.textContent = "";
        if (!isHeld && inside) paintInside();
        if (!isHeld) analysis.cameBack();
        for (const part of parts) if (part !== saving.root) part.toggleAttribute("inert", isHeld);
      },
      isClosed: () => isClosed,
    });

    const blender = blenderControls({
      shell: options.blender,
      pictures: options.pictures,
      runId,
      version,
      isMesh: grid === null,
      steps: (fields) => stepsWithField(fields).map((n) => steps[n]!.step),
      numbers: names
        .filter((name) => name !== erosion)
        .flatMap((name) => overview.fields[name]!.choices.map((one) => ({ field: name, choice: one, name: [titleOf(name), one.name].filter(Boolean).join(", ") }))),
      scene: (isAll) => ({
        // Each step leaves out its own eroded elements.
        wanted: { ...shown!.wanted, without_eroded: erosion !== undefined && !showsEroded },
        shape: shape.chosen(),
        colours: fixed,
        look: picture!.look(),
        frame: picture!.frame(1),
        title: blenderTitle(isAll),
        about: aboutCutaway(),
        name: fileName(isAll),
      }),
    });

    const analysis = analysisPanel({
      shell: options.analysis,
      runId,
      overview,
      // An element that was marked for other numbers is no node of the field.
      shown: () => shown && { wanted: shown.wanted, choice: choiceOf(shown.wanted), place: placeKind() === fieldKind() ? place : null },
      goTo(step) {
        // A curve of the solver has steps that were not saved.
        const far = (one: { step: number }): number => Math.abs(one.step - step);
        at = steps.reduce((best, one, n) => (far(one) < far(steps[best]!) ? n : best), 0);
        paintControls();
        void show();
      },
      highlight: (of, marks) => picture?.highlight(of, marks) ?? true,
      drawInside(faces) {
        inside = faces;
        paintInside();
      },
      drawInstead(numbers) {
        const before = placeKind();
        instead = numbers;
        fixed = null;
        isFull = false;
        blender.root.hidden = numbers !== null || !picture;
        if (placeKind() !== before) forgetPlace();
        paintControls();
        void show();
      },
      others: options.others,
      open: (id) => shell.open(id),
      answered: options.answered ?? new Map(),
    });

    /** The picture itself names its step, the eroded elements and the two limits. */
    function aboutCutaway(): string {
      const { cut } = shown!.wanted;
      const kept = cut ? `${cut.above ? "above" : "up to"} ${AXES[cut.axis]} = ${withUnit(short(cut.at), overview.length_unit)} kept` : "";
      return [shape.title(true)[0], kept].filter(Boolean).join(", ");
    }

    /** Blender adds the range, the step with its time, and the unit. */
    function blenderTitle(isAll: boolean): string {
      const { numbers, wanted: of, eroded } = shown!;
      const about = overview.fields[of.field]!;
      let gone = "";
      if (isAll) gone = erosion !== undefined && !showsEroded ? "eroded elements left out" : "";
      else if (eroded > 0) gone = `${eroded} eroded ${eroded === 1 ? "element" : "elements"} left out`;
      const goneShort = gone && "eroded left out";
      let kind: [string, string] = about.can_recover ? ["raw", "raw"] : ["", ""];
      if (numbers.recovered) kind = ["recovered (SPR)", "recovered"];
      else if (of.over !== "mean") kind = [OVER[of.over], of.over === "largest" ? "max at point" : "min at point"];
      else if (numbers.isMean) kind = ["raw means of elements", "raw means"];
      const value = choiceOf(of).name;
      const cutAt = of.cut ? `${of.cut.above ? "above" : "up to"} ${AXES[of.cut.axis]} = ${short(of.cut.at)}` : "";
      // Blender names the steps that cannot be deformed.
      return titleFrom(titleOf(of.field), [[value.slice(0, 24), value.length > 12 ? `${value.slice(0, 11)}…` : value], shape.title(isAll || isMoved()), kind, [gone, goneShort], of.cut ? "cut" : ""], [about.measure ?? "", cutAt]);
    }

    /** What the window says about the picture, for a file that is seen without the window. */
    function textsOf(isAll: boolean): Texts {
      const { numbers, wanted: of, eroded, words } = shown!;
      const about = overview.fields[of.field]!;
      const { time } = steps.find(({ step }) => step === of.step)!;
      const name = words ? [words.title] : [titleOf(of.field), choiceOf(of).name, about.measure ?? "", numbers.recovered ? "recovered (SPR)" : OVER[of.over]];
      const what = [...name, `step ${of.step}`, time === null ? "" : `time ${short(time)}`, shape.name(isMoved())];
      const parts = [`${[...what, whereOf(of)].filter((text) => text !== "").join(", ")}.`];
      if (of.cut) parts.push("The other elements are left out.");
      parts.push(...shapeNotes());
      if (eroded > 0) parts.push(leftOut(eroded));
      const { range, hasGaps } = drawn(numbers);
      if (!range) parts.push("There are no numbers in it.");
      else if (hasGaps) parts.push(`Places without a number are ${of.layer ? "left empty" : "grey"}.`);
      if (beyond) parts.push(beyond);
      const { unit, about: note } = words ? { unit: words.unit, about: words.notes.join(" ") } : choiceOf(of);
      if (note) parts.push(note);
      if (unit === null) parts.push("The run names no unit.");
      if (numbers.recovered) parts.push(...limitsOf(numbers.recovered));
      if (isAll) parts.push("All pictures of this series have the same range of colours.");
      return { high: withUnit(highest.textContent!, unit), low: withUnit(lowest.textContent!, unit), caption: parts.join(" ") };
    }

    function forgetPlace(): void {
      place = null;
      probing += 1;
      answer.textContent = "";
      placeInput.value = "";
      marked = null;
      picture?.mark(null);
    }

    /** `typed` is the end that has changed. */
    function fixRange(typed: number): void {
      if (shown?.words?.isSigned) {
        if (typed === 0) {
          // All of the other sign would have the colour of nothing at all, or zero that of the end.
          paint();
          status.textContent = "The colours go from minus to plus with zero in the middle, so they cannot end at 0.";
          return;
        }
        // Zero keeps the colour in the middle.
        fixed = { low: -Math.abs(typed), high: Math.abs(typed) };
        paint();
        return;
      }
      const [from, to] = [Number(low.control.value), Number(high.control.value)];
      const isRange = low.control.value !== "" && high.control.value !== "" && from < to;
      if (!isRange) {
        // What was typed stays, so that the other end can follow.
        status.textContent = "The lowest number must be below the highest.";
        return;
      }
      fixed = { low: from, high: to };
      paint();
    }

    function paintControls(): void {
      for (const button of fieldGroup.querySelectorAll("button")) {
        button.setAttribute("aria-pressed", String(button.getAttribute("data-result-field") === field));
      }
      part.control.replaceChildren(
        ...info().choices.map((one, n) => new Option(one.name, String(n), one === choice, one === choice))
      );
      part.label.hidden = info().choices.length < 2;
      const ways: [string, string][] = [["raw", "Raw"]];
      if (info().points > 1) ways.push(["largest", "Raw, largest at a point"], ["smallest", "Raw, smallest at a point"]);
      if (info().can_recover && choice.can_recover) ways.push(["spr", "Recovered (SPR)"]);
      recovery.control.replaceChildren(...ways.map(([value, text]) => new Option(text, value)));
      recovery.control.value = recovers() ? "spr" : wanted().over === "mean" ? "raw" : over;
      recovery.label.hidden = ways.length < 2;
      whyNot.textContent = [info().why_not, info().missing].filter(Boolean).join(" ");
      whyNot.hidden = whyNot.textContent === "";
      const { time } = steps[at]!;
      step.name.textContent = `Step ${steps[at]!.step} (${at + 1} of ${steps.length})${time === null ? "" : `, time ${short(time)}`}`;
      step.control.value = String(at);
      step.control.setAttribute("aria-valuetext", step.name.textContent);
      step.label.hidden = steps.length < 2;
      if (grid) {
        layerPlace.control.max = String(grid.shape[axis]! - 1);
        layerPlace.control.value = String(layer);
        layerPlace.name.textContent = `Layer ${layer} of 0 to ${grid.shape[axis]! - 1}`;
        layerPlace.control.setAttribute("aria-valuetext", layerPlace.name.textContent);
      }
      // A cut lies between the ends of the part, which come with its surface.
      cutAxis.control.disabled = ends.length === 0;
      cutPlace.label.hidden = cut === null;
      cutSideLabel.hidden = cut === null;
      if (cut) {
        cutPlace.name.textContent = `Cut at ${AXES[cut.axis]} = ${short(cut.at)}${overview.length_unit ? ` ${overview.length_unit}` : ""}`;
        cutPlace.control.setAttribute("aria-valuetext", cutPlace.name.textContent);
      }
      placeName.textContent = placeKind() === "cell" ? "Cell (x, y, z), counted from 0" : `Number of the ${placeKind()}, counted from 0`;
    }

    /** Read the numbers. While that lasts, only the last wish is kept. */
    async function show(): Promise<void> {
      isStale = true;
      if (isReading) return;
      isReading = true;
      saving.setReady(false);
      blender.setReady(false);
      try {
        while (isStale && !isClosed) {
          isStale = false;
          await readOnce();
        }
      } finally {
        isReading = false;
        saving.setReady(shown !== null);
        blender.setReady(shown !== null);
      }
    }

    async function readOnce(): Promise<void> {
      const now = wanted();
      root.setAttribute("aria-busy", "true");
      try {
        const source = instead;
        if (!source && !steps[at]!.fields.includes(field)) throw new Error(`Step ${now.step} has no field "${field}".`);
        const hides = !grid && !showsEroded && erosion !== undefined && steps[at]!.fields.includes(erosion);
        const eroded = hides ? await shell.eroded(runId, version, now.step) : { count: 0, key: "" };
        if (isClosed) return;
        now.without_eroded = eroded.count > 0;
        let faces = surface;
        const facesOf = JSON.stringify([now.cut, eroded.key]);
        if (!grid && picture && (!faces || surfaceOf !== facesOf)) {
          if (!faces) status.textContent = "Finding the outer surface…";
          faces = readSurface(await shell.surface(runId, version, now.cut, now.without_eroded ? now.step : null));
          if (isClosed) return;
          if (ends.length === 0) {
            ends = faces.ends;
            paintControls();
          }
        }
        const erodedIn = now.without_eroded ? now.step : null;
        const by = picture ? (shape.chosen()?.field ?? null) : null;
        const movedBy = by !== null && steps[at]!.fields.includes(by) ? by : null;
        // The colours do not depend on it, so a problem with it leaves them on the screen.
        const shiftOf = async (of: ShiftOf): Promise<{ shift: Shift | null; problem: string }> => {
          try {
            return { shift: movedBy === null ? null : readShift(await shell.shift(runId, version, now.step, movedBy, of)), problem: "" };
          } catch (error) {
            return { shift: null, problem: messageOf(error) };
          }
        };
        const insideOf = insideKey(now.step, movedBy);
        const [{ bytes, words }, { shift, problem }, nextEdges, nextInside] = await Promise.all([
          source ? source.read(now).then(({ bytes, words }) => ({ bytes, words: { ...words, at: source.at } })) : shell.numbers(runId, version, now).then((bytes) => ({ bytes, words: null })),
          shiftOf({ drawn: { cut: now.cut, eroded_in: erodedIn } }),
          movedBy === null || !shape.hasOutline() || edges?.of === facesOf ? edges : shell.outline(runId, version, now.cut, erodedIn).then((ends) => ({ of: facesOf, places: new Float32Array(ends) })),
          // A saved series leaves out what is inside.
          !inside || isSeries || (insideShift?.of === insideOf && !insideShift.problem) ? insideShift : shiftOf({ cracks: inside.of }).then((own) => ({ of: insideOf, ...own })),
        ]);
        if (isClosed) return;
        const numbers = readNumbers(bytes);
        // Faces and numbers change together, also for a click in between. The marked place may be
        // hidden now; its value stays.
        if (surfaceOf !== facesOf && !isSeries) {
          marked = null;
          picture?.mark(null);
        }
        surface = faces;
        surfaceOf = facesOf;
        shown = { numbers, wanted: now, eroded: eroded.count, movedBy, shift, problem, words };
        edges = nextEdges;
        insideShift = nextInside;
        paint();
        if (!isSeries) analysis.refresh();
        if (place && !isStale && !isSeries) await probe();
      } catch (error) {
        if (isClosed) return;
        // Numbers of another step must not stay under the name of this one.
        shown = null;
        scale.hidden = true;
        canvas.hidden = true;
        // A series comes back to the step that the value belongs to.
        if (!isSeries) answer.textContent = "";
        status.textContent = messageOf(error);
      } finally {
        root.removeAttribute("aria-busy");
      }
    }

    function paint(): void {
      if (!shown) return;
      const { numbers, wanted: of, eroded, words } = shown;
      const colour = fixed ?? rangeOf(numbers, words, isFull) ?? { low: 0, high: 1 };
      beyond = words ? beyondOf(numbers.values, colour, words) : "";
      const colours = words?.isSigned ? SIGNED_COLOURS : COLOURS;
      bar.style.background = gradientOf(colours);
      picture?.useColours(colours);
      if (surface) {
        linesBox.checked = hasLines ?? surface.owner.length <= FACES_WITH_LINES;
        picture?.showLines(linesBox.checked);
      }
      canvas.hidden = false;
      scale.hidden = false;
      if (grid) picture?.showLayer(grid, of.layer![0], of.layer![1], numbers.values, colour.low, colour.high);
      else if (surface && picture) paintFaces(picture, surface, numbers.values, colour);
      highest.textContent = short(colour.high);
      lowest.textContent = short(colour.low);
      low.control.value = precise(colour.low);
      high.control.value = precise(colour.high);
      fit.hidden = fixed === null;
      full.hidden = !words;
      full.setAttribute("aria-pressed", String(isFull && fixed === null));
      status.textContent = [withoutPicture, summary(numbers, of, eroded, words)].filter((text) => text !== "").join(" ");
    }

    /** The faces are drawn deformed. */
    function isMoved(): boolean {
      return shown !== null && shown.shift !== null && shape.chosen()?.field === shown.movedBy;
    }

    function shapeNotes(): string[] {
      const { step, cut: isCut } = shown!.wanted;
      const by = shape.chosen()?.field;
      const hasField = by !== undefined && steps.find((one) => one.step === step)!.fields.includes(by);
      // It is on its way.
      if (hasField && shown!.movedBy !== by) return [];
      return shape.notes(isMoved(), step, hasField, isCut !== null, shown!.problem);
    }

    function paintFaces(on: Picture, of: Surface, values: Float32Array, colour: { low: number; high: number }): void {
      shape.saw(isMoved() ? shown!.shift : null, Math.hypot(...of.ends.map(([from, to]) => to - from)), isSeries);
      const shift = isMoved() ? shown!.shift : null;
      const factor = shift ? shape.chosen()!.factor : 1;
      const before = drawnFaces;
      if (before?.of !== of || before.shift !== shift || before.factor !== factor) {
        drawnFaces = { faces: shift ? { ...of, places: movedPlaces(of.places, shift, factor) } : of, of, shift, factor };
      }
      const { faces } = drawnFaces!;
      on.showSurface(faces, values, colour.low, colour.high);
      if (drawnFaces === before) return;
      const lines = shift && shape.hasOutline() && edges?.of === surfaceOf ? edges.places : null;
      if (lines !== drawnEdges) on.outline(lines);
      drawnEdges = lines;
      if (isSeries) return;
      if (marked) on.mark(placeOf(faces, marked));
      if (inside) paintInside();
    }

    function insideKey(step: number, movedBy: string | null): string {
      return JSON.stringify([step, movedBy, inside?.of]);
    }

    /** It moves with the part, or is not drawn until it can. */
    function paintInside(): void {
      if (!inside || !isMoved()) {
        picture?.drawInside(inside);
        return;
      }
      const isKnown = hasInsideShift();
      const shift = isKnown ? insideShift!.shift : null;
      picture?.drawInside(shift ? { ...inside, places: movedPlaces(inside.places, shift, shape.chosen()!.factor) } : null);
      // A series that is being saved reads its steps in its own order.
      if (!isKnown && !isSeries) void show();
    }

    function hasInsideShift(): boolean {
      return insideShift?.of === insideKey(shown!.wanted.step, shown!.movedBy);
    }

    const choiceOf = (of: Wanted): Choice =>
      overview.fields[of.field]!.choices.find(({ reduce }) => JSON.stringify(reduce) === JSON.stringify(of.reduce))!;

    function whereOf(of: Wanted): string {
      if (of.layer) return `layer ${of.layer[1]} across ${AXES[of.layer[0]]}`;
      if (!of.cut) return "the outer surface";
      return `the elements with their middle ${of.cut.above ? "above" : "up to"} ${AXES[of.cut.axis]} = ${short(of.cut.at)}`;
    }

    function leftOut(eroded: number): string {
      return `${eroded} eroded ${eroded === 1 ? "element is" : "elements are"} left out.`;
    }

    function summary(numbers: Numbers, of: Wanted, eroded: number, words: Words | null): string {
      // Not that of the controls: another field may be on its way.
      const about = overview.fields[of.field]!;
      const { unit, name, about: note } = words ? { unit: words.unit, name: "", about: words.notes.join(" ") } : choiceOf(of);
      const { recovered } = numbers;
      const kind = words ? (words.at ?? (of.recovered ? "node" : about.at)) : about.at;
      const title = words ? [words.title] : [titleOf(of.field), name, about.measure ?? "", recovered ? "recovered (SPR)" : OVER[of.over]];
      const what = [...title, `step ${of.step}`, shape.name(isMoved())].filter((text) => text !== "").join(", ");
      const parts = [`${what}, ${whereOf(of)}.`, ...shapeNotes()];
      if (inside && isMoved() && hasInsideShift() && !insideShift!.shift) parts.push(`The faces inside of the part are not drawn, because their displacement ${insideShift!.problem ? `cannot be read: ${insideShift!.problem}` : "lacks numbers."}`);
      if (recovered) parts.push(...aboutRecovered(recovered, numbers, of));
      else if (!numbers.range) parts.push("There are no numbers in it.");
      else if (numbers.range.low.value === numbers.range.high.value) {
        parts.push(`${numbers.hasGaps ? "All numbers are" : "Everywhere"} ${withUnit(short(numbers.range.low.value), unit)}.`);
      } else {
        const { low: least, high: most } = numbers.range;
        const placeOf = (n: number): string => (of.layer ? `cell ${cellOfLayer(grid!, of.layer[0], of.layer[1], n).join(", ")}` : `${kind} ${n}`);
        const text = (value: number): string => withUnit(short(value), unit);
        const scope = of.layer ? "of the layer" : ofWhole(of);
        parts.push(`Highest ${scope}: ${text(most.value)} at ${placeOf(most.place)}; lowest: ${text(least.value)} at ${placeOf(least.place)}.`);
      }
      if (!recovered && numbers.hasGaps && numbers.range) parts.push(`Places without a number are ${of.layer ? "left empty" : "grey"}.`);
      if (eroded > 0) parts.push(leftOut(eroded));
      if (!words && OVER[of.over]) parts.push(`Each element has the ${of.over} number at one of its integration points.`);
      else if (numbers.isMean) parts.push(`${recovered ? "For the raw values, each" : "Each"} element has the mean of its integration points${numbers.isWeighted ? ", weighted by their volume" : ""}${numbers.isPartlyPlain ? " where it is known" : ""}.`);
      if (beyond) parts.push(beyond);
      if (note) parts.push(note);
      if (unit === null) parts.push(words ? "There is no unit, because the runs do not name all that it needs." : "The run names no unit.");
      return parts.join(" ");
    }

    function ofWhole(of: Wanted): string {
      return of.cut ? "of the whole part, also beyond the cut" : "of the whole part, also inside it";
    }

    function aboutRecovered(recovered: NonNullable<Numbers["recovered"]>, raw: Numbers, of: Wanted): string[] {
      const { unit } = choiceOf(of);
      const ends = (range: Range, kind: string): string => {
        const end = ({ value, place }: Range["low"]): string => `${withUnit(short(value), unit)} at ${kind} ${place}`;
        return `${end(range.high)}; lowest: ${end(range.low)}.`;
      };
      const parts: string[] = [];
      if (recovered.range) parts.push(`Highest recovered value on the drawn faces: ${ends(recovered.range, "node")}`);
      else parts.push("There are no recovered values on the drawn faces.");
      if (raw.range) parts.push(`Highest raw value ${ofWhole(of)}: ${ends(raw.range, "element")}`);
      if (recovered.hasGaps && recovered.range) parts.push("Nodes without a number are grey.");
      parts.push("A recovered value comes from a fit to the integration points of the elements around the node.");
      if (overview.has_regions) parts.push("Each region has a fit of its own.");
      if (erosion !== undefined && steps.some((one) => one.step === of.step && one.fields.includes(erosion))) {
        parts.push("Eroded elements take no part in it.");
      }
      return [...parts, ...limitsOf(recovered)];
    }

    /** What the reader of recovered values has to know, also in a saved picture. */
    function limitsOf({ means, neighbours, linear }: NonNullable<Numbers["recovered"]>): string[] {
      const parts = overview.has_regions ? [] : ["The run names no regions, so all elements count as one region."];
      const at = (count: number): string => `At ${count} drawn ${count === 1 ? "node" : "nodes"}`;
      if (neighbours > 0) parts.push(`${at(neighbours)} the value comes from the fits of neighbouring nodes.`);
      if (linear > 0) parts.push(`${at(linear)} the fit is linear, not quadratic.`);
      if (means > 0) parts.push(`${at(means)} the points do not allow a fit; their mean is shown there.`);
      return parts;
    }

    async function probe(): Promise<void> {
      const token = ++probing;
      const [asked, now, of, number] = [place!, wanted(), info(), choice];
      now.without_eroded = shown !== null && shown.eroded > 0;
      try {
        if (instead) {
          const text = await instead.probe(now, asked);
          if (!isClosed && token === probing) answer.textContent = `${capital(placeKind())} ${asked.join(", ")}, step ${now.step}: ${text}`;
          return;
        }
        if (now.recovered) {
          const sides = await shell.probeRecovered(runId, version, now, asked[0]!);
          if (!isClosed && token === probing) answer.textContent = recoveredAt(asked[0]!, now, of, number, sides, (region) => wordsOfRegion(overview, region));
          return;
        }
        const found = await shell.probe(runId, version, now, asked);
        if (isClosed || token !== probing) return;
        const name = [number.name || titleOf(now.field), OVER[now.over]].filter(Boolean).join(", ");
        const parts = [`${capital(of.at)} ${asked.join(", ")}, step ${now.step}: ${name} ${withUnit(short(found.value), number.unit)}.`];
        if (found.at_points) {
          const [least, most] = found.at_points.map((value) => withUnit(short(value), number.unit));
          parts.push(least === most ? `It is ${least} at each of its ${found.points} integration points.` : `At its ${found.points} integration points it goes from ${least} to ${most}.`);
        }
        if (found.is_eroded) parts.push(`This ${of.at} is eroded in this step.`);
        if (found.components.length > 1) parts.push(componentsOf(found.components, of));
        if (found.points > 1 && (now.over === "mean" || found.components.length > 1)) parts.push(`Means of ${found.points} integration points${found.mean === "weighted" ? ", weighted by their volume" : ""}.`);
        answer.textContent = parts.join(" ");
      } catch (error) {
        if (!isClosed && token === probing) answer.textContent = messageOf(error);
      }
    }

    function onPick(spot: Spot): void {
      let point = spot.point;
      if ("cell" in spot) place = spot.cell;
      else if (placeKind() === "element") place = [surface!.owner[spot.face]!];
      else {
        // Where the picture has the faces, not where the run has them.
        const { faces } = drawnFaces!;
        const corner = nearest(faces, spot.face, point);
        place = [faces.nodes[corner]!];
        point = Array.from(faces.places.subarray(3 * corner, 3 * corner + 3)) as [number, number, number];
      }
      placeInput.value = place.join(" ");
      marked = "face" in spot ? onFace(drawnFaces!.faces, spot.face, point) : null;
      picture?.mark(point);
      void probe();
      if ("cell" in spot) analysis.picked(spot);
      else {
        const corner = 4 * spot.face;
        const { owner, nodes } = surface!;
        analysis.picked({ element: owner[spot.face]!, node: nodes[nearest(drawnFaces!.faces, spot.face, spot.point)]!, nodes: [...nodes.subarray(corner, corner + 4)] });
      }
      analysis.refresh();
    }

    paintControls();
    const top = document.createElement("div");
    top.className = "nw-results__row";
    top.append(fieldGroup, part.label, recovery.label);
    const layers = document.createElement("div");
    layers.className = "nw-results__row";
    layers.append(layerAxis.label, layerPlace.label);
    layers.hidden = grid === null;
    const cuts = document.createElement("div");
    cuts.className = "nw-results__row";
    cuts.append(cutAxis.label, cutPlace.label, cutSideLabel, erodedLabel, linesLabel);
    cuts.hidden = grid !== null;
    const parts: HTMLElement[] = [top, whyNot, stage, status, legend, step.label, layers, cuts, shape.root, range, saving.root, blender.root, form, answer, analysis.root];
    return {
      parts,
      stopWork(): void {
        blender.close();
        analysis.close();
      },
      useWithoutPicture(message: string): void {
        withoutPicture = message;
        stage.hidden = true;
        legend.hidden = true;
        range.hidden = true;
        shape.root.hidden = true;
        saving.root.hidden = true;
        blender.root.hidden = true;
        for (const part of [cutAxis.label, cutPlace.label, cutSideLabel]) part.style.display = "none";
      },
      show(): Promise<void> {
        picture?.onPick(onPick);
        return show();
      },
    };
  }

  return () => {
    if (isClosed) return;
    isClosed = true;
    stopWork();
    picture?.destroy();
    picture = null;
    root.remove();
    closing = shell.close().catch((error: unknown) => console.warn("[result_view] the results were not closed:", error));
  };
}

function componentsOf(values: (number | null)[], field: FieldInfo): string {
  const named = values.map((value, n) => [field.components[n], short(value)].filter(Boolean).join(" "));
  return `Components: ${named.join(", ")}.`;
}

function gradientOf(colours: Colours): string {
  return `linear-gradient(to top, ${colours.map(({ at, rgb }) => `rgb(${rgb.join(",")}) ${at * 100}%`).join(", ")})`;
}

/** The range of the colours. Zero is in the middle for numbers with a sign. Those of an analysis leave out the largest, unless `isFull`. */
function rangeOf(numbers: Numbers, words: InsteadWords | null, isFull: boolean): { low: number; high: number } | null {
  const { range } = drawn(numbers);
  if (!range) return null;
  const [low, high] = [range.low.value, range.high.value];
  if (!words) return { low, high };
  const most = words.isSigned ? Math.max(Math.abs(low), Math.abs(high)) : high;
  const end = isFull ? most : endOfBody(numbers.values, words.isSigned);
  // When nothing stands out, all of it is shown.
  const top = end > low && end > 0 && end < most / 2 ? end : most;
  return { low: words.isSigned ? -top : low, high: top };
}

/** The value, or its size, that all but a few of the drawn ones do not pass. */
function endOfBody(values: Float32Array, isSigned: boolean): number {
  const some = new Float32Array(Math.min(values.length, LOOKED_AT));
  let count = 0;
  for (let n = 0; n < some.length; n++) {
    const value = values[Math.floor((n * values.length) / some.length)]!;
    if (Number.isFinite(value)) some[count++] = isSigned ? Math.abs(value) : value;
  }
  return count === 0 ? 0 : some.subarray(0, count).sort()[Math.ceil(MOST_OF_BODY * count) - 1]!;
}

/** What lies beyond the ends of the colours. */
function beyondOf(values: Float32Array, { low, high }: { low: number; high: number }, { unit, isSigned }: InsteadWords): string {
  let [count, out, least, most] = [0, 0, Infinity, -Infinity];
  for (const value of values) {
    if (!Number.isFinite(value)) continue;
    count += 1;
    if (value < low || value > high) out += 1;
    least = Math.min(least, value);
    most = Math.max(most, value);
  }
  // The ends in the controls are rounded.
  const slack = 1e-6 * Math.max(Math.abs(low), Math.abs(high));
  const [isBelow, isAbove] = [least < low - slack, most > high + slack];
  if (!isBelow && !isAbove) return "";
  const text = (value: number): string => withUnit(short(value), unit);
  const share = (100 * out) / count;
  const ends = isSigned ? `±${text(high)}` : `${text(low)} and ${text(high)}`;
  const far = [isBelow ? `down to ${text(least)}` : "", isAbove ? `up to ${text(most)}` : ""].filter(Boolean).join(" and ");
  return `The colours end at ${ends}; ${share < 0.1 ? "less than 0.1" : share.toFixed(1).replace(/\.0$/, "")} % of the drawn values lie beyond, ${far}, in the colours of the ends.`;
}

/** What the colours show: recovered values, else those of the file. */
function drawn(numbers: Numbers): Pick<Numbers, "range" | "hasGaps"> {
  return numbers.recovered ?? numbers;
}

function recoveredAt(node: number, of: Wanted, field: FieldInfo, number: Choice, sides: Recovered[], wordsOf: (region: number) => string): string {
  const parts = [`Node ${node}, step ${of.step}, ${number.name || titleOf(of.field)}, recovered (SPR).`];
  if (sides.length === 0) parts.push("No element is left at this node, so it has no value.");
  for (const side of sides) {
    const value = withUnit(short(side.value), number.unit);
    const own = `${side.elements} ${side.elements === 1 ? "element" : "elements"}`;
    const from = {
      fit: own,
      linear: `${own} with a linear fit`,
      neighbours: "the fits of neighbouring nodes",
      linear_neighbours: "linear fits of neighbouring nodes",
      mean: `${own}, the mean of their points because they do not allow a fit`,
    }[side.source];
    const region = side.region === null ? "" : wordsOf(side.region);
    parts.push(`${region && `${region[0]!.toUpperCase()}${region.slice(1)}: `}${value}, from ${from}.`);
    if (side.components.length > 1) parts.push(componentsOf(side.components, field));
  }
  return parts.join(" ");
}

function sliderOf(id: string, max: number, onMove: (value: number) => void) {
  const input = document.createElement("input");
  input.type = "range";
  input.min = "0";
  input.max = String(max);
  input.step = "1";
  input.addEventListener("input", () => onMove(Number(input.value)));
  const parts = labelControl("", id, input);
  parts.label.className = "nw-results__slider";
  return parts;
}

/** The corner of a face that is nearest to a point. */
function nearest(surface: Surface, face: number, point: readonly number[]): number {
  const distance = (corner: number): number =>
    Math.hypot(...point.map((x, i) => x - surface.places[3 * corner + i]!));
  return [0, 1, 2, 3].map((n) => 4 * face + n).reduce((best, corner) => (distance(corner) < distance(best) ? corner : best));
}

function middleOf(grid: Grid, cell: readonly number[]): [number, number, number] {
  return cell.map((n, i) => grid.origin[i]! + (n + 0.5) * grid.spacing[i]!) as [number, number, number];
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

function titleOf(field: string): string {
  return capital(field.replace(/_/g, " "));
}

function withUnit(text: string, unit: string | null): string {
  return unit ? `${text} ${unit}` : text;
}

function precise(value: number): string {
  return String(Number(value.toPrecision(7)));
}

function short(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "not a number";
  return String(Number(value.toPrecision(5)));
}
