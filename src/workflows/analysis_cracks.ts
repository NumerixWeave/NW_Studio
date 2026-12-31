/** The section "Cracks": those of the step on the screen, in a list and in the picture, and all steps. */

import { messageOf } from "../platform/results_folder.ts";
import { readCrackFaces, type Crack, type CrackFaces, type CracksAsked, type CracksFound, type CrackTotals, type Damage, type FollowAsked, type Followed, type Series } from "../platform/run_analysis.ts";
import { createButton, createDataTable, labelledInput, labelledSelect } from "../ui/components.ts";
import { shortNumber } from "../ui/line_chart.ts";
import { details, muchToRead, notesOf, titleOf, type CurveSection } from "./analysis_curves.ts";
import type { AnalysisOptions, Section } from "./analysis_panel.ts";
import { numberIn } from "./analysis_selection.ts";

/** One after the other, then from the start again. */
const COLOURS: readonly (readonly [number, number, number])[] = [[226, 74, 128], [64, 160, 255], [90, 200, 120], [250, 176, 40], [170, 110, 240], [40, 200, 200]];
/** Of the others, when one crack is chosen. */
const OTHERS = [150, 150, 150] as const;
/** Elements along the shortest crack, until the user says otherwise. */
const LEAST = 5;
/** Below this ratio of length and thickness a group is no thin band. A ball or a cube has about 3. */
const THIN = 6;

export interface CrackSection extends Section {
  /** The crack that was picked in the list. */
  chosen(): { asked: CracksAsked; step: number; element: number; name: string } | null;
  /** The picture has cracks of a step, which must follow it. */
  isShown(): boolean;
  close(): void;
}

