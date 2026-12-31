/** A small chart of curves, as SVG. A click or the arrow keys choose one of its places. */

const NS = "http://www.w3.org/2000/svg";
const WIDTH = 720;
const HEIGHT = 300;
const EDGE = { left: 76, right: 16, top: 12, bottom: 46 };
/** Colours of the page's style; the dashes tell curves apart without them. */
export const SLOTS = 6;
const DASHES = ["", "8 4", "2 4", "10 3 2 3", "14 4", "5 2"];

export interface ChartPoint {
  x: number;
  /** Null leaves a gap. */
  y: number | null;
  /** What a click on it chooses. */
  key: number | null;
}

export interface ChartCurve {
  name: string;
  /** Its colour and dashes, which stay when other curves come and go. */
  slot: number;
  /** Single dots in place of a line. */
  isDots?: boolean;
  points: ChartPoint[];
}

export interface ChartOptions {
  title: string;
  /** With the unit. */
  across: string;
  up: string;
  curves: ChartCurve[];
  /** Curves may turn back along the horizontal axis, so the nearest point counts and not the nearest x. */
  isFree?: boolean;
  /** What the keys are, as "step". */
  keyName: string;
  chosen: number | null;
  onChoose(key: number): void;
}

/** Round numbers from one end to the other, about `count` of them. */
export function ticks(low: number, high: number, count = 5): number[] {
  const rough = (high - low) / count;
  if (!(rough > 0) || !Number.isFinite(rough)) return [low];
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((n) => n * power).find((one) => one >= rough * 0.999)!;
  const all: number[] = [];
  for (let n = Math.ceil(low / step - 1e-9); n * step <= high + 1e-9 * step; n++) all.push(n === 0 ? 0 : n * step);
  return all;
}

export function shortNumber(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return "no number";
  return String(Number(value.toPrecision(5)));
}

/** A little room when all numbers are one. */
function endsOf(numbers: number[]): [number, number] {
  let [low, high] = [Infinity, -Infinity];
  for (const x of numbers) [low, high] = [Math.min(low, x), Math.max(high, x)];
  if (low < high) return [low, high];
  const room = Math.abs(low) * 0.1 || 1;
  return [low - room, high + room];
}

