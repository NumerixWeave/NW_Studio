/** The section "Curves over time": values over all steps, in charts and tables. */

import { messageOf } from "../platform/results_folder.ts";
import type { Column, Compared, CurveAsked, Row, Series, Status } from "../platform/run_analysis.ts";
import { createButton, createDataTable, labelledInput, labelledSelect } from "../ui/components.ts";
import { lineChart, shortNumber, SLOTS, type ChartCurve } from "../ui/line_chart.ts";
import type { AnalysisOptions, Section } from "./analysis_panel.ts";
import type { SelectionSection } from "./analysis_selection.ts";

/** Below this nobody has to be asked before the work begins. */
const MUCH = 2e9;

/** What the user is asked before many bytes are read; null when it is not much. */
export function muchToRead(size: number, steps: number): string | null {
  return size > MUCH ? `This reads about ${(size / 1e9).toPrecision(2)} GB from ${steps} steps, which can take minutes. Studio can be used meanwhile.` : null;
}

/** Between two drawings while the steps come in, in milliseconds. */
const PAUSE = 250;
/** The words that csv files have too. */
export const STATUS: Record<Status, string> = {
  checked: "checked",
  balanced: "balanced",
  computed: "computed, not checked",
  from_file: "from a file",
  estimate: "estimate",
  trial: "trial",
  unchecked: "could not be checked",
  not_balanced: "not balanced",
};

/** A table on the page, and which of its columns are drawn. */
interface Result {
  /** Stays the same when others come and go. */
  id: number;
  /** Its title is on the page once. */
  series: Series;
  /** The table as it came. */
  source: Series;
  isFile: boolean;
  /** Said when curves found no free place in their chart, otherwise empty. */
  left: string;
  /** The colour of each column that is drawn. */
  drawn: Map<number, number>;
  root: HTMLElement;
}

export interface CurveSection extends Section {
  /** Put a table of another analysis among the curves, once. Returns its title there, and what is not drawn. */
  show(series: Series): { title: string; left: string };
  /** The tables from which another analysis can take columns: those over steps, and files. */
  tables(): { id: number; series: Series }[];
  /** Hear when tables come or go. */
  listen(onChange: () => void): void;
  close(): void;
}