export function crackSection(options: AnalysisOptions, curves: CurveSection, onChoose: () => void): CrackSection {
  const { shell, runId, overview } = options;
  const { version } = overview;
  const erosion = Object.keys(overview.fields).find((name) => overview.fields[name]!.quantity === "eroded");
  const canErode = erosion !== undefined && !overview.grid;
  /** What was asked last. It stays the same when the picture shows another field. */
  let question: CracksAsked | null = null;
  /** An answer goes with its question, since another one can be asked before it comes. */
  let found: (CracksFound & { asked: CracksAsked }) | null = null;
  let faces: CrackFaces | null = null;
  let followed: (Followed & { asked: CracksAsked }) | null = null;
  /** The numbers that the cracks of the listed step have in all steps, by their lowest element. */
  let names = new Map<number, number>();
  /** The lowest element of the chosen crack in the step that is listed. */
  let chosen: number | null = null;
  /** What was told last about it. */
  let told = "";
  /** What the list shows or will show: the last wish. */
  let wish: { asked: CracksAsked; step: number } | null = null;
  /** One search at a time. Then only the last wish counts. */
  let looking: Promise<void> | null = null;
  /** The list that faces are read for. */
  let reading: CracksFound | null = null;
  let isStopped = false;
  let isWorking = false;
  let isClosed = false;
  let agreed = "";

  const unit = overview.length_unit ? ` (${overview.length_unit})` : "";
  const where = labelledSelect("A crack is where", "crack-where", [
    ...(canErode ? ([["eroded", "elements are eroded"]] as const) : []),
    ["above", "the number on the screen is above"],
    ["below", "the number on the screen is below"],
  ]);
  const limit = labelledInput("Limit", "crack-limit", "number");
  const other = labelledInput("Second limit, to compare", "crack-other", "number");
  const points = labelledSelect("In an element", "crack-points", [["any", "at one point or more"], ["mean", "in the mean of its points"], ["all", "at all points"]]);
  const least = labelledInput("Shortest crack (elements)", "crack-least", "number", String(LEAST));
  const by = labelledSelect("Connected elements share", "crack-by", [["faces", "a face"], ["edges", "an edge or a face"], ["corners", "a corner, an edge or a face"]]);
  const without = labelledSelect("Count the parts without", "crack-without", [["cracks", "cracks and eroded elements"], ["eroded", "eroded elements"]]);
  const span = labelledInput("Speed over (steps)", "crack-window", "number", "5");
  const width = labelledInput(`Width of the front${unit}, if known`, "crack-width", "number");
  const along = labelledSelect("Grows along, if known", "crack-along", [["", "not given"], ...["x", "y", "z"].flatMap((axis, n) => [[`${n}+`, `+${axis}`], [`${n}-`, `-${axis}`]] as [string, string][])]);
  const inPicture = document.createElement("input");
  inPicture.type = "checkbox";
  inPicture.checked = true;
  inPicture.setAttribute("data-result-control", "crack-picture");
  const inPictureLabel = document.createElement("label");
  inPictureLabel.className = "nw-results__check";
  inPictureLabel.append(inPicture, "Show the cracks in the picture");

  const button = (text: string, id: string, onClick: () => void): HTMLButtonElement => {
    const made = createButton(text, { size: "small", onClick });
    made.setAttribute("data-crack", id);
    return made;
  };
  const start = button("Find cracks in this step", "find", () => void findNew());
  const follow = button("Follow them over all steps", "follow", () => void followAll());
  const stop = button("Stop", "stop", stopWork);
  const clear = button("Clear", "clear", clearAll);
  const about = document.createElement("p");
  about.className = "nw-field__hint";
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-crack-news", "");
  const changed = document.createElement("p");
  changed.setAttribute("data-crack-changed", "");
  changed.textContent = 'The settings above are not those of the list below. Press "Find cracks in this step" for them.';
  const summary = document.createElement("p");
  summary.setAttribute("data-crack-summary", "");
  const list = document.createElement("div");
  list.className = "nw-results__saving nw-analysis__result";
  list.hidden = true;

  const rows = [[where.label, limit.label, other.label, points.label], [least.label, by.label, without.label, span.label, along.label, width.label], [start, follow, stop, clear, inPictureLabel]].map((parts) => {
    const row = document.createElement("div");
    row.className = "nw-results__row";
    row.append(...parts);
    return row;
  });
  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", "Cracks");
  const title = document.createElement("h4");
  title.textContent = "Cracks";
  root.append(title, ...rows, about, news, changed, list);
  root.addEventListener("input", paintChanged);
  root.addEventListener("change", paintChanged);
  where.control.addEventListener("change", paintControls);
  let isOtherTyped = false;
  other.control.addEventListener("change", () => (isOtherTyped = true));
  limit.control.addEventListener("change", () => {
    const typed = Number(limit.control.value);
    // A neighbour that can be changed or emptied.
    if (!isOtherTyped) other.control.value = limit.control.value.trim() === "" || typed === 0 ? "" : String(Number((0.9 * typed).toPrecision(6)));
  });
  inPicture.addEventListener("change", draw);
  paintControls();

  function stopWork(): void {
    if (looking) {
      isStopped = true;
      void shell.stopCracks().catch(say);
    }
    if (isWorking) void shell.stop().catch(say);
  }

  /** The numbers below must not be taken for those of the settings above. */
  function paintChanged(): void {
    let isSame = true;
    try {
      isSame = !found || same(asked(), found.asked);
    } catch {
      isSame = false;
    }
    changed.hidden = isSame;
  }

  function say(error: unknown): void {
    if (!isClosed) news.textContent = messageOf(error);
  }

  function paintControls(): void {
    const isEroded = where.control.value === "eroded";
    const shown = options.shown();
    const info = shown && overview.fields[shown.wanted.field]!;
    for (const { label } of [limit, other, without]) label.hidden = isEroded;
    without.label.hidden ||= !canErode;
    points.label.hidden = isEroded || !info || (info.points < 2 && info.at !== "node");
    const ofLimit = shown?.choice.unit ? ` (${shown.choice.unit})` : "";
    limit.name.textContent = `Limit${ofLimit}`;
    other.name.textContent = `Second limit, to compare${ofLimit}`;
    start.disabled = follow.disabled = isWorking || (!isEroded && !shown);
    stop.hidden = !isWorking && !looking;
    clear.disabled = question === null;
    if (isEroded) about.textContent = "Takes the elements that the run has taken out up to a step.";
    else if (!shown) about.textContent = "There is no field on the screen.";
    else {
      const what = [shown.wanted.field, shown.choice.name].filter(Boolean).join(", ");
      about.textContent = `Takes the raw values of the number on the screen: ${what}.${canErode ? " Eroded elements belong to the damage too." : ""}`;
    }
    paintChanged();
  }

  function asked(): CracksAsked {
    const rest = {
      least: wholeIn(least, 1),
      by: by.control.value as CracksAsked["by"],
      without: without.control.value as CracksAsked["without"],
    };
    if (where.control.value === "eroded") return { damage: "eroded", ...rest, without: "cracks" };
    const { field, reduce } = options.shown()!.wanted;
    const damage: Damage = {
      value: {
        field,
        reduce,
        is_above: where.control.value === "above",
        limit: numberIn(limit),
        other: other.control.value.trim() === "" ? null : numberIn(other),
        points: points.control.value as "any",
      },
    };
    return { damage, ...rest };
  }

  async function findNew(): Promise<void> {
    try {
      const next = asked();
      if (!followed || !same(next, followed.asked)) followed = null;
      question = next;
    } catch (error) {
      say(error);
      return;
    }
    wish = null;
    await find();
  }

  /** The cracks of the step on the screen, unless they are there or on the way. */
  async function find(): Promise<void> {
    const now = options.shown()?.wanted.step ?? wish?.step ?? null;
    if (!question || now === null) return;
    if (wish?.step === now && same(wish.asked, question)) return looking ?? undefined;
    isStopped = false;
    wish = { asked: question, step: now };
    news.textContent = `Looking for cracks in step ${now}…`;
    looking ??= look().finally(() => {
      looking = null;
      if (!isClosed) paintControls();
    });
    paintControls();
    await looking;
  }

  /** Search until the last wish is done. */
  async function look(): Promise<void> {
    for (let own = wish; own && !isClosed; own = wish === own ? null : wish) {
      try {
        const next = await shell.cracks(runId, version, own.asked, own.step);
        if (!isClosed && wish === own) take({ ...next, asked: own.asked });
      } catch (error) {
        if (isClosed || !wish || (wish !== own && !isStopped)) continue;
        found = faces = null;
        paintList();
        draw();
        say(error);
        // A stop also ends what still waits.
        if (isStopped) return;
      }
    }
  }

  function take(next: CracksFound & { asked: CracksAsked }): void {
    const [crack, before] = [chosen === null ? undefined : names.get(chosen), found?.step];
    found = next;
    faces = null;
    nameAll();
    // The same crack stays chosen, as far as its name is known.
    if (before !== next.step) chosen = [...names].find(([, name]) => name === crack)?.[0] ?? null;
    news.textContent = "";
    paintList();
    draw();
  }

  /** Names from another question would be wrong. */
  function nameAll(): void {
    const isKnown = found && followed && same(found.asked, followed.asked);
    const own = isKnown ? followed!.names.filter((one) => one.step === found!.step) : [];
    names = new Map(own.map(({ element, crack }) => [element, crack]));
  }

  /** The faces of the cracks in the list. */
  async function readFaces(of: NonNullable<typeof found>): Promise<void> {
    if (reading === of) return;
    reading = of;
    try {
      const bytes = await shell.crackFaces(runId, version, of.asked, of.step);
      if (isClosed || found !== of) return;
      faces = readCrackFaces(bytes);
      draw();
    } catch (error) {
      if (found === of) say(error);
    } finally {
      if (reading === of) reading = null;
    }
  }

  function draw(): void {
    if (inPicture.checked && found && found.totals.cracks > 0 && !faces) {
      void readFaces(found);
      return;
    }
    if (!inPicture.checked || !found || !faces) {
      options.drawInside(null);
      return;
    }
    const row = found.cracks.findIndex(({ element }) => element === chosen);
    // One for each crack first: there can be a million faces.
    const byCrack = Array.from({ length: found.totals.cracks }, (_, crack) => (row >= 0 && crack !== row ? OTHERS : colourOf(crack)));
    const colours = new Uint8Array(3 * faces.crack.length);
    faces.crack.forEach((crack, face) => colours.set(byCrack[crack]!, 3 * face));
    options.drawInside({ places: faces.places, colours, of: { asked: found.asked, step: found.step } });
  }

  /** The number that a crack of the listed step has in all steps. */
  function nameOf(element: number | undefined): number | null {
    return (element === undefined ? undefined : names.get(element)) ?? null;
  }

  function colourOf(row: number): readonly [number, number, number] {
    const name = nameOf(found!.cracks[row]?.element);
    return COLOURS[(name === null ? row : name - 1) % COLOURS.length]!;
  }

  function choose(crack: Crack): void {
    chosen = chosen === crack.element ? null : crack.element;
    paintList();
    draw();
    // The button that was pressed has been made anew.
    list.querySelector<HTMLElement>(`[data-crack-row="${crack.element}"]`)?.focus();
    if (chosen === null) return;
    const name = nameOf(crack.element);
    const series = followed?.cracks.find(([number]) => number === name)?.[1];
    if (series) curves.show(series);
    else news.textContent = followed ? "Only the longest cracks have curves. A longer shortest crack leaves fewer." : 'Its curve needs all steps: "Follow them over all steps".';
  }

  function picked(): ReturnType<CrackSection["chosen"]> {
    const row = found?.cracks.findIndex(({ element }) => element === chosen) ?? -1;
    if (!found || row < 0) return null;
    const element = found.cracks[row]!.element;
    const name = nameOf(element);
    return { asked: found.asked, step: found.step, element, name: name === null ? `No. ${row + 1}` : `Crack ${name}` };
  }

  function paintList(): void {
    paintControls();
    const now = JSON.stringify(picked());
    if (now !== told) {
      told = now;
      onChoose();
    }
    list.hidden = !found;
    list.replaceChildren();
    if (!found) return;
    const { cracks } = found;
    summary.textContent = textOf(found);
    list.append(summary, notesOf(found.list));
    if (cracks.length > 0) {
      const units = found.list.columns.filter(({ name }) => ["length", "length with branches", "area", "volume", "thickness"].includes(name)).map(titleOf);
      const table = createDataTable(
        `Cracks in step ${found.step}`,
        ["crack", "elements", ...units, "length by thickness", "tips", "normal (x, y, z)", "touches"],
        cracks.map((crack) => [
          "",
          String(crack.elements),
          ...[crack.length, crack.with_branches, crack.area, crack.volume, crack.thickness].map(shortNumber),
          ratioOf(crack),
          String(crack.tips.length),
          crack.normal ? crack.normal.map((x) => x.toFixed(2)).join(", ") : "none",
          [crack.touches.join(", ") || "nothing, it is inside", crack.cuts ? "cuts the part" : ""].filter(Boolean).join("; "),
        ])
      );
      table.querySelectorAll("tbody tr").forEach((line, row) => {
        const crack = cracks[row]!;
        const name = nameOf(crack.element);
        const pick = createButton(name === null ? `No. ${row + 1}` : `Crack ${name}`, { size: "small", variant: "quiet", onClick: () => choose(crack) });
        pick.setAttribute("data-crack-row", String(crack.element));
        pick.setAttribute("aria-pressed", String(crack.element === chosen));
        const sign = document.createElement("span");
        sign.className = "nw-analysis__sign";
        sign.style.background = `rgb(${colourOf(row).join(",")})`;
        line.firstElementChild!.append(sign, pick);
      });
      list.append(table);
    }
    if (followed && followed.events.length > 0) {
      const { events } = followed;
      list.append(
        details(`What happens: ${events.length} ${events.length === 1 ? "event" : "events"}`, () => {
          const items = document.createElement("ul");
          for (const event of events) {
            const item = document.createElement("li");
            const go = createButton(`Step ${event.step}`, { size: "small", variant: "quiet", onClick: () => options.goTo(event.step) });
            item.append(go, ` Crack ${event.crack} ${event.text}.`);
            items.append(item);
          }
          return items;
        })
      );
    }
    const { parts } = found;
    list.append(
      details(`Parts that are left: ${found.part_count}`, () => {
        const place = document.createElement("div");
        const line = (values: (number | null)[]): string[] => values.map((value, n) => (parts.columns[n]!.is_place ? String(value) : shortNumber(value)));
        place.append(notesOf(parts), createDataTable(parts.title, parts.columns.map(titleOf), parts.rows.map(({ values }) => line(values))));
        return place;
      })
    );
    const buttons = document.createElement("div");
    buttons.className = "nw-results__row";
    buttons.append(button("Save the cracks as csv", "save", () => void save(found!.list)), button("Save the parts as csv", "save-parts", () => void save(parts)));
    list.append(buttons);
  }

  function textOf({ step: of, totals, others, spread, cracks, list: table, rule, doubts }: CracksFound): string {
    const units = new Map(table.columns.map(({ name, unit: one }) => [name, one]));
    const sized = (x: number | null, name: string): string => `${shortNumber(x)}${units.get(name) ? ` ${units.get(name)}` : ""}`;
    const sum = (all: CrackTotals): string => {
      if (all.cracks === 0) return "no crack";
      const some = [many(all.cracks, "crack")];
      if (all.closed > 0) some.push(`${all.closed} of them closed and without a length`);
      if (all.longest !== null) some.push(`the longest ${sized(all.longest, "length")}`);
      const long = all.length === null ? "" : `${sized(all.length, "length")} with branches and `;
      return `${some.join(", ")}, together ${long}${sized(all.area, "area")}`;
    };
    const parts = [rule, `Step ${of}: ${sum(totals)}.`, ...doubts];
    if (others) parts.push(`With the second limit: ${sum(others)}.`);
    if (spread.spots === 0) parts.push("No spread damage.");
    else {
      const share = spread.share === null ? "" : `, ${shortNumber(100 * spread.share)} % of the part`;
      parts.push(`Spread damage: ${many(spread.spots, "spot")} with ${many(spread.elements, "element")}${spread.volume === null ? "" : `, ${sized(spread.volume, "volume")}`}${share}.`);
    }
    const thick = cracks.filter((crack) => isThick(crack)).length;
    if (thick > 0) parts.push(`${many(thick, "crack")} of these ${thick === 1 ? "is" : "are"} less than ${THIN} times as long as thick, and may be spread damage that is connected.`);
    return parts.join(" ");
  }

  async function followAll(): Promise<void> {
    if (isWorking) return;
    let isAsking = false;
    try {
      const own = asked();
      const grows = along.control.value;
      const wanted: FollowAsked = {
        ...own,
        window: wholeIn(span, 2),
        width: width.control.value.trim() === "" ? null : numberIn(width),
        along: grows === "" ? null : { axis: Number(grows[0]), is_high: grows[1] === "+" },
      };
      isWorking = true;
      paintControls();
      const field = own.damage === "eroded" ? erosion! : own.damage.value.field;
      const reduce = own.damage === "eroded" ? { component: 0 } : own.damage.value.reduce;
      const size = await shell.size(runId, version, { field, reduce, over: "mean", recovered: false, of: "whole", limit: null });
      const key = JSON.stringify(wanted);
      const much = muchToRead(size, overview.steps.length);
      if (much && agreed !== key) {
        agreed = key;
        isAsking = true;
        news.textContent = much;
        return;
      }
      if (isClosed) return;
      news.textContent = "Finding out which elements touch…";
      let steps = 0;
      let done = 0;
      const next = await shell.followCracks(runId, version, wanted, (progress) => {
        if (isClosed) return;
        if (progress.stage === "start") steps = progress.steps;
        else news.textContent = `Step ${++done} of ${steps}…`;
      });
      if (isClosed) return;
      // Only now, so that the list keeps its question when this was stopped or has failed.
      followed = { ...next, asked: own };
      question = own;
      curves.show(next.all);
      if (next.cracks[0]) curves.show(next.cracks[0][1]);
      news.textContent = "";
      await find();
      if (isClosed) return;
      nameAll();
      paintList();
      draw();
      const [had, all] = [next.all.rows.length, overview.steps.length];
      const what = `${many(next.cracks.length, "crack")} with curves, which are in "Curves over time".`;
      const end = had < all ? `Stopped after ${had} of ${all} steps. The curves end there: ${what}` : `Done: ${what}`;
      // The search of the step can have failed, which has to stay readable.
      news.textContent = [end, news.textContent].filter(Boolean).join(" ");
    } catch (error) {
      say(error);
    } finally {
      isWorking = false;
      if (!isClosed) {
        paintControls();
        follow.textContent = isAsking ? "Read it" : "Follow them over all steps";
      }
    }
  }

  function clearAll(): void {
    if (looking) void shell.stopCracks().catch(say);
    question = found = faces = followed = null;
    chosen = wish = null;
    names = new Map();
    news.textContent = "";
    paintList();
    draw();
  }

  async function save(series: Series): Promise<void> {
    try {
      const place = await shell.tableFile(series.title.replace(/[^A-Za-z0-9-]+/g, "_"));
      if (place && !isClosed) news.textContent = `Saved as "${await shell.save(place.id, series)}".`;
    } catch (error) {
      say(error);
    }
  }

  return {
    root,
    chosen: picked,
    isShown: () => question !== null,
    refresh(): void {
      paintControls();
      void find();
    },
    close(): void {
      isClosed = true;
      if (looking) void shell.stopCracks().catch((error: unknown) => console.warn("[analysis] the search was not stopped:", error));
      if (isWorking) void shell.stop().catch((error: unknown) => console.warn("[analysis] the work was not stopped:", error));
    },
  };
}

function same(one: CracksAsked, other: CracksAsked): boolean {
  return JSON.stringify(one) === JSON.stringify(other);
}

function many(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

function wholeIn(input: ReturnType<typeof labelledInput>, lowest: number): number {
  const typed = numberIn(input);
  if (!Number.isInteger(typed) || typed < lowest) throw new Error(`"${input.name.textContent}" needs a whole number from ${lowest} on.`);
  return typed;
}

function isThick({ length, thickness }: Crack): boolean {
  return thickness !== null && length !== null && length < THIN * thickness;
}

function ratioOf(crack: Crack): string {
  if (crack.thickness === null || crack.length === null) return "no number";
  return `${shortNumber(crack.length / crack.thickness)}${isThick(crack) ? ", not thin" : ""}`;
}
