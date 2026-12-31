/** "Render with Blender": pictures or a film of what the results view shows, drawn by the user's own Blender. */

import { messageOf } from "../platform/results_folder.ts";
import type { Choice, Reduce, Wanted } from "../platform/run_results.ts";
import { createButton, decorateControl } from "../ui/components.ts";
import type { Shape } from "./result_shape.ts";
import type { ChosenPlace, Frame, PictureShell, Range } from "./result_saving.ts";

const NW_BLENDER_PAGE = "https://github.com/NumerixWeave/NW_blender";
const BLENDER_PAGE = "https://www.blender.org/download/";
/** Longer titles are refused. */
const MOST_TITLE = 100;
/** Letters of the name that a title keeps while other parts can be shorter. */
const LEAST_NAME = 12;

type Point = [number, number, number];

/** How the window looks at the part. Colours are red, green and blue from 0 to 1. */
export interface Look {
  position: Point;
  target: Point;
  up: Point;
  /** From the lower to the upper edge, in degrees. */
  angle: number;
  background: Point;
  /** Of places without a number. */
  missing: Point;
  /** From the lowest number (0) to the highest (1). */
  colours: [number, ...Point][];
}

export interface BlenderSetup {
  blender: string | null;
  blender_problem: string | null;
  nw_blender: string | null;
  nw_blender_problem: string | null;
  /** Whether this NW Blender knows light, lines between elements and a scale below the part. */
  has_light: boolean;
  /** Whether it knows a cut at a coordinate, with a caption and an outline for each step. */
  has_cutaway: boolean;
}

/** Elements whose value lies beyond a limit. */
export interface Beyond {
  field: string;
  reduce: Reduce;
  is_above: boolean;
  limit: number;
}

export type Progress = { stage: "reading" | "drawing"; number: number } | { stage: "starting" };

export interface Drawn {
  /** Files that are saved, also when there was a problem. */
  saved: number;
  /** Name of the last one. */
  file: string;
  problem: string | null;
  /** What the pictures do not show, and why. */
  notes: string[];
}

export interface Asked {
  /** Number of the chosen place. */
  place: number;
  /** The step in it does not count. */
  wanted: Wanted;
  /** Draw the elements beyond two limits in place of the faces. Null for the faces. `about` is a line for every picture. */
  cutaway: { limits: [Beyond, Beyond]; about: string } | null;
  /** Null for the shape before the displacement. */
  shape: Shape | null;
  steps: number[];
  /** Steps in a second of a film; null for pictures. */
  film: number | null;
  /** Null for the range over all steps. */
  colours: [number, number] | null;
  /** Keys of the request of NW Blender about how it looks. */
  look: Record<string, unknown>;
}

export interface BlenderShell {
  setup(): Promise<BlenderSetup>;
  /** These ask with a dialog. */
  chooseBlender(): Promise<BlenderSetup>;
  chooseNwBlender(): Promise<BlenderSetup>;
  filmFile(name: string): Promise<ChosenPlace | null>;
  /** Returns when it is done, stopped or failed. */
  draw(runId: string, version: string, asked: Asked, hear: (progress: Progress) => void): Promise<Drawn>;
  /** Returns when Blender has ended. */
  stop(): Promise<void>;
  openPage(url: string): Promise<void>;
}

/** What is on the screen. */
export interface Scene {
  wanted: Wanted;
  shape: Shape | null;
  /** Set by the user, else null. */
  colours: Range | null;
  look: Look;
  frame: Frame;
  title: string;
  /** How the part is deformed and cut, for a picture that has no field of its own. */
  about: string;
  /** A name for the files. */
  name: string;
}

export interface BlenderOptions {
  shell: BlenderShell;
  pictures: PictureShell;
  runId: string;
  version: string;
  /** Blender draws meshes only. */
  isMesh: boolean;
  scene(isAll: boolean): Scene;
  /** The steps that have all of these fields; without a list, the field on the screen. */
  steps(fields?: string[]): number[];
  /** The numbers that can have a limit. */
  numbers: { field: string; choice: Choice; name: string }[];
}