export function curveSection(options: AnalysisOptions, selection: SelectionSection): CurveSection {
  const { shell, runId, overview } = options;
  const results: Result[] = [];
  const listeners: (() => void)[] = [];
  /** How many tables had each title, also those that are gone. */
  const titles = new Map<string, number>();
  let lastId = 0;
  let charts: ReturnType<typeof lineChart>[] = [];
  let isWorking = false;
  let isClosed = false;
  /** The user has pressed "Stop" since the work began. */
  let isStopped = false;
  /** What the user was asked about, because it reads much. */
  let agreed = "";

  const of = labelledSelect("Curve of", "curve-of", [["place", "the marked place"], ["selection", "the selection"], ["whole", "the whole part"]]);
  const limit = labelledInput("", "curve-limit", "number");
  const start = createButton("Compute", { size: "small", onClick: () => void compute() });
  start.setAttribute("data-curve", "start");
  const stop = createButton("Stop", { size: "small", onClick: halt });
  stop.setAttribute("data-curve", "stop");
  const load = createButton("Load measured curves…", { size: "small", variant: "quiet", onClick: () => void loadFile() });
  load.setAttribute("data-curve", "load");
  const row = document.createElement("div");
  row.className = "nw-results__row";
  row.append(of.label, limit.label, start, stop, load);
  const about = document.createElement("p");
  about.className = "nw-field__hint";
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-curve-news", "");

  const up = labelledSelect("Draw", "against-up", []);
  const across = labelledSelect("against", "against-across", []);
  const against = createButton("Draw", { size: "small", onClick: () => void drawAgainst() });
  against.setAttribute("data-curve", "against");
  const pair = document.createElement("div");
  pair.className = "nw-results__row";
  pair.append(up.label, across.label, against);
  const chartPlace = document.createElement("div");
  chartPlace.className = "nw-results__saving";
  const list = document.createElement("div");
  list.className = "nw-results__saving";

  const root = document.createElement("section");
  root.className = "nw-results__saving";
  root.setAttribute("aria-label", "Curves over time");
  const title = document.createElement("h4");
  title.textContent = "Curves over time";
  root.append(title, row, about, news, chartPlace, pair, list);
  of.control.addEventListener("change", refresh);
  paint();

  function say(error: unknown): void {
    if (!isClosed) news.textContent = messageOf(error);
  }

  function halt(): void {
    isStopped = true;
    void shell.stop().catch(say);
  }

  /** The question for the shell, or why there is none yet. */
  function asked(): CurveAsked | string {
    const shown = options.shown();
    if (!shown) return "There is no field on the screen.";
    const { field, reduce, over, recovered } = shown.wanted;
    const typed = limit.control.value.trim() === "" ? null : Number(limit.control.value);
    const ask = { field, reduce, over, recovered, limit: typed };
    if (of.control.value === "place") {
      return shown.place ? { ...ask, limit: null, of: { place: shown.place } } : "Click a place in the picture, or type its number below it.";
    }
    // Recovered values are there at the nodes of the picture only.
    const raw = { ...ask, recovered: false };
    if (of.control.value === "whole") return { ...raw, of: "whole" };
    const now = selection.now();
    return now ? { ...raw, of: { selection: now } } : "Select something above.";
  }

  function refresh(): void {
    const shown = options.shown();
    const question = asked();
    const isPlace = of.control.value === "place";
    limit.label.hidden = isPlace;
    limit.name.textContent = `Share of volume above${shown?.choice.unit ? ` (${shown.choice.unit})` : ""}`;
    start.disabled = isWorking || typeof question === "string";
    if (typeof question === "string") about.textContent = question;
    else {
      const over = question.over === "mean" ? "" : `${question.over} at a point`;
      const what = [question.field, shown!.choice.name, question.recovered ? "recovered (SPR)" : over].filter(Boolean).join(", ");
      about.textContent = `Takes the number on the screen: ${what}.${!isPlace && shown!.wanted.recovered ? " Of many places the raw values count, not the recovered ones." : ""}`;
    }
    for (const chart of charts) chart.choose(shown?.wanted.step ?? null);
  }

  function paint(): void {
    stop.hidden = !isWorking;
    load.disabled = against.disabled = isWorking;
    start.textContent = "Compute";
    const curves = results.flatMap(({ series }, n) =>
      series.rows.some(({ step }) => step !== null) && series.across === null ? series.columns.flatMap((column, c) => (column.is_place ? [] : [[`${n} ${c}`, `${column.name}, ${series.title}`] as const])) : []
    );
    pair.hidden = curves.length < 2;
    for (const { control } of [up, across]) {
      const before = control.value;
      control.replaceChildren(...curves.map(([value, text]) => new Option(text, value)));
      if (curves.some(([value]) => value === before)) control.value = before;
    }
    list.replaceChildren(...results.map((result) => result.root));
    draw();
    refresh();
    for (const listener of listeners) listener();
  }

  /** What stands along the horizontal axis of a table. */
  function acrossOf(series: Series): string {
    if (series.across !== null) return titleOf(series.columns[series.across]!);
    // A file has no steps, so a row without a time has no place.
    return series.rows.every(({ step, time }) => step === null || time !== null) ? series.time_name : "step";
  }

  /** Curves with the same key are in one chart. A construction, as that of JIc, says nothing beside another. */
  function chartOf({ id, series }: Pick<Result, "id" | "series">, n: number): string {
    return JSON.stringify([acrossOf(series), series.columns[n]!.unit, series.singles.length > 0 ? id : null]);
  }

  /** One chart for each unit and each horizontal axis, because two scales in one chart mislead. */
  function draw(draft: Result | null = null): void {
    const groups = new Map<string, { across: string; up: string; isFree: boolean; curves: (ChartCurve & { of: string })[] }>();
    for (const { id, series, drawn } of draft ? [...results, draft] : results) {
      const base = series.across === null ? null : series.columns[series.across]!;
      const across = acrossOf(series);
      const hasTimes = across !== "step";
      for (const [n, slot] of drawn) {
        const column = series.columns[n]!;
        const key = chartOf({ id, series }, n);
        const group = groups.get(key) ?? { across, up: column.unit === null ? "unit not named" : column.unit || "number without a unit", isFree: base !== null, curves: [] };
        const points = series.rows.flatMap(({ step, time, values }) => {
          const x = base ? values[series.across!]! : hasTimes ? time : step;
          return x === null ? [] : [{ x, y: values[n]!, key: step }];
        });
        group.curves.push({ name: withDoubt(column.name, column.status ?? series.status), of: series.title, slot, isDots: column.is_dots, points });
        groups.set(key, group);
      }
    }
    charts = [...groups.values()].map((group) => {
      const titles = [...new Set(group.curves.map(({ of }) => of))];
      // One title for all curves need not stand beside each.
      const curves = group.curves.map((curve) => (titles.length === 1 ? curve : { ...curve, name: `${curve.name}, ${curve.of}` }));
      const names = titles.length === 1 ? `${curves.map(({ name }) => name).join(" and ")}: ${titles[0]}` : `${curves.length} curves over ${group.across}`;
      return lineChart({ ...group, curves, title: names, keyName: "step", chosen: options.shown()?.wanted.step ?? null, onChoose: options.goTo });
    });
    chartPlace.replaceChildren(...charts.map((chart) => chart.root));
  }

  /** The first colour that no other curve of a chart has, or of all charts. No curve changes its own. */
  function freeSlot(chart: string | null): number {
    const taken = new Set(results.flatMap((result) => [...result.drawn].flatMap(([n, slot]) => (chart === null || chartOf(result, n) === chart ? [slot] : []))));
    for (let slot = 0; slot < SLOTS; slot++) if (!taken.has(slot)) return slot;
    return -1;
  }

  /** Tables of the same front or crack with other inputs have the same title, so later ones get a number. */
  function numbered(title: string): string {
    let number = titles.get(title) ?? 0;
    let own: string;
    do own = ++number === 1 ? title : `${title} (${number})`;
    while (number > 1 && titles.has(own));
    titles.set(title, number);
    if (own !== title) titles.set(own, 1);
    return own;
  }

  function add(source: Series, isFile = false): Result {
    const series = { ...source, title: numbered(source.title) };
    const result: Result = { id: ++lastId, isFile, series, source, left: "", drawn: new Map(), root: document.createElement("article") };
    results.push(result);
    const drawable = series.columns.flatMap(({ is_place }, n) => (is_place || n === series.across ? [] : [n]));
    const isMarked = series.columns.some(({ is_drawn }) => is_drawn);
    let count = 0;
    for (const n of drawable) {
      const { is_drawn, name } = series.columns[n]!;
      const isWanted = isMarked ? is_drawn : n === drawable[0] || name === "greatest";
      const slot = isWanted ? freeSlot(chartOf(result, n)) : -1;
      if (slot >= 0) result.drawn.set(n, slot);
      else if (isWanted) count++;
    }
    if (count > 0) result.left = ` ${count === 1 ? "1 curve is" : `${count} curves are`} not drawn: a chart holds at most ${SLOTS}. Take others out of it first.`;
    fill(result, drawable);
    return result;
  }

  function fill(result: Result, drawable: number[]): void {
    const { series, drawn, root: place } = result;
    place.className = "nw-analysis__result";
    const name = document.createElement("h5");
    name.textContent = series.title;
    const notes = notesOf(series);
    const boxes = document.createElement("div");
    boxes.className = "nw-results__row";
    for (const n of drawable) {
      const box = document.createElement("input");
      box.type = "checkbox";
      box.checked = drawn.has(n);
      box.addEventListener("change", () => {
        const slot = freeSlot(chartOf(result, n));
        if (!box.checked) drawn.delete(n);
        else if (slot >= 0) drawn.set(n, slot);
        else {
          box.checked = false;
          news.textContent = `At most ${SLOTS} curves are drawn in one chart.`;
        }
        draw();
      });
      const label = document.createElement("label");
      label.className = "nw-results__check";
      label.append(box, withStatus(titleOf(series.columns[n]!), series.columns[n]!, series));
      boxes.append(label);
    }
    const ends = document.createElement("p");
    ends.setAttribute("data-curve-ends", "");
    // The ends of a construction say nothing.
    if (series.singles.length === 0) ends.textContent = drawable.filter((n) => drawable.length < 3 || series.columns[n]!.name !== "sum").flatMap((n) => endsOf(series, n)).join(" ");
    if (ends.textContent) ends.prepend("Over all steps: ");
    const table = details("Table", () => {
      const isRun = series.rows.some(({ step }) => step !== null);
      const line = ({ step, time, values }: Row): string[] => [...(isRun ? [step === null ? "" : String(step)] : []), shortNumber(time), ...values.map((value, n) => (series.columns[n]!.is_place && value !== null ? String(value) : shortNumber(value)))];
      return createDataTable(withDoubt(series.title, series.status), [...(isRun ? ["step"] : []), series.time_name, ...series.columns.map((column) => withStatus(titleOf(column), column, series))], series.rows.map(line));
    });
    table.setAttribute("data-curve-table", "");
    const save = createButton("Save as csv", { size: "small", onClick: () => void saveTable(series) });
    save.setAttribute("data-curve", "save");
    const remove = createButton("Remove", {
      size: "small",
      variant: "quiet",
      onClick: () => {
        results.splice(results.indexOf(result), 1);
        paint();
      },
    });
    remove.setAttribute("data-curve", "remove");
    const buttons = document.createElement("div");
    buttons.className = "nw-results__row";
    buttons.append(save, remove);
    place.append(name, ...singlesOf(series), ...reasonsOf(series), ...checksOf(series), ...comparedOf(series), notes, ends, boxes, table, buttons);
  }

  async function compute(): Promise<void> {
    const question = asked();
    if (isWorking || typeof question === "string") return;
    isWorking = true;
    isStopped = false;
    paint();
    news.textContent = "Reading…";
    let isAsking = false;
    try {
      const size = await shell.size(runId, overview.version, question);
      if (isClosed) return;
      if (isStopped) {
        news.textContent = "Stopped.";
        return;
      }
      const key = JSON.stringify(question);
      const much = muchToRead(size, overview.steps.length);
      if (much && agreed !== key) {
        agreed = key;
        isAsking = true;
        news.textContent = much;
        return;
      }
      const slot = freeSlot(null);
      let draft: Result | null = null;
      let steps = 0;
      let last = 0;
      const series = await shell.curve(runId, overview.version, question, (progress) => {
        if (isClosed) return;
        if (progress.stage === "start") {
          steps = progress.steps;
          const empty: Series = { title: "in work", status: "estimate", notes: [], reasons: [], singles: [], checks: [], compared: [], across: null, time_name: "time", columns: progress.columns, rows: [] };
          draft = { id: 0, isFile: false, series: empty, source: empty, left: "", drawn: new Map(slot >= 0 ? [[0, slot]] : []), root };
          return;
        }
        if (!draft) return;
        draft.series.rows.push(progress.row);
        news.textContent = `Step ${draft.series.rows.length} of ${steps}…`;
        if (performance.now() - last > PAUSE) {
          draw(draft);
          last = performance.now();
        }
      });
      if (isClosed) return;
      const result = add(series);
      news.textContent = `Done: ${result.series.title}.${result.left}`;
    } catch (error) {
      say(error);
    } finally {
      const hadFocus = document.activeElement === stop;
      isWorking = false;
      if (!isClosed) {
        paint();
        if (isAsking) start.textContent = "Read it";
        if (hadFocus) start.focus();
      }
    }
  }

  async function drawAgainst(): Promise<void> {
    const [y, x] = [up, across].map(({ control }) => control.value.split(" ").map(Number)) as [[number, number], [number, number]];
    try {
      const result = add(await shell.against(results[y[0]]!.series, y[1], results[x[0]]!.series, x[1]));
      news.textContent = result.left.trim();
      paint();
    } catch (error) {
      say(error);
    }
  }

  async function loadFile(): Promise<void> {
    try {
      const series = await shell.load();
      if (!series || isClosed) return;
      news.textContent = add(series, true).left.trim();
      paint();
    } catch (error) {
      say(error);
    }
  }

  async function saveTable(series: Series): Promise<void> {
    try {
      const place = await shell.tableFile(series.title.replace(/[^A-Za-z0-9-]+/g, "_"));
      if (place && !isClosed) news.textContent = `Saved as "${await shell.save(place.id, series)}".`;
    } catch (error) {
      say(error);
    }
  }

  return {
    root,
    refresh,
    show(series) {
      const known = results.find(({ source }) => source === series);
      const result = known ?? add(series);
      if (!known) paint();
      return { title: result.series.title, left: known ? "" : result.left };
    },
    tables: () => results.filter(({ series, isFile }) => isFile || (series.singles.length === 0 && series.rows.some(({ step }) => step !== null))),
    listen: (listener) => void listeners.push(listener),
    close(): void {
      isClosed = true;
      if (isWorking) void shell.stop().catch((error: unknown) => console.warn("[analysis] the work was not stopped:", error));
    },
  };
}