export function lineChart(options: ChartOptions) {
  const { curves } = options;
  const root = document.createElement("figure");
  root.className = "nw-chart";
  const caption = document.createElement("figcaption");
  caption.textContent = options.title;
  const readout = document.createElement("p");
  readout.className = "nw-chart__readout";
  root.append(caption, readout);
  const all = curves.flatMap(({ points }) => points).filter((point): point is ChartPoint & { y: number } => point.y !== null);
  if (all.length === 0) {
    readout.textContent = "There are no numbers to draw.";
    return { root, choose: (_key: number | null): void => {} };
  }

  const [left, right] = endsOf(all.map(({ x }) => x));
  const [lowest, highest] = endsOf(all.map(({ y }) => y));
  const placeX = (x: number): number => EDGE.left + ((x - left) / (right - left)) * (WIDTH - EDGE.left - EDGE.right);
  const placeY = (y: number): number => HEIGHT - EDGE.bottom - ((y - lowest) / (highest - lowest)) * (HEIGHT - EDGE.top - EDGE.bottom);

  const svg = make("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, class: "nw-chart__plot" });
  for (const y of ticks(lowest, highest)) {
    svg.append(make("line", { x1: EDGE.left, x2: WIDTH - EDGE.right, y1: placeY(y), y2: placeY(y), class: "nw-chart__grid" }), label(shortNumber(y), EDGE.left - 8, placeY(y) + 4, "end"));
  }
  for (const x of ticks(left, right, 7)) svg.append(label(shortNumber(x), placeX(x), HEIGHT - EDGE.bottom + 18, "middle"));
  svg.append(make("line", { x1: EDGE.left, x2: WIDTH - EDGE.right, y1: HEIGHT - EDGE.bottom, y2: HEIGHT - EDGE.bottom, class: "nw-chart__axis" }));
  svg.append(label(options.across, (EDGE.left + WIDTH - EDGE.right) / 2, HEIGHT - 8, "middle"));
  const up = label(options.up, 0, 0, "middle");
  up.setAttribute("transform", `translate(14 ${(EDGE.top + HEIGHT - EDGE.bottom) / 2}) rotate(-90)`);
  svg.append(up);

  const now = make("line", { y1: EDGE.top, y2: HEIGHT - EDGE.bottom, class: "nw-chart__now" });
  const dots = make("g", {});
  svg.append(now);
  for (const { slot, points, isDots } of curves) {
    if (isDots) {
      for (const { x, y } of points) if (y !== null) svg.append(dotAt(slot, placeX(x), placeY(y)));
      continue;
    }
    svg.append(make("path", { d: pathOf(points, placeX, placeY), class: `nw-chart__curve nw-chart__curve--${(slot % SLOTS) + 1}`, "stroke-dasharray": DASHES[slot % SLOTS]! }));
  }
  svg.append(dots);

  if (curves.length > 1) root.append(legendOf(curves));
  root.insertBefore(svg, readout);

  /** The places that can be chosen, from left to right or in the order of the steps. */
  const keys = [...new Set(all.map(({ key }) => key).filter((key) => key !== null))].sort((a, b) => a - b);
  let chosen = options.chosen;

  /** The value of each curve at a place, in the text and as dots. */
  function show(isAt: (point: ChartPoint) => boolean): void {
    // Curves that turn back can have rows of their own, which say nothing of the others.
    const isShown = (point: ChartPoint): boolean => isAt(point) && !(options.isFree && point.y === null);
    const found = curves.flatMap((curve) => curve.points.filter(isShown).slice(0, 1).map((point) => ({ curve, point })));
    dots.replaceChildren();
    now.setAttribute("visibility", found.length > 0 ? "visible" : "hidden");
    if (found.length === 0) {
      readout.textContent = "";
      return;
    }
    const { x, key } = found[0]!.point;
    now.setAttribute("x1", String(placeX(x)));
    now.setAttribute("x2", String(placeX(x)));
    for (const { curve, point } of found) {
      if (point.y !== null) dots.append(make("circle", { cx: placeX(point.x), cy: placeY(point.y), r: 4.5, class: `nw-chart__dot nw-chart__dot--${(curve.slot % SLOTS) + 1}` }));
    }
    const where = `${key === null ? "" : `${options.keyName} ${key}, `}${options.across} ${shortNumber(x)}`;
    readout.textContent = `${where}: ${found.map(({ curve, point }) => `${curve.name} ${shortNumber(point.y)}`).join("; ")}`;
    svg.setAttribute("aria-valuetext", readout.textContent);
    if (key !== null) svg.setAttribute("aria-valuenow", String(keys.indexOf(key)));
  }

  function choose(key: number | null): void {
    chosen = key;
    show((point) => key !== null && point.key === key);
  }

  function nearest(event: MouseEvent): ChartPoint {
    const box = svg.getBoundingClientRect();
    const x = ((event.clientX - box.left) / (box.width || 1)) * WIDTH;
    const y = ((event.clientY - box.top) / (box.height || 1)) * HEIGHT;
    const far = (point: ChartPoint & { y: number }): number => Math.hypot(placeX(point.x) - x, options.isFree ? placeY(point.y) - y : 0);
    let best = all[0]!;
    let least = Infinity;
    for (const point of all) {
      const way = far(point);
      if (way < least) [best, least] = [point, way];
    }
    return best;
  }

  svg.addEventListener("pointermove", (event) => {
    const near = nearest(event as MouseEvent);
    show((point) => (near.key === null ? point.x === near.x : point.key === near.key));
  });
  svg.addEventListener("pointerleave", () => choose(chosen));
  svg.setAttribute("aria-label", options.title);
  if (keys.length === 0) svg.setAttribute("role", "img");
  else {
    svg.setAttribute("role", "slider");
    svg.setAttribute("tabindex", "0");
    svg.setAttribute("aria-valuemin", "0");
    svg.setAttribute("aria-valuemax", String(keys.length - 1));
    svg.setAttribute("aria-valuenow", String(Math.max(0, keys.indexOf(chosen ?? -1))));
    svg.addEventListener("click", (event) => {
      const { key } = nearest(event as MouseEvent);
      if (key !== null) options.onChoose(key);
    });
    svg.addEventListener("keydown", (event) => {
      const at = keys.indexOf(chosen ?? -1);
      const to = { ArrowLeft: at - 1, ArrowDown: at - 1, ArrowRight: at + 1, ArrowUp: at + 1, Home: 0, End: keys.length - 1 }[(event as KeyboardEvent).key];
      if (to === undefined) return;
      event.preventDefault();
      const key = keys[Math.min(Math.max(to, 0), keys.length - 1)]!;
      choose(key);
      options.onChoose(key);
    });
  }
  choose(chosen);
  return { root, choose };
}

/** A point with gaps on both sides gets a short line, which its round ends make a dot. */
export function pathOf(points: readonly ChartPoint[], placeX: (x: number) => number, placeY: (y: number) => number): string {
  let path = "";
  let isOpen = false;
  points.forEach(({ x, y }, n) => {
    if (y === null) {
      isOpen = false;
      return;
    }
    const at = `${Number(placeX(x).toFixed(2))} ${Number(placeY(y).toFixed(2))}`;
    const isAlone = !isOpen && (points[n + 1]?.y ?? null) === null;
    path += `${isOpen ? "L" : "M"}${at}${isAlone ? "h0.01" : ""}`;
    isOpen = true;
  });
  return path;
}

function legendOf(curves: readonly ChartCurve[]): HTMLElement {
  const list = document.createElement("ul");
  list.className = "nw-chart__legend";
  for (const { name, slot, isDots } of curves) {
    const item = document.createElement("li");
    const key = make("svg", { viewBox: "0 0 28 8", width: 28, height: 8, "aria-hidden": "true" });
    if (isDots) key.append(dotAt(slot, 14, 4));
    else key.append(make("path", { d: "M1 4H27", class: `nw-chart__curve nw-chart__curve--${(slot % SLOTS) + 1}`, "stroke-dasharray": DASHES[slot % SLOTS]! }));
    item.append(key, name);
    list.append(item);
  }
  return list;
}

function dotAt(slot: number, cx: number, cy: number): SVGElement {
  return make("circle", { cx, cy, r: 3, class: `nw-chart__dot nw-chart__dot--${(slot % SLOTS) + 1}` });
}

function label(text: string, x: number, y: number, anchor: string): SVGElement {
  const node = make("text", { x, y, "text-anchor": anchor, class: "nw-chart__text" });
  node.textContent = text;
  return node;
}

function make(name: string, attributes: Record<string, string | number>): SVGElement {
  const node = document.createElementNS(NS, name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, String(value));
  return node;
}