export function blenderControls(options: BlenderOptions) {
  const { shell } = options;
  let isReady = false;
  let isDrawing = false;
  /** Also while the dialog is open, when there is nothing to stop yet. */
  let isStopped = false;
  let isUsable = false;
  let hasLight = false;
  let hasCutaway = false;

  const root = document.createElement("details");
  root.className = "nw-results__blender";
  root.setAttribute("data-result-blender", "");
  const summary = document.createElement("summary");
  summary.textContent = "Render with Blender";
  const setup = document.createElement("div");
  setup.className = "nw-results__saving";
  setup.setAttribute("data-blender-setup", "");
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-blender-news", "");

  const what = selectOf("Draw", "blender-what", []);
  const pace = numberOf("Steps in a second", "blender-pace", 5, 1, 60, 1);
  const preset = selectOf("Preset", "blender-preset", [["overview", "Overview"], ["custom", "Custom"]]);
  const cutaway = new Option("Cutaway of two limits", "layers");
  const size = selectOf("Size", "blender-size", [["", "as in the window"], ["1920x1080", "1920 × 1080"], ["3840x2160", "3840 × 2160"]]);
  const palette = selectOf("Colours", "blender-palette", [["", "as in the window"], ["standard", "blue to yellow"], ["alternate", "black to white"]]);
  const background = selectOf("Background", "blender-background", [["", "as in the window"], ["white", "white"]]);
  const exposure = numberOf("Brighter by (stops)", "blender-exposure", 0, -8, 8, 0.5);
  // The hue of a colour stays; more light than this makes it hard to compare with the scale.
  const light = selectOf("Light", "blender-light", [["", "none"], ["0.5", "soft"], ["1", "strong"]]);
  const lines = selectOf("Element lines", "blender-lines", [["", "none"], ["1.5", "thin"], ["3", "thick"]]);
  const legend = selectOf("Scale", "blender-legend", [["", "on the picture"], ["below", "below the part"]]);
  const pair = selectOf("Colours", "blender-pair", [["standard", "orange and blue"], ["alternate", "green and purple"]]);
  const limits = ["First number", "Second number"].map((text, n) => ({
    number: selectOf(text, `blender-number-${n}`, options.numbers.map(({ name }, at) => [String(at), name])),
    side: selectOf("Elements", `blender-side-${n}`, [["above", "above"], ["below", "below"]]),
    limit: limitOf(`blender-limit-${n}`),
  }));
  // Two different ones to begin with, where there are two.
  if (options.numbers.length > 1) limits[1]!.number.control.value = "1";
  const start = createButton("Render", { size: "small", onClick: () => void draw() });
  start.setAttribute("data-result-blender-start", "");
  const stop = createButton("Stop", { size: "small", onClick: () => void end() });
  stop.setAttribute("data-result-blender-stop", "");
  const row = document.createElement("div");
  row.className = "nw-results__row";
  row.append(what.label, pace.label, preset.label, pair.label, palette.label, background.label, exposure.label, light.label, lines.label, legend.label, size.label, start, stop);
  const limitRows = limits.map(({ number, side, limit }) => {
    const own = document.createElement("div");
    own.className = "nw-results__row";
    own.append(number.label, side.label, limit.label);
    return own;
  });
  const hint = document.createElement("p");
  hint.className = "nw-field__hint";
  const ofFaces =
    "Blender draws the part as you see it now, with the same numbers, but without the marked place and the outline. " +
    "Light darkens faces that turn away, so compare the hue with the scale, not the brightness. " +
    "All steps get one range of colours. Closing the results stops Blender.";
  const ofLimits =
    "Blender draws the elements beyond each limit as a translucent layer, also those inside of the part, and a white outline " +
    "around those beyond both. An element counts with its raw mean, also where the window shows recovered values. The rest of the " +
    "part is not drawn. A cut goes straight through the elements, and with a deformed shape through the deformed part. " +
    "Gray lines show the edges of the whole part. Closing the results stops Blender.";
  const noCutaway = " A newer NW Blender can also draw a cutaway of two limits.";
  const work = document.createElement("div");
  work.className = "nw-results__saving";
  work.append(row, ...limitRows, hint);
  const body = document.createElement("div");
  body.className = "nw-results__saving";
  body.append(setup, work, news);
  root.append(summary, body);
  for (const { control } of [what, preset, ...limits.map(({ number }) => number)]) control.addEventListener("change", update);
  if (options.isMesh) {
    root.addEventListener("toggle", () => {
      if (root.open && !isUsable && !isDrawing) void look();
    });
  } else {
    setup.textContent = "Blender draws meshes only. This run has a grid of voxels. \"Save picture\" saves its layers.";
  }
  update();

  function update(): void {
    const chosen = what.control.value;
    const names: [string, string][] = [["one", "this step"], ["all", "all steps, as pictures"], ["film", "all steps, as a film"]];
    if (hasCutaway && !cutaway.isConnected) preset.control.add(cutaway);
    else if (!hasCutaway) cutaway.remove();
    const offered = names.slice(0, stepsNow().length > 1 ? 3 : 1);
    what.control.replaceChildren(...offered.map(([value, text]) => new Option(text, value)));
    what.control.value = offered.some(([value]) => value === chosen) ? chosen : "one";
    work.hidden = !isUsable;
    pace.label.hidden = what.control.value !== "film";
    for (const { label } of [palette, background, exposure]) label.hidden = preset.control.value !== "custom";
    for (const { label } of [light, lines, legend]) label.hidden = !hasLight || isCutaway();
    pair.label.hidden = !isCutaway();
    for (const own of limitRows) own.hidden = !isCutaway();
    limits.forEach(({ number, limit }) => {
      const unit = options.numbers[Number(number.control.value)]?.choice.unit;
      limit.name.textContent = unit ? `Limit (${unit})` : "Limit";
    });
    hint.textContent = isCutaway() ? ofLimits : ofFaces + (isUsable && !hasCutaway ? noCutaway : "");
    const ofLimit = limits.flatMap(({ number, side, limit }) => [number, side, limit]);
    for (const { control } of [what, pace, preset, size, palette, background, exposure, light, lines, legend, pair, ...ofLimit]) control.disabled = isDrawing;
    start.disabled = isDrawing || !isReady;
    stop.hidden = !isDrawing;
  }

  function isCutaway(): boolean {
    return preset.control.value === "layers";
  }

  function fieldsOfLimits(): string[] {
    return limits.flatMap(({ number }) => options.numbers[Number(number.control.value)]?.field ?? []);
  }

  function stepsNow(): number[] {
    return options.steps(isCutaway() ? fieldsOfLimits() : undefined);
  }

  function beyond(): [Beyond, Beyond] {
    const all = limits.map(({ number, side, limit }): Beyond => {
      const typed = limit.control.value.trim();
      if (typed === "" || !Number.isFinite(Number(typed))) throw new Error("Type a number for both limits.");
      const { field, choice } = options.numbers[Number(number.control.value)]!;
      return { field, reduce: choice.reduce, is_above: side.control.value === "above", limit: Number(typed) };
    });
    return [all[0]!, all[1]!];
  }

  async function look(): Promise<void> {
    setup.textContent = "Looking for Blender…";
    try {
      // A page that was loaded again has lost sight of its drawing.
      await shell.stop();
      showSetup(await shell.setup());
    } catch (error) {
      setup.textContent = messageOf(error);
    }
  }

  function showSetup(found: BlenderSetup): void {
    isUsable = found.blender !== null && found.nw_blender !== null;
    hasLight = found.has_light;
    hasCutaway = found.has_cutaway;
    const part = (name: string, path: string | null, problem: string | null, page: string, choose: () => Promise<BlenderSetup>): HTMLElement => {
      const line = document.createElement("div");
      line.className = "nw-results__row";
      const text = document.createElement("p");
      text.textContent = problem ?? `${name}: ${path}`;
      const change = createButton(problem ? `Choose ${name}…` : "Change…", {
        size: "small",
        variant: "quiet",
        onClick: () => {
          news.textContent = "";
          choose().then(showSetup, (error: unknown) => (news.textContent = messageOf(error)));
        },
      });
      change.setAttribute("aria-label", problem ? `Choose ${name}` : `Change ${name}`);
      line.append(text, change);
      if (problem) {
        const link = createButton(`Get ${name}`, {
          size: "small",
          variant: "quiet",
          onClick: () => void shell.openPage(page).catch((error: unknown) => (news.textContent = `${messageOf(error)} The address is ${page}`)),
        });
        link.title = page;
        line.append(link);
      }
      return line;
    };
    setup.replaceChildren(
      part("Blender", found.blender, found.blender_problem, BLENDER_PAGE, () => shell.chooseBlender()),
      part("NW Blender", found.nw_blender, found.nw_blender_problem, NW_BLENDER_PAGE, () => shell.chooseNwBlender())
    );
    update();
  }

  async function draw(): Promise<void> {
    if (isDrawing) return;
    isDrawing = true;
    isStopped = false;
    update();
    setup.toggleAttribute("inert", true);
    news.textContent = "";
    let text: string;
    try {
      text = await drawn();
    } catch (error) {
      text = messageOf(error);
    }
    const hadFocus = document.activeElement === stop;
    isDrawing = false;
    setup.toggleAttribute("inert", false);
    update();
    news.textContent = text;
    if (hadFocus) start.focus();
  }

  async function drawn(): Promise<string> {
    const kind = what.control.value;
    // Taken before the dialog, so that it is what the user saw at the click.
    const scene = options.scene(kind !== "one");
    const layers = isCutaway() ? beyond() : null;
    const steps = kind === "one" ? [scene.wanted.step] : stepsNow();
    const film = kind === "film" ? Number(pace.control.value) : null;
    const wanted = layers ? lookOfLayers(scene) : lookOf(scene);
    const name = layers ? ["cutaway", ...new Set(fieldsOfLimits()), ...(kind === "one" ? ["step", steps[0]] : [])].join(" ").replace(/[^A-Za-z0-9-]+/g, "_") : scene.name;
    const ask = { one: options.pictures.file, all: options.pictures.folder, film: shell.filmFile }[kind]!;
    const place = await ask(name);
    if (isStopped) return "Stopped. Nothing was saved.";
    if (!place) return "";
    stop.focus();
    const hear = (progress: Progress): void => {
      if (progress.stage === "starting") news.textContent = "Starting Blender…";
      else news.textContent = `${progress.stage === "reading" ? "Preparing step" : "Blender draws picture"} ${progress.number} of ${steps.length}…`;
    };
    const { colours } = scene;
    const asked = { place: place.id, wanted: scene.wanted, cutaway: layers && { limits: layers, about: scene.about }, shape: scene.shape, steps, film, colours: colours && ([colours.low, colours.high] as [number, number]), look: wanted };
    const { saved, file, problem, notes } = await shell.draw(options.runId, options.version, asked, hear);
    if (kind !== "all") return problem === null ? [`Saved as "${file}".`, ...notes].join(" ") : `${problem} Nothing was saved.`;
    if (problem === null) return [`Saved ${saved} pictures in "${place.name}", ${layers ? "each with the name of its step" : "all with the same range of colours"}.`, ...notes].join(" ");
    return `${problem} ${saved} of ${steps.length} pictures ${saved === 1 ? "is" : "are"} saved in "${place.name}".`;
  }

  function viewOf({ look, frame }: Scene) {
    // A film needs even numbers.
    const own = [frame.width, frame.height].map((pixels) => 2 * Math.round(pixels / 2));
    const [width, height] = (size.control.value ? size.control.value.split("x").map(Number) : own) as [number, number];
    const camera = { position: look.position, target: look.target, up: look.up, view_angle: angleFor(look.angle, frame.width / frame.height, width / height) };
    return { width, height, camera };
  }

  /** The background stays black, because the outline is white. */
  function lookOfLayers(scene: Scene): Record<string, unknown> {
    // Only the custom preset takes other colours. It is the named one apart from that.
    return { preset: "custom", kind: "layers", palette: pair.control.value, ...viewOf(scene) };
  }

  function lookOf(scene: Scene): Record<string, unknown> {
    const { look, title } = scene;
    const isCustom = preset.control.value === "custom";
    const colours = isCustom && palette.control.value ? { palette: palette.control.value } : { colors: look.colours };
    return {
      preset: preset.control.value,
      ...(isCustom ? { kind: "overview", exposure: Number(exposure.control.value) } : {}),
      ...colours,
      ...viewOf(scene),
      background: isCustom && background.control.value ? [1, 1, 1] : look.background,
      missing_color: look.missing,
      title,
      ...(hasLight && light.control.value ? { light: Number(light.control.value) } : {}),
      ...(hasLight && lines.control.value ? { line_width: Number(lines.control.value) } : {}),
      ...(hasLight && legend.control.value ? { legend: legend.control.value } : {}),
    };
  }

  async function end(): Promise<void> {
    isStopped = true;
    news.textContent = "Stopping Blender…";
    await shell.stop().catch((error: unknown) => (news.textContent = messageOf(error)));
  }

  return {
    root,
    /** Whether a picture is on the screen that belongs to the controls. */
    setReady(ready: boolean): void {
      isReady = ready;
      update();
    },
    close(): void {
      if (isDrawing) void end();
    },
  };
}