export function titleOf({ name, unit }: Column): string {
  return unit ? `${name} (${unit})` : name;
}

/** The least and the greatest value of all steps, and when. */
function endsOf(series: Series, n: number): string[] {
  const { name, unit, ends } = series.columns[n]!;
  if (!ends) return [];
  const at = (row: Row): string => {
    const when = [row.step === null ? "" : `step ${row.step}`, row.time === null ? "" : `${series.time_name} ${shortNumber(row.time)}`].filter(Boolean).join(", ");
    return `${shortNumber(row.values[n]!)}${unit ? ` ${unit}` : ""}${when ? ` at ${when}` : ""}`;
  };
  const [least, most] = ends.map((row) => at(series.rows[row]!));
  return [`${withStatus(name, series.columns[n]!, series)} from ${least} to ${most}.`];
}

/** A column that is better or worse than its table says so itself. */
function withStatus(text: string, { status }: Column, series: Series): string {
  return status && status !== series.status ? `${text} [${STATUS[status]}]` : text;
}

/** Numbers that can be wrong are never drawn or listed without a word about it. */
function withDoubt(text: string, status: Status): string {
  return status === "not_balanced" || status === "unchecked" || status === "trial" ? `${text} [${STATUS[status]}]` : text;
}

/** The numbers of the whole table, each with its status. */
function singlesOf({ singles, status }: Series): HTMLElement[] {
  if (singles.length === 0) return [];
  const text = document.createElement("p");
  text.setAttribute("data-curve-singles", "");
  const line = singles.map(({ name, unit, value }) => (value === null ? `no ${name}` : `${name} ${shortNumber(value)} ${unit}`)).join("; ");
  const strong = document.createElement("strong");
  strong.textContent = `${line} [${STATUS[status]}]`;
  text.append(strong);
  return [text];
}