/** A picture that is less wide than the window sees more above and below, so that nothing is cut off at its sides. */
export function angleFor(angle: number, from: number, to: number): number {
  if (to >= from) return angle;
  const half = Math.tan((angle * Math.PI) / 360) * (from / to);
  return (Math.atan(half) * 360) / Math.PI;
}

/**
 * The title of a picture: `needed` always, then each of `more` that has room. A needed part can have a
 * shorter form for when the name has no room; the last ones are shortened first. Then a long name is cut.
 */
export function titleFrom(name: string, needed: (string | [string, string])[], more: string[]): string {
  // Signs that cannot be printed would be refused.
  const clean = (text: string): string => text.replace(/[\p{C}\p{Z}]+/gu, " ").trim();
  const letters = [...clean(name)];
  const forms = needed.map((part) => (typeof part === "string" ? [part, part] : part).map(clean)).filter(([long]) => long !== "");
  const parts = forms.map(([long]) => long!);
  const roomOf = (): number => MOST_TITLE - parts.reduce((sum, text) => sum + 2 + [...text].length, 0);
  for (let n = parts.length - 1; n >= 0 && roomOf() < Math.min(letters.length, LEAST_NAME); n--) parts[n] = forms[n]![1]!;
  const room = Math.max(1, roomOf());
  parts.unshift(letters.length > room ? `${letters.slice(0, room - 1).join("")}…` : letters.join(""));
  for (const text of more.map(clean)) {
    const longer = [...parts, text].join(", ");
    if (text !== "" && [...longer].length <= MOST_TITLE) parts.push(text);
  }
  return [...parts.join(", ")].slice(0, MOST_TITLE).join("");
}