/** The checks that fail, and all of them behind a click. */
function checksOf({ checks }: Series): HTMLElement[] {
  if (checks.length === 0) return [];
  const failed = checks.filter(({ holds }) => !holds);
  const list = document.createElement("ul");
  list.setAttribute("data-curve-failed", "");
  list.hidden = failed.length === 0;
  list.append(
    ...failed.map(({ rule, text }) => {
      const item = document.createElement("li");
      item.textContent = `Fails: ${text} (${rule})`;
      return item;
    })
  );
  const all = details(`Checks: ${checks.length - failed.length} of ${checks.length} hold`, () => createDataTable("Checks", ["holds", "what is asked for, and what there is", "rule"], checks.map(({ rule, holds, text }) => [holds ? "yes" : "no", text, rule])));
  all.setAttribute("data-curve-checks", "");
  return [list, all];
}

/** How far the numbers are from those of the solver, and each of them behind a click. */
function comparedOf({ compared }: Series): HTMLElement[] {
  if (compared.length === 0) return [];
  const words = ({ part }: Compared): string => (part === null ? "not known" : part === 0 ? "none" : `${shortNumber(100 * part)} %`);
  const same = compared.filter((one) => one.is_same);
  const far = same.length === 0 ? null : same.reduce((a, b) => ((b.part ?? Infinity) > (a.part ?? Infinity) ? b : a));
  const names = ["what", "step", "Studio", "solver", "greatest difference", "in step", "why"];
  const lines = compared.map((one) => [one.unit ? `${one.name} (${one.unit})` : one.name, String(one.step), shortNumber(one.own), shortNumber(one.solver), one.is_same ? words(one) : `not the same number: ${words(one)}`, String(one.part_step), one.why]);
  const all = details(far ? `Beside the solver: greatest difference ${words(far)} (${far.name})` : "Beside the solver", () => createDataTable("Beside the solver", names, lines));
  all.setAttribute("data-curve-compared", "");
  return [all];
}

/** The status in a sentence that is seen without a click, and why. */
function reasonsOf({ status, reasons }: Series): HTMLElement[] {
  if (reasons.length === 0) return [];
  const text = document.createElement("p");
  text.className = `nw-analysis__status nw-analysis__status--${status}`;
  text.setAttribute("data-curve-reasons", status);
  const word = document.createElement("strong");
  word.textContent = `${STATUS[status][0]!.toUpperCase()}${STATUS[status].slice(1)}.`;
  text.append(word, ` ${reasons.join(" ")}`);
  return [text];
}

/** A table of places, whose rows are no steps. Empty without a row. */
export function listOf({ title, columns, rows }: Series): HTMLElement[] {
  if (rows.length === 0) return [];
  const line = ({ values }: Row): string[] => values.map((value, n) => (columns[n]!.is_place && value !== null ? String(value) : shortNumber(value)));
  return [createDataTable(title, columns.map(titleOf), rows.map(line))];
}

/** The status of a table, and what one has to know about its numbers. */
export function notesOf(series: Series): HTMLElement {
  const notes = details(`Status: ${STATUS[series.status]}`, () => {
    const items = document.createElement("ul");
    for (const text of series.notes) {
      const item = document.createElement("li");
      item.textContent = text;
      items.append(item);
    }
    return items;
  });
  notes.setAttribute("data-curve-status", series.status);
  return notes;
}

/** Made when it is opened, because a table can be long. */
export function details(text: string, content: () => HTMLElement): HTMLDetailsElement {
  const root = document.createElement("details");
  const summary = document.createElement("summary");
  summary.textContent = text;
  root.append(summary);
  root.addEventListener("toggle", () => {
    if (root.open && root.children.length === 1) root.append(content());
  });
  return root;
}