function labelled<T extends HTMLInputElement | HTMLSelectElement>(text: string, id: string, control: T): { control: T; label: HTMLLabelElement } {
  control.setAttribute("data-result-control", id);
  decorateControl(control);
  const label = document.createElement("label");
  label.append(text, control);
  return { control, label };
}

function selectOf(text: string, id: string, choices: [string, string][]) {
  const select = document.createElement("select");
  for (const [value, name] of choices) select.add(new Option(name, value));
  return labelled(text, id, select);
}

/** Empty until the user types a number. */
function limitOf(id: string) {
  const input = document.createElement("input");
  input.type = "number";
  input.step = "any";
  const name = document.createElement("span");
  const made = labelled("", id, input);
  made.label.prepend(name);
  return { ...made, name };
}

function numberOf(text: string, id: string, value: number, least: number, most: number, step: number) {
  const input = document.createElement("input");
  input.type = "number";
  Object.assign(input, { min: String(least), max: String(most), step: String(step), value: String(value) });
  input.addEventListener("change", () => {
    const typed = input.valueAsNumber;
    const whole = step === 1 ? Math.round(typed) : typed;
    input.value = String(Number.isFinite(whole) ? Math.min(Math.max(whole, least), most) : value);
  });
  return labelled(text, id, input);
}
