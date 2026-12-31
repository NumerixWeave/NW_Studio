import { afterEach, describe, expect, it, vi } from "vitest";
import type { AnalysisShell, Ask, Crack, CracksAsked, CracksFound, CurveAsked, CurveProgress, Facts, FollowAsked, Followed, Question, Row, Seen, Selection, Series, ToughnessAsked } from "../../src/platform/run_analysis.ts";
import type { Overview, Wanted } from "../../src/platform/run_results.ts";
import { analysisPanel, type AnalysisOptions, type Inside } from "../../src/workflows/analysis_panel.ts";

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

const choice = { reduce: "mises" as const, name: "equivalent (von Mises)", unit: "MPa", about: "", can_recover: true };
const MESH: Overview = {
  version: "v1",
  grid: null,
  elements: 8,
  nodes: 27,
  length_unit: "mm",
  has_regions: true,
  regions: [],
  node_sets: ["top"],
  face_sets: ["skin"],
  element_sets: ["core"],
  has_energies: false,
  reactions: [],
  displacements: [],
  steps: [0, 5].map((step) => ({ step, time: step / 10, fields: ["stress", "gone"] })),
  fields: {
    stress: { at: "element", components: [], unit: "MPa", measure: null, quantity: "stress", choices: [choice], missing: null, points: 8, can_recover: true, why_not: null },
    gone: { at: "element", components: [], unit: null, measure: null, quantity: "eroded", choices: [], missing: null, points: 1, can_recover: false, why_not: null },
  },
};
const GRID: Overview = { ...MESH, grid: { shape: [2, 3, 4], spacing: [1, 1, 1], origin: [0, 0, 0] }, has_regions: false, node_sets: [], nodes: 0 };
const WANTED: Wanted = { step: 5, field: "stress", reduce: "mises", layer: null, cut: null, without_eroded: false, recovered: false, over: "mean" };

function selectedOf(count: number, eroded: number, marks: number[]): ArrayBuffer {
  const bytes = new ArrayBuffer(8 + marks.length);
  new Uint32Array(bytes, 0, 2).set([count, eroded]);
  new Uint8Array(bytes, 8).set(marks);
  return bytes;
}

const row = (step: number, values: (number | null)[]): Row => ({ step, time: step / 10, values });

function seriesOf(title: string, change: Partial<Series> = {}): Series {
  return {
    title,
    status: "checked",
    notes: ["The mean is weighted."],
    reasons: [],
    singles: [],
    checks: [],
    compared: [],
    across: null,
    time_name: "time",
    columns: [
      { name: "mean", unit: "MPa", is_place: false, ends: [0, 1], status: null, is_drawn: false, is_dots: false },
      { name: "greatest", unit: "MPa", is_place: false, ends: [0, 1], status: null, is_drawn: false, is_dots: false },
      { name: "element with the greatest", unit: "", is_place: true, ends: null, status: null, is_drawn: false, is_dots: false },
      { name: "sum", unit: "N", is_place: false, ends: [0, 1], status: null, is_drawn: false, is_dots: false },
    ],
    rows: [row(0, [1, 3, 7, 8]), row(5, [2, 6, 7, null])],
    ...change,
  };
}

function crackOf(element: number, length: number, change: Partial<Crack> = {}): Crack {
  return {
    element, elements: 40, along: 10, length, with_branches: length + 1, area: 20, volume: 40, thickness: 2, ends: [[0, 0, 0], [1, 1, 1]], middle: [0, 0, 0],
    normal: [0, 1, 0], direction: [1, 0, 0], off_plane: 0, tips: [{ element, place: [0, 0, 0] }, { element, place: [1, 0, 0] }], touches: ["lowest x"], cuts: false,
    ...change,
  };
}

const CRACKS = [crackOf(3, 30), crackOf(8, 7, { touches: [], cuts: true })];

function foundOf(step: number, change: Partial<CracksFound> = {}): CracksFound {
  const units = { length: "mm", "length with branches": "mm", area: "mm²", volume: "mm³", thickness: "mm" };
  const columns = Object.entries(units).map(([name, unit]) => ({ name, unit, is_place: false, ends: null, status: null, is_drawn: false, is_dots: false }));
  return {
    step,
    totals: { cracks: 2, closed: 0, longest: 30, length: 39, area: 40, volume: 80 },
    others: null,
    cracks: CRACKS,
    spread: { spots: 3, elements: 4, volume: 5, share: 0.01, largest: 2 },
    list: seriesOf(`cracks in step ${step}`, { status: "estimate", notes: ["Length: the longest way."], columns, rows: [] }),
    parts: seriesOf(`parts that are left in step ${step}`),
    part_count: 2,
    rule: "Elements that the run has taken out.",
    doubts: [],
    ...change,
  };
}

/** Two faces of the first crack, and one of the second. */
function facesOf(): ArrayBuffer {
  const bytes = new ArrayBuffer(4 + 3 * 52);
  new Uint32Array(bytes, 0, 4).set([3, 0, 0, 1]);
  return bytes;
}

const AXES = ["x", "y", "z"].map((axis) => ({ name: `force on the body, ${axis}`, unit: "N", is_place: false, ends: [0, 1] as [number, number], status: null, is_drawn: true, is_dots: false }));

function forceOf(change: Partial<Series> = {}): Series {
  const [balanced] = ["Checked: nodes without a load keep nearly no force."];
  return seriesOf("force on 25 selected nodes", { status: "balanced", notes: [balanced!], reasons: [balanced!], columns: AXES, rows: [row(0, [0, 0, 0]), row(5, [1, 2, 3])], ...change });
}

const LINES = ["J, points of the fit", "J, points left out", "power law", "construction line", "exclusion lines", "line at 0.2 mm"];

/** JIc with its construction: two points, then a line in rows of its own. */
function toughnessOf(change: Partial<Series> = {}): Series {
  const column = { is_place: false, ends: null, status: null };
  return seriesOf("JIc from J", {
    status: "trial",
    across: 0,
    notes: ["This is an estimate."],
    reasons: ["This is an estimate."],
    singles: [{ name: "JQ", unit: "kJ/m²", value: 111.7 }, { name: "JIc", unit: "kJ/m²", value: 111.7 }],
    checks: [{ rule: "rule of the data", holds: true, text: "At least 5 points: 7." }],
    columns: [{ ...column, name: "extension", unit: "mm", is_drawn: false, is_dots: false }, ...LINES.map((name, n) => ({ ...column, name, unit: "kJ/m²", is_drawn: true, is_dots: n < 2 }))],
    rows: [row(0, [0.1, null, 90, null, null, null, null]), row(5, [0.4, 120, null, null, null, null, null]), { step: null, time: null, values: [0, null, null, null, 0, null, null] }, { step: null, time: null, values: [0.5, null, null, null, 500, null, null] }],
    ...change,
  });
}

function panelOf(overview: Overview = MESH, change: Partial<AnalysisShell> = {}, wanted: Partial<Wanted> = {}) {
  const shell = {
    select: vi.fn(async (_run: string, _version: string, _selection: Selection, _seen: Seen) => selectedOf(25, 0, [1, 0, 0, 1])),
    size: vi.fn(async () => 100),
    curve: vi.fn(async (_run: string, _version: string, _asked: CurveAsked, _hear: (progress: CurveProgress) => void) => seriesOf("stress of 25 elements")),
    cracks: vi.fn(async (_run: string, _version: string, _asked: CracksAsked, step: number) => foundOf(step)),
    crackFaces: vi.fn(async (_run: string, _version: string, _asked: CracksAsked, _step: number) => facesOf()),
    followCracks: vi.fn(async (_run: string, _version: string, _asked: FollowAsked, _hear: (progress: CurveProgress) => void): Promise<Followed> => ({
      all: seriesOf("cracks"),
      cracks: [[2, seriesOf("crack 2")], [1, seriesOf("crack 1")]],
      names: [{ step: 5, element: 3, crack: 2 }, { step: 5, element: 8, crack: 1 }, { step: 0, element: 8, crack: 2 }],
      events: [{ step: 5, time: 0.5, crack: 1, other: null, text: "cuts the part" }],
    })),
    stopCracks: vi.fn(async () => undefined),
    facts: vi.fn(async (_run: string, _version: string, _question: Question): Promise<Facts> => ({ analyses: [{ key: "a", name: "force", missing: [] }], asks: [], corrections: [], found: [] })),
    questionSize: vi.fn(async (_run: string, _version: string, _question: Question) => 100),
    question: vi.fn(async (_run: string, _version: string, _question: Question, _hear: (progress: CurveProgress) => void) => forceOf()),
    stop: vi.fn(async () => undefined),
    against: vi.fn(async (_y: Series, _up: number, _x: Series, _across: number) => seriesOf("force against way", { across: 0 })),
    toughness: vi.fn(async (_question: ToughnessAsked): Promise<Series[]> => [toughnessOf()]),
    tableFile: vi.fn(async (name: string) => ({ id: 3, name })),
    save: vi.fn(async () => "a.csv"),
    load: vi.fn(async (): Promise<Series | null> => null),
    ...change,
  };
  const screen = { wanted: { ...WANTED, ...wanted }, choice, place: null as number[] | null };
  const options = { shell, runId: "r1", overview, shown: () => screen, goTo: vi.fn(), highlight: vi.fn(() => true), drawInside: vi.fn((_faces: Inside | null) => undefined), drawInstead: vi.fn(), answered: new Map(), others: vi.fn(async () => []), open: vi.fn() } satisfies AnalysisOptions;
  const panel = analysisPanel(options);
  document.body.append(panel.root);
  (panel.root as HTMLDetailsElement).open = true;
  const get = <T extends HTMLElement>(selector: string): T => panel.root.querySelector<T>(selector)!;
  const set = (id: string, value: string): void => {
    const control = get<HTMLInputElement>(`[data-result-control="${id}"]`);
    control.value = value;
    control.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const press = async (selector: string): Promise<void> => {
    get(selector).click();
    await settle();
    await settle();
  };
  const last = (): Selection => shell.select.mock.lastCall![2];
  return { shell, panel, options, screen, get, set, press, last, news: () => get("[data-select-news]").textContent!, said: () => get("[data-curve-news]").textContent! };
}

afterEach(() => document.body.replaceChildren());

describe("a selection", () => {
  it("takes the clicked face at once, and marks it in the picture", async () => {
    const { panel, last, options, news, shell } = panelOf();
    await settle();
    expect(shell.select).not.toHaveBeenCalled();
    panel.picked({ element: 7, node: 12, nodes: [10, 11, 12, 13] });
    await settle();
    expect(last()).toEqual({ of: "nodes", changes: [{ add: { face: { element: 7, nodes: [10, 11, 12, 13], angle: 5, is_flat: true } } }] });
    expect(shell.select.mock.lastCall![3]).toEqual({ step: 5, cut: null, without_eroded: false, layer: null });
    const [of, marks] = options.highlight.mock.lastCall! as unknown as [string, Uint8Array];
    expect([of, ...marks]).toEqual(["nodes", 1, 0, 0, 1]);
    expect(news()).toBe("25 nodes are selected.");
  });

  it("has a rule for each way, in the order of the clicks", async () => {
    const { set, press, last, get } = panelOf();
    set("select-kind", "elements");
    const rules: [string, Record<string, string>, unknown][] = [
      ["place", { "select-numbers": "3, 17 20" }, { elements: [3, 17, 20] }],
      ["end", { "select-axis": "2", "select-end": "low" }, { end: { axis: 2, is_high: false } }],
      ["plane", { "select-axis": "1", "select-at": "0.5" }, { plane: { axis: 1, at: 0.5 } }],
      ["box", { "select-low": "0 0 -1", "select-high": "1;2;3" }, { box: { low: [0, 0, -1], high: [1, 2, 3] } }],
      ["sphere", { "select-middle": "1 1 1", "select-radius": "2" }, { sphere: { middle: [1, 1, 1], radius: 2 } }],
      ["set", { "select-set": "top" }, { node_set: "top" }],
      ["element_set", { "select-element-set": "core" }, { element_set: "core" }],
      ["face_set", { "select-face-set": "skin" }, { face_set: "skin" }],
      ["region", { "select-region": "4" }, { region: 4 }],
      ["value", { "select-side": "below", "select-limit": "1e2" }, { value: { step: 5, field: "stress", reduce: "mises", over: "mean", is_above: false, limit: 100, without_eroded: false } }],
    ];
    for (const [way, inputs, rule] of rules) {
      set("select-way", way);
      for (const [id, value] of Object.entries(inputs)) set(id, value);
      await press('[data-select="remove"]');
      expect(last().changes.at(-1)).toEqual({ remove: rule });
    }
    expect(last().of).toBe("elements");
    await press('[data-select="invert"]');
    expect(last().changes).toHaveLength(11);
    expect(get("ol").lastChild!.textContent).toBe("Invert");
    expect(get("ol").children[9]!.textContent).toBe("Remove where stress, equivalent (von Mises), raw is below 100 MPa in step 5");
    await press('[data-select="undo"]');
    expect(last().changes).toHaveLength(10);
  });

  it("offers the regions of the run by their names, and the elements without one", async () => {
    const { set, press, last, get } = panelOf({ ...MESH, regions: [[1, 'region 1 "steel"'], [3, "region 3"]] });
    set("select-way", "region");
    const choice = get<HTMLSelectElement>('[data-result-control="select-region"]');
    expect([...choice.options].map(({ text }) => text)).toEqual(['region 1 "steel"', "region 3", "the elements without a region"]);
    for (const region of ["1", "-1"]) {
      set("select-region", region);
      await press('[data-select="add"]');
      expect(last().changes.at(-1)).toEqual({ add: { region: Number(region) } });
    }
    expect([...get("ol").children].map(({ textContent }) => textContent)).toEqual(['Add region 1 "steel"', "Add the elements without a region"]);
  });

  it("names eroded elements, and takes a change back that cannot be made", async () => {
    const select = vi.fn(async (_run: string, _version: string, selection: Selection, _seen: Seen) => {
      if (JSON.stringify(selection).includes("99")) throw new Error("There is no node 99 in this run.");
      return selectedOf(1, 1, [0, 0, 0, 0]);
    });
    const { set, press, news, get, options } = panelOf(MESH, { select });
    set("select-way", "place");
    set("select-numbers", "4");
    await press('[data-select="add"]');
    expect(news()).toBe("1 node is selected. 1 of them is eroded by step 5. None of them is on the drawn faces.");
    set("select-numbers", "99");
    await press('[data-select="add"]');
    expect(news()).toContain("There is no node 99 in this run. 1 node is selected.");
    expect(get("ol").children).toHaveLength(1);
    set("select-numbers", "1.5");
    await press('[data-select="add"]');
    expect(news()).toContain("Type whole numbers");
    await press('[data-select="clear"]');
    expect(options.highlight).toHaveBeenLastCalledWith("elements", null);
    expect(news()).toBe("Nothing is selected.");
  });

  it("goes back to the last list that could be made, also when two changes come at once", async () => {
    const select = vi.fn(async (_run: string, _version: string, selection: Selection, _seen: Seen) => {
      if (JSON.stringify(selection).includes("99")) throw new Error("There is no node 99 in this run.");
      return selectedOf(1, 0, [1, 0, 0, 0]);
    });
    const { set, press, news, get, last } = panelOf(MESH, { select });
    set("select-way", "place");
    set("select-numbers", "3");
    await press('[data-select="add"]');
    for (const number of ["99", "4"]) {
      set("select-numbers", number);
      get('[data-select="add"]').click();
    }
    await settle();
    await settle();
    expect(get("ol").textContent).toBe("Add node 3");
    expect(last().changes).toHaveLength(1);
    expect(news()).toBe("There is no node 99 in this run. 1 node is selected.");
  });

  it("by a value says that the raw one counts while the picture shows recovered ones", async () => {
    const { set, press, news, get } = panelOf(MESH, {}, { recovered: true });
    set("select-way", "value");
    set("select-limit", "200");
    await press('[data-select="add"]');
    expect(get('[data-result-control="select-limit"]').parentElement!.textContent).toBe("Limit for the raw value (MPa)");
    expect(get("ol").textContent).toContain("equivalent (von Mises), raw is above 200 MPa");
    expect(news()).toContain("the raw values, not with the recovered ones");
  });

  it("is looked up again only when the picture changes", async () => {
    const { panel, shell, screen, press } = panelOf();
    await press('[data-select="invert"]');
    panel.refresh();
    await settle();
    expect(shell.select).toHaveBeenCalledOnce();
    screen.wanted = { ...WANTED, step: 0 };
    panel.refresh();
    await settle();
    expect(shell.select).toHaveBeenCalledTimes(2);
  });

  it("counts the cells of a grid as the shell does", async () => {
    const { panel, last, set, press, news } = panelOf(GRID, {}, { layer: [2, 0] });
    panel.picked({ cell: [1, 2, 3] });
    await settle();
    expect(last()).toEqual({ of: "elements", changes: [{ add: { elements: [23] } }] });
    expect(news()).toBe("25 cells are selected.");
    set("select-numbers", "2 0 0");
    await press('[data-select="add"]');
    expect(news()).toContain("no cell 2 0 0");
  });
});

describe("curves over time", () => {
  it("wait for a place, and take what the picture shows", async () => {
    const { panel, get, screen, press, shell } = panelOf(MESH, {}, { recovered: true });
    const hint = (): string => get(".nw-analysis .nw-field__hint").textContent!;
    await settle();
    expect(get<HTMLButtonElement>('[data-curve="start"]').disabled).toBe(true);
    expect(hint()).toContain("Click a place");
    screen.place = [12];
    panel.refresh();
    expect(hint()).toBe("Takes the number on the screen: stress, equivalent (von Mises), recovered (SPR).");
    await press('[data-curve="start"]');
    expect(shell.curve.mock.lastCall!.slice(0, 3)).toEqual(["r1", "v1", { field: "stress", reduce: "mises", over: "mean", recovered: true, limit: null, of: { place: [12] } }]);
  });

  it("show the status, the ends and a table, and go to a step", async () => {
    const { get, set, press, shell, options, said } = panelOf(MESH, {}, { recovered: true });
    set("curve-of", "whole");
    set("curve-limit", "200");
    await press('[data-curve="start"]');
    expect(shell.curve.mock.lastCall![2]).toMatchObject({ of: "whole", limit: 200, recovered: false });
    expect(said()).toBe("Done: stress of 25 elements.");
    expect(get("[data-curve-status]").textContent).toBe("Status: checked");
    expect(get("[data-curve-ends]").textContent).toContain("greatest from 3 MPa at step 0, time 0 to 6 MPa at step 5, time 0.5.");
    // The mean and the greatest have one unit, so they share a chart; the sum is not drawn at first.
    expect(document.querySelectorAll("figure")).toHaveLength(1);
    expect(document.querySelectorAll(".nw-chart__plot .nw-chart__curve")).toHaveLength(2);
    const boxes = document.querySelectorAll<HTMLInputElement>(".nw-analysis__result input");
    expect(boxes).toHaveLength(3);
    boxes[2]!.click();
    expect(document.querySelectorAll("figure")).toHaveLength(2);
    const table = get<HTMLDetailsElement>("[data-curve-table]");
    table.open = true;
    await settle();
    expect([...table.querySelectorAll("tbody tr")].map((line) => line.textContent)).toEqual(["001378", "50.5267no number"]);
    get(".nw-chart__plot").dispatchEvent(new KeyboardEvent("keydown", { key: "Home" }));
    expect(options.goTo).toHaveBeenLastCalledWith(0);
    await press('[data-curve="save"]');
    expect(shell.save).toHaveBeenLastCalledWith(3, expect.objectContaining({ title: "stress of 25 elements" }));
    await press('[data-curve="remove"]');
    expect(document.querySelectorAll("figure")).toHaveLength(0);
  });

  it("draw the steps as they come, can be stopped, and end with the panel", async () => {
    let finish = (_series: Series): void => {};
    let hear = (_progress: CurveProgress): void => {};
    const curve = vi.fn((_r: string, _v: string, _a: CurveAsked, listen: (progress: CurveProgress) => void) => {
      hear = listen;
      return new Promise<Series>((resolve) => (finish = resolve));
    });
    const { get, set, press, shell, said, panel } = panelOf(MESH, { curve });
    set("curve-of", "whole");
    await press('[data-curve="start"]');
    hear({ stage: "start", columns: seriesOf("").columns, steps: 2 });
    hear({ stage: "row", row: row(0, [1, 3, 7, 8]) });
    expect(said()).toBe("Step 1 of 2…");
    expect(document.querySelectorAll("figure")).toHaveLength(1);
    await press('[data-curve="stop"]');
    expect(shell.stop).toHaveBeenCalledOnce();
    finish(seriesOf("part", { status: "estimate", notes: ["Stopped after 1 of 2 steps."] }));
    await settle();
    expect(get("[data-curve-status]").textContent).toBe("Status: estimate");
    await press('[data-curve="start"]');
    panel.close();
    expect(shell.stop).toHaveBeenCalledTimes(2);
  });

  it("do not begin after a stop while the size is worked out", async () => {
    let known = (_size: number): void => {};
    const { set, press, shell, said, get } = panelOf(MESH, { size: vi.fn(() => new Promise<number>((resolve) => (known = resolve))) });
    set("curve-of", "whole");
    await press('[data-curve="start"]');
    await press('[data-curve="stop"]');
    known(100);
    await settle();
    expect(shell.curve).not.toHaveBeenCalled();
    expect(said()).toBe("Stopped.");
    expect(get<HTMLButtonElement>('[data-curve="start"]').disabled).toBe(false);
    await press('[data-curve="start"]');
    known(100);
    await settle();
    expect(shell.curve).toHaveBeenCalledOnce();
  });

  it("from a file keep their unit of time apart, and are drawn without the rows that have no time", async () => {
    const measured = (time_name: string): Series => {
      const rows = [null, 0, 5].map((time) => ({ step: null, time, values: [1, 2, 3, 4] }));
      return seriesOf("test.csv", { status: "from_file", time_name, rows, columns: seriesOf("").columns.map((one) => ({ ...one, ends: null })) });
    };
    const load = vi.fn(async () => measured("time (ms)"));
    const { set, press, get } = panelOf(MESH, { load });
    set("curve-of", "whole");
    await press('[data-curve="start"]');
    expect(document.querySelectorAll("figure")).toHaveLength(1);
    await press('[data-curve="load"]');
    const charts = [...document.querySelectorAll("figure")];
    expect(charts).toHaveLength(2);
    expect(charts[1]!.textContent).toContain("time (ms)");
    expect(charts[1]!.textContent).not.toContain("no numbers to draw");
    expect(get('[data-curve-status="from_file"]').textContent).toBe("Status: from a file");
    load.mockResolvedValue(measured("time"));
    await press('[data-curve="load"]');
    expect(document.querySelectorAll("figure")).toHaveLength(2);
  });

  it("ask before much is read", async () => {
    const { set, press, shell, said, get } = panelOf(MESH, { size: vi.fn(async () => 57.6e9) });
    set("curve-of", "whole");
    await press('[data-curve="start"]');
    expect(shell.curve).not.toHaveBeenCalled();
    expect(said()).toContain("about 58 GB from 2 steps");
    expect(get('[data-curve="start"]').textContent).toBe("Read it");
    await press('[data-curve="start"]');
    expect(shell.curve).toHaveBeenCalledOnce();
  });

  it("say why there is none", async () => {
    const curve = vi.fn(async () => Promise.reject(new Error("No step could be read.")));
    const { set, press, said, get } = panelOf(MESH, { curve });
    set("curve-of", "selection");
    expect(get<HTMLButtonElement>('[data-curve="start"]').disabled).toBe(true);
    await press('[data-select="invert"]');
    await press('[data-curve="start"]');
    expect(said()).toBe("No step could be read.");
    expect(document.querySelectorAll("figure")).toHaveLength(0);
  });

  it("are drawn against each other, beside measured ones", async () => {
    const measured = seriesOf("test.csv", { rows: [{ step: null, time: 0, values: [1, 2, 3, 4] }], columns: seriesOf("").columns.map((one) => ({ ...one, ends: null })) });
    const { set, press, shell, get } = panelOf(MESH, { load: vi.fn(async () => measured) });
    set("curve-of", "whole");
    await press('[data-curve="load"]');
    const options = (id: string): string[] => [...get<HTMLSelectElement>(`[data-result-control="${id}"]`).options].map((one) => one.value);
    // A measured curve has no steps that could be matched.
    expect(options("against-up")).toEqual([]);
    await press('[data-curve="start"]');
    expect(options("against-up")).toEqual(["1 0", "1 1", "1 3"]);
    set("against-up", "1 3");
    set("against-across", "1 0");
    await press('[data-curve="against"]');
    expect(shell.against.mock.lastCall!.map((one) => (typeof one === "number" ? one : one.title))).toEqual(["stress of 25 elements", 3, "stress of 25 elements", 0]);
    const across = [...document.querySelectorAll(".nw-chart__plot")].map((plot) => plot.getAttribute("aria-label"));
    expect(across).toHaveLength(2);
    expect(document.body.textContent).toContain("mean (MPa)");
  });
});

describe("cracks", () => {
  const told = (): string => document.querySelector("[data-crack-news]")!.textContent!;
  const lines = (): string[] => [...document.querySelectorAll("[data-crack-row]")].map((one) => one.textContent!);
  const faceColours = (options: AnalysisOptions): number[][] => {
    const { colours } = (options.drawInside as ReturnType<typeof vi.fn>).mock.lastCall![0] as Inside;
    return [0, 3, 6].map((at) => [...colours.subarray(at, at + 3)]);
  };

  it("take eroded elements without a limit, and list what was found", async () => {
    const { press, shell, get, options } = panelOf();
    expect(get<HTMLSelectElement>('[data-result-control="crack-where"]').value).toBe("eroded");
    await press('[data-crack="find"]');
    expect(shell.cracks.mock.lastCall!.slice(2)).toEqual([{ damage: "eroded", least: 5, by: "faces", without: "cracks" }, 5]);
    const text = get("[data-crack-summary]").textContent!;
    expect(text).toContain("Step 5: 2 cracks, the longest 30 mm, together 39 mm with branches and 40 mm².");
    expect(text).toContain("3 spots with 4 elements, 5 mm³, 1 % of the part.");
    // 7 long and 2 thick.
    expect(text).toContain("1 crack of these is less than 6 times as long as thick");
    expect(lines()).toEqual(["No. 1", "No. 2"]);
    const cells = [...document.querySelectorAll('[data-crack-row="8"]')][0]!.closest("tr")!.textContent!;
    expect(cells).toContain("3.5, not thin");
    expect(cells).toContain("nothing, it is inside; cuts the part");
    const [a, b, c] = faceColours(options);
    expect(a).toEqual(b);
    expect(a).not.toEqual(c);
  });

  it("need a limit for a field, and take a neighbour of it to compare", async () => {
    const { press, set, shell, get, screen, panel } = panelOf();
    set("crack-where", "above");
    await press('[data-crack="find"]');
    expect(told()).toContain('"Limit (MPa)" needs a number.');
    expect(shell.cracks).not.toHaveBeenCalled();
    set("crack-limit", "0.8");
    set("crack-points", "mean");
    set("crack-by", "edges");
    set("crack-without", "eroded");
    await press('[data-crack="find"]');
    const asked = { damage: { value: { field: "stress", reduce: "mises", is_above: true, limit: 0.8, other: 0.72, points: "mean" } }, least: 5, by: "edges", without: "eroded" };
    expect(shell.cracks.mock.lastCall!.slice(2)).toEqual([asked, 5]);
    // The question stays when another step or field is shown.
    screen.wanted = { ...WANTED, step: 0, field: "gone" };
    panel.refresh();
    await settle();
    expect(shell.cracks.mock.lastCall!.slice(2)).toEqual([asked, 0]);
    panel.refresh();
    await settle();
    expect(shell.cracks).toHaveBeenCalledTimes(2);
    set("crack-least", "1.5");
    await press('[data-crack="find"]');
    expect(told()).toContain("needs a whole number from 1 on");
    expect(get("[data-crack-summary]")).not.toBeNull();
  });

  it("are chosen with a click, which draws the curve once all steps are known", async () => {
    const { press, shell, options, screen, panel, set } = panelOf();
    await press('[data-crack="find"]');
    await press('[data-crack-row="8"]');
    expect(told()).toContain("needs all steps");
    expect(faceColours(options)[0]).toEqual([150, 150, 150]);
    set("crack-width", "4");
    await press('[data-crack="follow"]');
    expect(shell.followCracks.mock.lastCall![2]).toEqual({ damage: "eroded", least: 5, by: "faces", without: "cracks", window: 5, width: 4, along: null });
    expect(lines()).toEqual(["Crack 2", "Crack 1"]);
    const tables = (): string[] => [...document.querySelectorAll("article h5")].map((one) => one.textContent!);
    expect(tables()).toEqual(["cracks", "crack 2"]);
    await press('[data-crack-row="3"]');
    expect(tables()).toEqual(["cracks", "crack 2"]);
    await press('[data-crack-row="8"]');
    expect(tables()).toEqual(["cracks", "crack 2", "crack 1"]);
    await press('[data-crack-row="3"]');
    // The chosen crack is another group of elements in another step.
    screen.wanted = { ...WANTED, step: 0 };
    panel.refresh();
    await settle();
    await settle();
    expect(document.querySelector('[aria-pressed="true"][data-crack-row]')!.getAttribute("data-crack-row")).toBe("8");
  });

  it("go away with the picture's faces, and end with the panel", async () => {
    const { press, options, shell, panel, get } = panelOf(MESH, { followCracks: vi.fn(() => new Promise<Followed>(() => {})) });
    await press('[data-crack="find"]');
    get<HTMLInputElement>('[data-result-control="crack-picture"]').click();
    expect(options.drawInside).toHaveBeenLastCalledWith(null);
    await press('[data-crack="clear"]');
    expect(lines()).toEqual([]);
    await press('[data-crack="follow"]');
    panel.close();
    expect(shell.stop).toHaveBeenCalledOnce();
  });

  it("are saved, and say why there are none", async () => {
    const { press, shell } = panelOf();
    await press('[data-crack="find"]');
    await press('[data-crack="save"]');
    expect(shell.save).toHaveBeenLastCalledWith(3, expect.objectContaining({ title: "cracks in step 5" }));
    shell.cracks.mockRejectedValueOnce(new Error("This run does not say it."));
    await press('[data-crack="find"]');
    expect(told()).toBe("This run does not say it.");
    expect(lines()).toEqual([]);
  });

  it("are drawn from the same question as their list, whatever is asked meanwhile", async () => {
    let finish = (_: Followed): void => undefined;
    const { press, shell, set, get } = panelOf(MESH, { followCracks: vi.fn(() => new Promise<Followed>((resolve) => (finish = resolve))) });
    const picture = get<HTMLInputElement>('[data-result-control="crack-picture"]');
    picture.click();
    await press('[data-crack="find"]');
    set("crack-least", "50");
    await press('[data-crack="follow"]');
    picture.click();
    await settle();
    expect(shell.cracks).toHaveBeenCalledOnce();
    expect(shell.crackFaces).toHaveBeenCalledOnce();
    expect(shell.crackFaces.mock.lastCall!.slice(2)).toEqual(shell.cracks.mock.lastCall!.slice(2));
    // Then both have the new question.
    finish({ all: seriesOf("cracks"), cracks: [], names: [], events: [] });
    await settle();
    await settle();
    expect(shell.cracks.mock.lastCall![2].least).toBe(50);
    expect(shell.crackFaces.mock.lastCall!.slice(2)).toEqual(shell.cracks.mock.lastCall!.slice(2));
  });

  it("begin with the rule and what can mislead, and say when the settings are others", async () => {
    const doubts = ["A crack closes on itself."];
    const rule = "Elements in which stress is above 0.8 MPa. A crack goes through at least 5 of them.";
    const closed = crackOf(3, 30, { length: null, with_branches: null, tips: [] });
    const totals = { cracks: 1, closed: 1, longest: null, length: null, area: 20, volume: 40 };
    const { press, set, get, screen, panel } = panelOf(MESH, { cracks: vi.fn(async (_r: string, _v: string, _a: CracksAsked, step: number) => foundOf(step, { rule, doubts, cracks: [closed], totals })) });
    const changed = (): boolean => !get("[data-crack-changed]").hidden;
    expect(changed()).toBe(false);
    set("crack-where", "above");
    set("crack-limit", "0.8");
    await press('[data-crack="find"]');
    expect(changed()).toBe(false);
    const text = get("[data-crack-summary]").textContent!;
    expect(text).toMatch(/^Elements in which stress is above 0.8 MPa/);
    expect(text).toContain("Step 5: 1 crack, 1 of them closed and without a length, together 20 mm². A crack closes on itself.");
    set("crack-limit", "0.3");
    expect(changed()).toBe(true);
    set("crack-limit", "0.8");
    expect(changed()).toBe(false);
    screen.wanted = { ...WANTED, field: "gone" };
    panel.refresh();
    expect(changed()).toBe(true);
  });

  it("are searched one step at a time, for the last step that is shown, until a stop", async () => {
    const open: { step: number; end: (found: CracksFound) => void; fail: (why: Error) => void }[] = [];
    const cracks = vi.fn((_r: string, _v: string, _a: CracksAsked, step: number) => new Promise<CracksFound>((end, fail) => open.push({ step, end, fail })));
    const { press, shell, screen, panel, get } = panelOf(MESH, { cracks });
    const show = async (step: number): Promise<void> => {
      screen.wanted = { ...WANTED, step };
      panel.refresh();
      await settle();
    };
    const stop = get("[data-crack=stop]");
    expect(stop.hidden).toBe(true);
    await press('[data-crack="find"]');
    expect(stop.hidden).toBe(false);
    for (const step of [0, 1, 2, 3]) await show(step);
    expect(open.map(({ step }) => step)).toEqual([5]);
    open[0]!.end(foundOf(5));
    await settle();
    expect(lines()).toEqual([]);
    expect(open.map(({ step }) => step)).toEqual([5, 3]);
    open[1]!.end(foundOf(3));
    await settle();
    expect(get("[data-crack-summary]").textContent).toContain("Step 3:");
    expect(stop.hidden).toBe(true);
    // A stop ends the search and what waits, and leaves other work alone.
    await show(1);
    await show(2);
    await press('[data-crack="stop"]');
    expect(shell.stopCracks).toHaveBeenCalledOnce();
    expect(shell.stop).not.toHaveBeenCalled();
    open[2]!.fail(new Error("Stopped."));
    await settle();
    expect(told()).toBe("Stopped.");
    expect(open).toHaveLength(3);
    await show(0);
    await press('[data-crack="clear"]');
    expect(shell.stopCracks).toHaveBeenCalledTimes(2);
  });

  it("say when following was stopped, and keep the error of the step", async () => {
    const steps = { ...MESH, steps: [0, 1, 2, 3, 5].map((step) => ({ ...MESH.steps[0]!, step })) };
    const { press, shell } = panelOf(steps);
    const rows: Row[] = [{ step: 0, time: 0, values: [1] }, { step: 1, time: 1, values: [1] }];
    shell.followCracks.mockResolvedValue({ all: seriesOf("cracks", { rows }), cracks: [], names: [], events: [] });
    shell.cracks.mockRejectedValueOnce(new Error("The step cannot be read."));
    await press('[data-crack="follow"]');
    await settle();
    expect(told()).toContain("Stopped after 2 of 5 steps.");
    expect(told()).toContain("The step cannot be read.");
    expect(told()).not.toContain("Done");
  });

  it("take the direction in which they grow", async () => {
    const { press, shell, set } = panelOf();
    set("crack-along", "1-");
    await press('[data-crack="follow"]');
    expect(shell.followCracks.mock.lastCall![2]).toMatchObject({ along: { axis: 1, is_high: false } });
  });

  it("are coloured at once, also with many faces and names", async () => {
    const [faces, count, all] = [200_000, 200, 20_000];
    const bytes = new ArrayBuffer(4 + 52 * faces);
    new Uint32Array(bytes, 0, 1 + faces).forEach((_, n, own) => (own[n] = n === 0 ? faces : n % count));
    const cracks = Array.from({ length: count }, (_, n) => crackOf(n, 30));
    const totals = { ...foundOf(5).totals, cracks: count };
    // The step on the screen comes last.
    const names = Array.from({ length: all }, (_, n) => ({ step: n < all - count ? 0 : 5, element: n % count, crack: 1 + (n % count) }));
    const { press, options } = panelOf(MESH, {
      cracks: vi.fn(async () => foundOf(5, { cracks, totals })),
      crackFaces: vi.fn(async () => bytes),
      followCracks: vi.fn(async () => ({ all: seriesOf("cracks"), cracks: [], names, events: [] })),
    });
    const start = performance.now();
    await press('[data-crack="follow"]');
    await settle();
    await settle();
    expect(options.drawInside).toHaveBeenCalled();
    expect(performance.now() - start).toBeLessThan(4000);
  });
});

const askOf = (what: Ask["what"], label: string, change: Partial<Ask> = {}): Ask => ({ what, label, choices: [], units: [], about: "", is_needed: true, ...change });

/** The answers that the shell gives as long as a question lacks something. */
function factsOf(asks: Ask[], missing: (given: Question["given"]) => string[]) {
  return vi.fn(async (_run: string, _version: string, { given }: Question): Promise<Facts> => ({ analyses: [{ key: "node_force", name: "force and moment on nodes", missing: missing(given) }], asks, corrections: [], found: [] }));
}

describe("forces", () => {
  const said = (what: string): string => document.querySelector(`[data-force-${what}]`)!.textContent!;
  const canStart = (): boolean => !document.querySelector<HTMLButtonElement>('[data-force="start"]')!.disabled;

  it("wait for nodes, and say which selection they need", async () => {
    const { set, press, shell } = panelOf();
    await settle();
    expect([said("about"), canStart()]).toEqual(["Select nodes above.", false]);
    expect(shell.facts.mock.calls.every(([, , { analysis }]) => ["energies", "mesh_error"].includes(analysis.kind))).toBe(true);
    set("select-kind", "elements");
    await press('[data-select="invert"]');
    expect(said("about")).toBe("The selection above is one of elements. Select nodes.");
    set("select-kind", "nodes");
    await settle();
    expect([said("about"), canStart()]).toEqual(["", true]);
    await press('[data-force="start"]');
    expect(shell.question.mock.lastCall!.slice(0, 3)).toEqual([
      "r1",
      "v1",
      { analysis: { kind: "node_force", about: null }, nodes: { of: "nodes", changes: ["invert"] }, elements: null, steps: null, given: {} },
    ]);
  });

  it("take a plane with a direction, a point and a part, and some of the steps", async () => {
    const { set, press, shell } = panelOf(MESH, {}, { step: 0 });
    set("force-of", "plane");
    expect(said("about")).toContain('"Through the point (x y z) (mm)" needs three numbers.');
    set("force-point", "1 2 3");
    set("force-across", "y");
    await settle();
    await press('[data-force="start"]');
    const asked = (): Question => shell.question.mock.lastCall![2];
    expect(asked()).toMatchObject({ analysis: { kind: "plane_force", point: [1, 2, 3], normal: [0, 1, 0], about: null }, nodes: null, elements: null, steps: null });
    set("force-across", "other");
    set("force-normal", "0 0 0");
    expect(said("about")).toContain("not zero");
    set("force-normal", "1 1 0");
    set("force-about", "0 0 9");
    set("force-of", "part");
    expect(said("about")).toBe("Select elements above.");
    set("select-kind", "elements");
    await press('[data-select="invert"]');
    set("force-steps", "shown");
    await press('[data-force="start"]');
    expect(asked()).toMatchObject({ analysis: { normal: [1, 1, 0], about: [0, 0, 9] }, elements: { of: "elements" }, steps: [0] });
    set("force-steps", "some");
    set("force-every", "2");
    await press('[data-force="start"]');
    expect(asked().steps).toEqual([0]);
    set("force-every", "1");
    set("force-from", "1");
    await press('[data-force="start"]');
    expect(asked().steps).toEqual([5]);
    set("force-to", "3");
    expect([said("about"), canStart()]).toEqual(["The run has no saved step from there to there.", false]);
    set("force-to", "2.5");
    expect(said("about")).toContain('"to step" needs a whole number.');
  });

  it("ask for what the run does not say, with a unit, and never answer it themselves", async () => {
    const asks = [
      askOf({ kind: "units" }, "Units of the run", { choices: [["m, kg, s", "m, kg, s"]] }),
      askOf({ kind: "analysis" }, "Is the run static or dynamic?", { choices: [["static", "static"], ["dynamic", "dynamic"]], about: "Masses count." }),
      askOf({ kind: "field", quantity: "stress" }, "Which field is the stress?", { choices: [["s", "s"], ["t", "t"]] }),
      askOf({ kind: "measure", name: "s" }, "Which stress is it?", { choices: [["Cauchy", "Cauchy"]] }),
      askOf({ kind: "unit", quantity: "stress", name: "t" }, "Unit", { choices: [["MPa", "MPa"]], is_needed: false }),
      askOf({ kind: "material", region: 3, key: "density" }, "Density of region 3", { units: ["kg/m3"] }),
      askOf({ kind: "material", region: 3, key: "has_kinematic_hardening" }, "Kinematic hardening", { choices: [["true", "yes"], ["false", "no"]] }),
    ];
    const facts = factsOf(asks, (given) => (given.materials?.[0]?.["density"] ? [] : ["The density of region 3 is not known."]));
    const { press, set, shell, get } = panelOf(MESH, { facts });
    await press('[data-select="invert"]');
    const lacks = document.querySelector("[data-force-missing]")!;
    expect(lacks.textContent).toBe("No force and moment on nodes: The density of region 3 is not known.");
    expect(canStart()).toBe(false);
    const section = get('[aria-label="Forces"]');
    const inputs = [...section.querySelectorAll<HTMLInputElement>("[data-ask] .nw-control")];
    expect(inputs.map(({ value }) => value)).toEqual(["", "", "", "", "", "", "", ""]);
    expect(section.querySelector('[data-ask="given-analysis"]')!.textContent).toContain("(needed)");
    const given = (): Question["given"] => shell.facts.mock.lastCall![2].given;
    expect(given()).toEqual({});
    set("given-units", "m, kg, s");
    set("given-analysis", "static");
    set("given-material-3-density", "7.8");
    await settle();
    expect(given()).toEqual({ units: "m, kg, s", analysis: "static" });
    set("given-units", "");
    expect(section.textContent).toContain("It counts only with its unit.");
    set("given-material-3-density-unit", "kg/m3");
    set("given-material-3-has_kinematic_hardening", "false");
    set("given-field-stress", "s");
    set("given-measure-s", "Cauchy");
    // It was asked about another field.
    set("given-unit-stress-t", "MPa");
    await settle();
    expect(given()).toEqual({ analysis: "static", fields: { stress: { name: "s", measure: "Cauchy" } }, materials: [{ region: 3, density: 7.8, density_unit: "kg/m3", has_kinematic_hardening: false }] });
    expect([canStart(), lacks.childElementCount]).toEqual([true, 0]);
    // The other section has the same answers.
    expect(get<HTMLInputElement>('[aria-label="Energies"] [data-result-control="given-material-3-density"]').value).toBe("7.8");
    await press('[data-force="start"]');
    expect(shell.question.mock.lastCall![2].given).toEqual(given());
  });

  it("suggest the only field that can be a quantity, and use it after one click", async () => {
    const asks = [
      askOf({ kind: "field", quantity: "displacement" }, "Which field is the displacement?", { choices: [["u", "u"]] }),
      askOf({ kind: "field", quantity: "stress" }, "Which field is the stress?", { choices: [["s", "s"], ["t", "t"]] }),
      askOf({ kind: "measure", name: "s" }, "Which stress is it?", { choices: [["Cauchy", "Cauchy"]] }),
    ];
    const { press, set, shell, get } = panelOf(MESH, { facts: factsOf(asks, () => []) });
    await press('[data-select="invert"]');
    const takes = [...get('[aria-label="Forces"]').querySelectorAll<HTMLButtonElement>("[data-ask-take]")];
    expect(takes.map(({ textContent, hidden }) => [textContent, hidden])).toEqual([['Use "u"', false]]);
    expect(shell.facts.mock.lastCall![2].given).toEqual({});
    takes[0]!.click();
    await settle();
    expect(shell.facts.mock.lastCall![2].given).toEqual({ fields: { displacement: { name: "u" } } });
    expect([takes[0]!.hidden, get<HTMLSelectElement>('[aria-label="Energies"] [data-result-control="given-field-displacement"]').value]).toEqual([true, "u"]);
    set("given-field-displacement", "");
    expect(takes[0]!.hidden).toBe(false);
  });

  it("offer a number of the run that lacks its unit, which the user still has to give", async () => {
    const asks = [askOf({ kind: "material", region: 0, key: "youngs_modulus" }, "Young's modulus", { units: ["Pa", "GPa"], said: 210e9 })];
    const { press, set, shell, get } = panelOf(MESH, { facts: factsOf(asks, () => []) });
    await press('[data-select="invert"]');
    const take = get<HTMLButtonElement>('[aria-label="Forces"] [data-ask-take]');
    expect(take.textContent).toBe('Use "210000000000"');
    take.click();
    await settle();
    expect(shell.facts.mock.lastCall![2].given).toEqual({});
    set("given-material-0-youngs_modulus-unit", "Pa");
    await settle();
    expect(shell.facts.mock.lastCall![2].given).toEqual({ materials: [{ region: 0, youngs_modulus: 210e9, modulus_unit: "Pa" }] });
  });

  it("have a number in the title when there is one with the same title", async () => {
    const { press, set, shell } = panelOf();
    await press('[data-select="invert"]');
    for (let count = 0; count < 3; count++) await press('[data-force="start"]');
    const titles = (): (string | null)[] => [...document.querySelectorAll("article h5")].map(({ textContent }) => textContent);
    const plain = "force on 25 selected nodes";
    expect(titles()).toEqual([plain, `${plain} (2)`, `${plain} (3)`]);
    expect(said("news")).toContain(`: ${plain} (3).`);
    const curves = [...document.querySelectorAll<HTMLOptionElement>('[data-result-control="against-up"] option')].map(({ textContent }) => textContent);
    expect(new Set(curves).size).toBe(9);
    set("against-up", "1 0");
    set("against-across", "2 0");
    await press('[data-curve="against"]');
    expect([shell.against.mock.lastCall![0].title, shell.against.mock.lastCall![2].title]).toEqual([`${plain} (2)`, `${plain} (3)`]);
    // The number of a table that is gone is not used again, as a saved file can have it.
    document.querySelectorAll<HTMLButtonElement>('[data-curve="remove"]')[1]!.click();
    await press('[data-force="start"]');
    expect(titles()).toEqual([plain, `${plain} (3)`, "force against way", `${plain} (4)`]);
  });

  it("show how far they can be trusted beside the numbers, and why", async () => {
    const why = "Does not balance: many nodes that should have no load keep a force.";
    const question = vi.fn(async () => forceOf({ status: "not_balanced", notes: [why, "More."], reasons: [why] }));
    const { press, get, options } = panelOf(MESH, { question });
    await press('[data-select="invert"]');
    await press('[data-force="start"]');
    expect(said("news")).toBe('Done, status: not balanced. The numbers are in "Curves over time": force on 25 selected nodes.');
    expect(get("[data-curve-reasons]").textContent).toBe(`Not balanced. ${why}`);
    expect(get("[data-curve-status]").textContent).toContain("Status: not balanced");
    // The three components, each with the word in the chart.
    const legend = [...document.querySelectorAll(".nw-chart__legend li")].map((one) => one.textContent);
    expect(legend).toEqual(["x", "y", "z"].map((axis) => `force on the body, ${axis} [not balanced]`));
    get(".nw-chart__plot").dispatchEvent(new KeyboardEvent("keydown", { key: "End" }));
    expect(options.goTo).toHaveBeenLastCalledWith(5);
  });

  it("are drawn against a displacement with what is there for curves", async () => {
    const { press, set, shell } = panelOf();
    await press('[data-select="invert"]');
    set("curve-of", "whole");
    await press('[data-curve="start"]');
    await press('[data-force="start"]');
    set("against-up", "1 2");
    set("against-across", "0 0");
    await press('[data-curve="against"]');
    expect(shell.against.mock.lastCall!.map((one) => (typeof one === "number" ? one : one.title))).toEqual(["force on 25 selected nodes", 2, "stress of 25 elements", 0]);
  });

  it("can be stopped, end with the panel, and ask before much is read", async () => {
    let hear = (_progress: CurveProgress): void => {};
    let finish = (_series: Series): void => {};
    const question = vi.fn((_r: string, _v: string, _q: Question, listen: (progress: CurveProgress) => void) => {
      hear = listen;
      return new Promise<Series>((resolve) => (finish = resolve));
    });
    const { press, shell, panel } = panelOf(MESH, { question, questionSize: vi.fn(async () => 5e9) });
    await press('[data-select="invert"]');
    await press('[data-force="start"]');
    expect(question).not.toHaveBeenCalled();
    expect(said("news")).toContain("about 5.0 GB from 2 steps");
    await press('[data-force="start"]');
    hear({ stage: "start", columns: [], steps: 2 });
    hear({ stage: "row", row: row(0, []) });
    expect(said("news")).toBe("Step 1 of 2…");
    await press('[data-force="stop"]');
    expect(shell.stop).toHaveBeenCalledOnce();
    finish(forceOf({ status: "estimate", columns: AXES.map((axis) => ({ ...axis, ends: null })), rows: [row(0, [0, 0, 0])] }));
    await settle();
    expect(canStart()).toBe(true);
    expect(said("news")).toContain("Stopped, with the steps so far, status: estimate.");
    await press('[data-force="start"]');
    panel.close();
    expect(shell.stop).toHaveBeenCalledTimes(2);
  });

  it("are not there for a grid, which is said at once", async () => {
    const { shell } = panelOf(GRID, {}, { layer: [2, 0] });
    await settle();
    expect(said("about")).toBe("This analysis needs a mesh of elements. This run has a grid.");
    expect(shell.facts).not.toHaveBeenCalled();
  });

  it("look up what the run says only when the question changes, and take the last answer", async () => {
    const waiting: ((facts: Facts) => void)[] = [];
    const facts = vi.fn((_r: string, _v: string, _q: Question) => new Promise<Facts>((resolve) => void waiting.push(resolve)));
    const { press, set, screen, panel } = panelOf(MESH, { facts });
    await press('[data-select="invert"]');
    const asked = (): Question[] => facts.mock.calls.map((call) => call[2]).filter(({ analysis }) => analysis.kind === "node_force");
    expect([said("about"), canStart()]).toEqual(["Looking at what the run says…", false]);
    const count = asked().length;
    screen.wanted = { ...WANTED, step: 0 };
    panel.refresh();
    await settle();
    expect(asked()).toHaveLength(count);
    set("force-about", "1 1 1");
    expect(asked()).toHaveLength(count + 1);
    const [late, last] = facts.mock.calls.flatMap((call, n) => (call[2].analysis.kind === "node_force" ? [waiting[n]!] : [])).slice(-2);
    late!({ analyses: [{ key: "a", name: "force", missing: ["old"] }], asks: [], corrections: [], found: [] });
    await settle();
    expect(canStart()).toBe(false);
    last!({ analyses: [{ key: "a", name: "force", missing: [] }], asks: [], corrections: [], found: [] });
    await settle();
    expect([said("about"), canStart()]).toEqual(["", true]);
  });

  it("let the user correct what the run says once they do not balance", async () => {
    const corrections = [askOf({ kind: "measure", name: "stress" }, "Which stress is it really?", { choices: [["small strain", "small strain"]], is_needed: false })];
    const facts = vi.fn(async (_r: string, _v: string, _q: Question): Promise<Facts> => ({ analyses: [{ key: "a", name: "force", missing: [] }], asks: [], corrections, found: [] }));
    const question = vi.fn(async () => forceOf({ status: "not_balanced" }));
    const { press, set } = panelOf(MESH, { facts, question });
    const ask = (): Element | null => document.querySelector('[aria-label="Forces"] [data-ask="given-measure-stress"]');
    await press('[data-select="invert"]');
    expect(ask()).toBeNull();
    await press('[data-force="start"]');
    expect(ask()).not.toBeNull();
    set("given-measure-stress", "small strain");
    await settle();
    expect(facts.mock.lastCall![2].given).toEqual({ fields: { stress: { name: "stress", measure: "small strain" } } });
    expect(ask()).not.toBeNull();
    // The answer counts for the energies too, so it is seen there.
    expect(document.querySelector<HTMLSelectElement>('[aria-label="Energies"] [data-result-control="given-measure-stress"]')!.value).toBe("small strain");
  });

  it("let the user correct the run also when the force is refused", async () => {
    const what = { kind: "corrected_order" as const };
    const corrections = [askOf(what, "What is the order really?", { choices: [["z-first", "z-first"]], is_needed: false })];
    const facts = vi.fn(async (_r: string, _v: string, _q: Question): Promise<Facts> => ({ analyses: [{ key: "a", name: "force", missing: [] }], asks: [], corrections, found: [] }));
    const question = vi.fn(async (): Promise<Series> => Promise.reject(new Error("There is no force until the run, or you, name the order.")));
    const { press, set } = panelOf(MESH, { facts, question });
    await press('[data-select="invert"]');
    await press('[data-force="start"]');
    expect(said("news")).toContain("There is no force");
    set("given-corrected_order", "z-first");
    await settle();
    expect(facts.mock.lastCall![2].given).toEqual({ corrected_order: "z-first" });
  });

  it("keep what is being typed when an earlier look at the run ends", async () => {
    const asks = [askOf({ kind: "material", region: null, key: "poissons_ratio" }, "Poisson's ratio"), askOf({ kind: "material", region: null, key: "youngs_modulus" }, "Young's modulus", { units: ["GPa", "MPa"] })];
    let finish = (): void => {};
    let isSlow = false;
    const facts = vi.fn(async (_r: string, _v: string, _q: Question): Promise<Facts> => {
      if (isSlow) await new Promise<void>((resolve) => (finish = resolve));
      return { analyses: [{ key: "a", name: "force", missing: [] }], asks, corrections: [], found: [] };
    });
    const { press, set, get } = panelOf(MESH, { facts });
    await press('[data-select="invert"]');
    isSlow = true;
    set("given-material--poissons_ratio", "0.3");
    const modulus = get<HTMLInputElement>('[aria-label="Energies"] [data-result-control="given-material--youngs_modulus"]');
    modulus.focus();
    modulus.value = "2";
    finish();
    await settle();
    expect([modulus.value, document.activeElement === modulus]).toEqual(["2", true]);
    modulus.value += "10";
    modulus.dispatchEvent(new Event("change", { bubbles: true }));
    const unit = get<HTMLSelectElement>('[aria-label="Energies"] [data-result-control="given-material--youngs_modulus-unit"]');
    unit.value = "GPa";
    unit.dispatchEvent(new Event("change", { bubbles: true }));
    expect(facts.mock.lastCall![2].given.materials).toEqual([{ region: null, poissons_ratio: 0.3, youngs_modulus: 210, modulus_unit: "GPa" }]);
    // The unit and the hint are read out with the number that they belong to.
    expect(unit.getAttribute("aria-label")).toBe("Young's modulus, unit");
    for (const control of [modulus, unit]) expect(document.getElementById(control.getAttribute("aria-describedby")!)!.tagName).toBe("SMALL");
    expect(new Set([...document.querySelectorAll("[data-ask] small")].map(({ id }) => id)).size).toBe(8);
  });

  it("keep the questions when a look at the run fails, and look again when asked", async () => {
    const asks = [askOf({ kind: "length_unit" }, "Unit of length", { choices: [["mm", "mm"], ["m", "m"]] })];
    const facts = factsOf(asks, () => []);
    const { press, set, shell, panel, get } = panelOf(MESH, { facts });
    await press('[data-select="invert"]');
    shell.facts.mockRejectedValue(new Error("The drive does not answer."));
    set("given-length_unit", "mm");
    await settle();
    expect([said("about"), canStart()]).toEqual(["The drive does not answer.", false]);
    const input = get<HTMLSelectElement>('[aria-label="Forces"] [data-result-control="given-length_unit"]');
    expect([input.value, input.closest("fieldset")!.hidden]).toEqual(["mm", false]);
    const count = shell.facts.mock.calls.length;
    panel.refresh();
    await settle();
    expect(shell.facts).toHaveBeenCalledTimes(count);
    shell.facts.mockResolvedValue({ analyses: [{ key: "a", name: "force", missing: [] }], asks, corrections: [], found: [] });
    await press('[data-force="again"]');
    expect([said("about"), canStart(), get('[data-force="again"]').hidden]).toEqual(["", true, true]);
  });

  it("forget the question about much data when another one is chosen", async () => {
    const { press, set, get } = panelOf(MESH, { questionSize: vi.fn(async () => 5e9) });
    await press('[data-select="invert"]');
    await press('[data-force="start"]');
    expect(get('[data-force="start"]').textContent).toBe("Read it");
    set("force-steps", "shown");
    expect([get('[data-force="start"]').textContent, said("news")]).toEqual(["Compute", ""]);
  });

  it("draw the columns that the shell marks, or else the first", async () => {
    const columns = ["normal force", "shear force", "bending"].map((name, n) => ({ ...AXES[0]!, name, is_drawn: n < 2 }));
    const question = vi.fn(async () => forceOf({ columns }));
    const { press } = panelOf(MESH, { question });
    const drawn = (): boolean[] => [...document.querySelectorAll<HTMLInputElement>("article input[type=checkbox]")].map(({ checked }) => checked);
    await press('[data-select="invert"]');
    await press('[data-force="start"]');
    expect(drawn()).toEqual([true, true, false]);
    await press('[data-curve="remove"]');
    question.mockResolvedValue(forceOf({ columns: columns.map((column) => ({ ...column, is_drawn: false, is_dots: false })) }));
    await press('[data-force="start"]');
    expect(drawn()).toEqual([true, false, false]);
  });
});

describe("energies", () => {
  it("are those of the part, with the work on the nodes when it is asked for", async () => {
    const { press, set, shell, get } = panelOf();
    await settle();
    await press('[data-energy="start"]');
    const asked = (): Question => shell.question.mock.lastCall![2];
    expect(asked()).toEqual({ analysis: { kind: "energies", by_region: false, starts_unloaded: false }, nodes: null, elements: null, steps: null, given: {} });
    set("energy-of", "nodes");
    expect(get("[data-energy-about]").textContent).toBe("Select nodes above.");
    await press('[data-select="invert"]');
    get('[data-result-control="energy-unloaded"]').click();
    get('[data-result-control="energy-regions"]').click();
    await settle();
    await press('[data-energy="start"]');
    expect(asked()).toMatchObject({ analysis: { by_region: true, starts_unloaded: true }, nodes: { of: "nodes" }, elements: null });
    set("energy-of", "part");
    set("select-kind", "elements");
    await settle();
    await press('[data-energy="start"]');
    expect(asked()).toMatchObject({ nodes: null, elements: { of: "elements" } });
  });

  it("say which of them there are not, and name the columns that are better than the table", async () => {
    const facts = vi.fn(async (): Promise<Facts> => ({ analyses: [{ key: "k", name: "kinetic energy", missing: ["The run is static."] }, { key: "i", name: "internal work", missing: [] }], asks: [], corrections: [], found: [] }));
    const columns = [
      { name: "stored elastic energy", unit: "J", is_place: false, ends: [0, 1] as [number, number], status: "computed" as const, is_drawn: true, is_dots: false },
      { name: "internal work", unit: "J", is_place: false, ends: [0, 1] as [number, number], status: "unchecked" as const, is_drawn: true, is_dots: false },
    ];
    const question = vi.fn(async () => seriesOf("energies", { status: "unchecked", reasons: ["It could not be checked."], columns, rows: [row(0, [1, 0]), row(5, [2, 1])] }));
    const { press, get } = panelOf(MESH, { facts, question });
    await settle();
    expect(get("[data-energy-missing]").textContent).toBe("No kinetic energy: The run is static.");
    await press('[data-energy="start"]');
    expect(get("[data-curve-ends]").textContent).toContain("stored elastic energy [computed, not checked] from 1 J");
    const legend = [...document.querySelectorAll(".nw-chart__legend li")].map((one) => one.textContent);
    expect(legend).toEqual(["stored elastic energy", "internal work [could not be checked]"]);
  });
});

describe("numbers of the solver", () => {
  const OF_SOLVER: Overview = { ...MESH, has_energies: true, reactions: ["bottom", "top"] };

  it("are offered only where the run has them, and come with all their steps", async () => {
    const without = panelOf();
    const choices = (id: string): string[] => [...document.querySelectorAll<HTMLOptionElement>(`[data-result-control="${id}"] option`)].map(({ value }) => value);
    await settle();
    expect([choices("energy-of"), choices("force-of")].flat()).not.toContain("solver");
    without.panel.close();
    document.body.replaceChildren();

    // While the run writes, its table can have fewer rows than there are saved steps.
    const question = vi.fn(async (_run: string, _version: string, _question: Question) => forceOf({ columns: AXES.map((axis) => ({ ...axis, ends: null })), rows: [row(0, [0, 0, 0])] }));
    const { press, set, get } = panelOf(OF_SOLVER, { question });
    const asked = (): Question => question.mock.lastCall![2];
    const isShown = (id: string): boolean => get(`[data-result-control="${id}"]`).closest("label")!.hidden === false;
    set("energy-steps", "shown");
    set("energy-of", "solver");
    await settle();
    expect(["energy-unloaded", "energy-regions", "energy-steps"].some(isShown)).toBe(false);
    await press('[data-energy="start"]');
    expect(asked()).toEqual({ analysis: { kind: "solver_energies" }, nodes: null, elements: null, steps: null, given: {} });
    expect(get("[data-energy-news]").textContent).toMatch(/^Done/);

    set("force-of", "solver");
    set("force-set", "top");
    await settle();
    expect(["force-point", "force-about", "force-across"].some(isShown)).toBe(false);
    await press('[data-force="start"]');
    expect(asked().analysis).toEqual({ kind: "solver_force", set: "top", along: null });
    set("force-over", "1");
    await settle();
    await press('[data-force="start"]');
    expect(asked().analysis).toEqual({ kind: "solver_force", set: "top", along: 1 });
  });

  it("stand beside those of Studio, with the greatest difference in sight", async () => {
    const one = { unit: "J", step: 5, own: 1.5, solver: 2, part_step: 0, why: "", is_same: true };
    const compared = [{ ...one, name: "kinetic energy", part: 0 }, { ...one, name: "internal work", part: 0.25, why: "Only the saved steps." }, { ...one, name: "force", part: 1, why: "Loads.", is_same: false }];
    const { press, get } = panelOf(MESH, { question: vi.fn(async () => forceOf({ compared })) });
    await settle();
    await press('[data-energy="start"]');
    const all = get<HTMLDetailsElement>("[data-curve-compared]");
    expect(all.querySelector("summary")!.textContent).toBe("Beside the solver: greatest difference 25 % (internal work)");
    all.open = true;
    all.dispatchEvent(new Event("toggle"));
    const cells = [...all.querySelectorAll("tbody tr")].map((line) => [...line.querySelectorAll("th, td")].map((cell) => cell.textContent));
    expect(cells).toEqual([["kinetic energy (J)", "5", "1.5", "2", "none", "0", ""], ["internal work (J)", "5", "1.5", "2", "25 %", "0", "Only the saved steps."], ["force (J)", "5", "1.5", "2", "not the same number: 100 %", "0", "Loads."]]);
  });
});

describe("results with the same title", () => {
  it("have a number in the lists, and curves without a place are named", async () => {
    const { press, get } = panelOf(MESH, { question: vi.fn(async () => forceOf()) });
    await press('[data-select="invert"]');
    for (let n = 0; n < 3; n++) await press('[data-force="start"]');
    const titles = [...document.querySelectorAll(".nw-analysis__result h5")].map((one) => one.textContent);
    expect(titles).toEqual(["force on 25 selected nodes", "force on 25 selected nodes (2)", "force on 25 selected nodes (3)"]);
    const options = [...get<HTMLSelectElement>('[data-result-control="jic-force"]').options].map((one) => one.text);
    expect(new Set(options).size).toBe(options.length);
    expect(document.querySelector("[data-force-news]")!.textContent).toContain("(3). 3 curves are not drawn: a chart holds at most 6.");
  });
});

describe("J and K of a sharp crack", () => {
  const said = (what: string): string => document.querySelector(`[data-sharp-${what}]`)!.textContent!;
  const canStart = (): boolean => !document.querySelector<HTMLButtonElement>('[data-sharp="start"]')!.disabled;

  it("takes the nodes of the front, and leaves open what nobody has said", async () => {
    const { press, set, shell } = panelOf();
    await settle();
    expect([said("about"), canStart()]).toEqual(["Select nodes above.", false]);
    await press('[data-select="invert"]');
    await press('[data-sharp="start"]');
    const asked = (): Question => shell.question.mock.lastCall![2];
    expect(asked()).toEqual({
      analysis: { kind: "sharp_crack", of: "front", normal: null, growth: null, is_half: null, is_plane_stress: null, rings: 6, is_along: false },
      nodes: { of: "nodes", changes: ["invert"] },
      elements: null,
      steps: null,
      given: {},
    });
    set("sharp-of", "face");
    set("sharp-model", "half");
    set("sharp-state", "strain");
    set("sharp-normal", "0 1 0");
    set("sharp-grows", "away_from");
    expect(said("about")).toContain('"Point (x y z) (mm)" needs three numbers.');
    set("sharp-way", "1 2 3");
    set("sharp-rings", "0");
    expect(said("about")).toContain("needs a whole number from 1 on");
    set("sharp-rings", "4");
    await settle();
    await press('[data-sharp="start"]');
    expect(asked().analysis).toEqual({ kind: "sharp_crack", of: "face", normal: [0, 1, 0], growth: { away_from: [1, 2, 3] }, is_half: true, is_plane_stress: false, rings: 4, is_along: false });
    set("sharp-grows", "along");
    set("sharp-model", "whole");
    set("sharp-state", "stress");
    await settle();
    expect(shell.facts.mock.lastCall![2].analysis).toMatchObject({ growth: { along: [1, 2, 3] }, is_half: false, is_plane_stress: true });
  });

  it("says before the start what the mesh shows, what the work needs and what is missing", async () => {
    const found = ["The front has 5 corner nodes.", "The work needs about 2.0 GB of memory."];
    const facts = vi.fn(async (): Promise<Facts> => ({ analyses: [{ key: "j", name: "J", missing: ["Say whether this is a half model."] }], asks: [], corrections: [], found }));
    const { press } = panelOf(MESH, { facts });
    await press('[data-select="invert"]');
    expect(said("found")).toBe(found.join(" "));
    expect(said("missing")).toBe("No J: Say whether this is a half model.");
    expect(canStart()).toBe(false);
  });

  it("along the front is for the step on the screen, and goes to a chart of its own", async () => {
    const along = seriesOf("J and K along the front", {
      status: "trial",
      reasons: ["Not yet compared."],
      across: 0,
      columns: [{ name: "place along the front", unit: "mm", is_place: false, ends: null, status: null, is_drawn: false, is_dots: false }, { name: "J", unit: "kJ/m²", is_place: false, ends: null, status: null, is_drawn: true, is_dots: false }],
      rows: [{ step: null, time: null, values: [0, 3] }, { step: null, time: null, values: [1, 4] }],
    });
    const { press, set, shell, get } = panelOf(MESH, { question: vi.fn(async () => along) });
    await press('[data-select="invert"]');
    set("sharp-give", "along");
    expect(get('[data-result-control="sharp-steps"]').closest("label")!.hidden).toBe(true);
    await settle();
    await press('[data-sharp="start"]');
    expect((shell.question.mock.lastCall as unknown as [string, string, Question])[2]).toMatchObject({ analysis: { is_along: true }, steps: [5] });
    expect(get("figcaption").textContent).toBe("J [trial]: J and K along the front");
    expect(get("[data-curve-reasons]").textContent).toBe("Trial. Not yet compared.");
    // It has no steps, so no toughness follows from it.
    expect(get<HTMLSelectElement>('[data-result-control="jic-j"]').options).toHaveLength(1);
  });
});

describe("J of a crack without sharp faces", () => {
  const said = (what: string): string => document.querySelector(`[data-far-${what}]`)!.textContent!;

  it("is for the crack that is picked in the list, and leaves open what nobody has said", async () => {
    const { press, set, shell, get } = panelOf();
    await settle();
    expect(said("about")).toBe('Pick a crack in the list of "Cracks" above.');
    set("crack-where", "above");
    set("crack-limit", "0.8");
    await press('[data-crack="find"]');
    expect(said("about")).toContain("Pick a crack");
    const row = get<HTMLButtonElement>("[data-crack-row]");
    const element = Number(row.dataset["crackRow"]);
    row.click();
    await settle();
    expect(said("crack")).toBe('For No. 1 of step 5, as picked in "Cracks".');
    await press('[data-far="start"]');
    const asked = (): Question => shell.question.mock.lastCall![2];
    expect(asked()).toEqual({
      analysis: { kind: "far_crack", cracks: shell.cracks.mock.lastCall![2], crack: { step: 5, element }, growth: null, is_half: null, is_plane_stress: null, distances: 6, farthest: null, is_by_distance: false },
      nodes: null,
      elements: null,
      steps: null,
      given: {},
    });
    set("far-growth", "1 0");
    expect(said("about")).toContain("needs three numbers");
    set("far-growth", "0.8 0.6 0");
    set("far-model", "half");
    set("far-state", "strain");
    set("far-farthest", "2.5");
    set("far-distances", "2");
    expect(said("about")).toContain("needs a whole number from 3 on");
    set("far-distances", "4");
    set("far-give", "distances");
    await settle();
    await press('[data-far="start"]');
    expect(asked()).toMatchObject({ analysis: { growth: [0.8, 0.6, 0], is_half: true, is_plane_stress: false, distances: 4, farthest: 2.5, is_by_distance: true }, steps: [5] });
    // Without the list there is no crack.
    await press('[data-crack="clear"]');
    expect(said("about")).toContain("Pick a crack");
  });
});

describe("toughness JIc", () => {
  const said = (what: string): string => document.querySelector(`[data-jic-${what}]`)!.textContent!;
  const canStart = (): boolean => !document.querySelector<HTMLButtonElement>('[data-jic="start"]')!.disabled;
  const SPECIMEN = { "jic-holds": "only_tearing", "jic-kind": "compact", "jic-width": "50", "jic-a0": "27.5", "jic-thickness": "25", "jic-net": "20", "jic-length-unit": "mm", "jic-yield": "450", "jic-ultimate": "550", "jic-strength-unit": "MPa", "jic-young": "200", "jic-young-unit": "GPa", "jic-poisson": "0.3", "jic-fronts": "uniform" };

  async function withCurves(change: Partial<AnalysisShell> = {}) {
    const all = panelOf(MESH, change);
    await settle();
    // The followed cracks: a table of all, and the longest one.
    await all.press('[data-crack="follow"]');
    const fill = (inputs: Record<string, string>): void => Object.entries(inputs).forEach(([id, value]) => all.set(id, value));
    return { ...all, fill };
  }

  it("names all that is missing, and fills nothing in", async () => {
    const { set, get, fill } = await withCurves();
    expect(said("about")).toContain("Follow a crack");
    set("jic-from", "growth");
    const text = said("about");
    for (const word of ["J;", "Extension of the crack", "The extension holds", "Specimen", "Width W", "a0", "Unit of the strengths", "Unit of E", "Poisson", "Crack front"]) expect(text).toContain(word);
    const inputs = [...get('[aria-label="Toughness JIc"]').querySelectorAll<HTMLInputElement>(".nw-control")].filter((one) => !one.closest("[hidden]"));
    expect(inputs.filter(({ value }) => value !== "").map((one) => one.dataset["resultControl"])).toEqual(["jic-from"]);
    fill(SPECIMEN);
    expect(said("about")).toBe("Still missing: J; Extension of the crack.");
    set("jic-fronts", "at");
    set("jic-first", "1 2 3");
    expect(said("about")).toContain("nine numbers or more");
    expect(canStart()).toBe(false);
  });

  it("sends the chosen columns with their units, and shows the toughness with its checks", async () => {
    const failed = toughnessOf({ singles: [{ name: "JQ", unit: "kJ/m²", value: 111.7 }, { name: "JIc", unit: "kJ/m²", value: null }], checks: [{ rule: "rule of the size", holds: false, text: "A thickness above 2 mm: 1 mm." }, { rule: "rule of the data", holds: true, text: "At least 5 points: 7." }] });
    const toughness = vi.fn(async (_question: ToughnessAsked) => [failed]);
    const { set, get, press, fill } = await withCurves({ toughness });
    set("jic-from", "growth");
    fill(SPECIMEN);
    set("jic-j", "2 0");
    set("jic-extension", "1 3");
    set("jic-extension-unit", "mm");
    expect([said("about"), canStart()]).toEqual(["", true]);
    await press('[data-jic="start"]');
    const asked = toughness.mock.lastCall![0];
    expect(asked.tables.map(({ title }) => title)).toEqual(["crack 2", "cracks"]);
    expect(asked).toMatchObject({
      curve: { from: "growth", j: { table: 0, column: 0, unit: null }, extension: { table: 1, column: 3, unit: "mm" } },
      extension: "only_tearing",
      before_maximum: null,
      specimen: { kind: "compact", width: 50, crack: 27.5, thickness: 25, net_thickness: 20, unit: "mm" },
      metal: { yield_strength: 450, ultimate_strength: 550, unit: "MPa", young: 200, young_unit: "GPa", poisson: 0.3 },
      fronts: "uniform",
    });
    expect(said("news")).toContain("There is no JIc.");
    expect(get("[data-curve-singles]").textContent).toBe("JQ 111.7 kJ/m²; no JIc [trial]");
    expect(get("[data-curve-failed]").textContent).toBe("Fails: A thickness above 2 mm: 1 mm. (rule of the size)");
    const checks = get<HTMLDetailsElement>("[data-curve-checks]");
    expect([checks.open, checks.querySelector("summary")!.textContent]).toEqual([false, "Checks: 1 of 2 hold"]);
  });

  it("takes the number back when an input changes or its curve goes", async () => {
    const { set, press, fill } = await withCurves();
    set("jic-from", "growth");
    fill({ ...SPECIMEN, "jic-j": "1 0", "jic-extension": "2 0" });
    await press('[data-jic="start"]');
    expect(said("news")).toContain("JIc is");
    set("jic-yield", "900");
    expect(said("news")).toBe("");
    await press('[data-jic="start"]');
    expect(said("news")).toContain("JIc is");
    await press('[data-curve="remove"]');
    expect(said("news")).toBe("");
  });

  it("does not put the answer to earlier inputs beside new ones", async () => {
    let finish = (_all: Series[]): void => undefined;
    const toughness = vi.fn(async () => new Promise<Series[]>((resolve) => (finish = resolve)));
    const { set, press, fill } = await withCurves({ toughness });
    set("jic-from", "growth");
    fill({ ...SPECIMEN, "jic-j": "1 0", "jic-extension": "2 0" });
    await press('[data-jic="start"]');
    set("jic-yield", "500");
    finish([toughnessOf()]);
    await settle();
    expect(said("news")).toBe('The inputs have changed. The answer to the earlier ones is in "Curves over time": JIc from J.');
  });

  it("draws each construction in a chart of its own, with a title of its own", async () => {
    const toughness = vi.fn(async () => [toughnessOf()]);
    const { set, press, fill, panel } = await withCurves({ toughness });
    set("jic-from", "growth");
    fill({ ...SPECIMEN, "jic-j": "1 0", "jic-extension": "2 0" });
    await press('[data-jic="start"]');
    toughness.mockResolvedValue([toughnessOf({ singles: [{ name: "JIc", unit: "kJ/m²", value: 50 }] })]);
    set("jic-yield", "300");
    await press('[data-jic="start"]');
    expect(said("news")).toContain('JIc is 50 kJ/m². The checks, the reasons and the curve are in "Curves over time": JIc from J (2).');
    const charts = [...panel.root.querySelectorAll(".nw-chart")].filter((one) => one.textContent!.includes("construction line"));
    expect(charts.map((one) => one.querySelectorAll(".nw-chart__legend li").length)).toEqual([LINES.length, LINES.length]);
    expect(charts.map((one) => one.textContent!.includes("JIc from J (2)"))).toEqual([false, true]);
  });

  it("draws the whole construction, whatever other charts have", async () => {
    const { set, press, fill, get, panel } = await withCurves();
    set("jic-from", "growth");
    fill({ ...SPECIMEN, "jic-j": "1 0", "jic-extension": "2 0" });
    await press('[data-jic="start"]');
    expect(said("news")).toContain("Trial: JIc is 111.7 kJ/m²");
    const charts = [...panel.root.querySelectorAll(".nw-chart")];
    const chart = charts.find((one) => one.textContent!.includes("construction line"))!;
    expect([...chart.querySelectorAll(".nw-chart__legend li")].map((one) => one.textContent)).toEqual(LINES.map((name) => `${name} [trial]`));
    // A dot for each point, and one for each of both in the legend.
    expect(chart.querySelectorAll("circle.nw-chart__dot[r='3']")).toHaveLength(4);
    const results = get('[data-curve-singles]').parentElement!;
    expect(results.querySelector("[data-curve-ends]")!.textContent).toBe("");
    // Its lines are no curves to compute another toughness from.
    expect(get<HTMLSelectElement>('[data-result-control="jic-j"]').textContent).not.toContain("construction line");
  });

  it("takes force, displacement and the crack of each step, and forgets a curve that is removed", async () => {
    const { set, press, fill, shell, get } = await withCurves();
    set("jic-from", "test");
    fill({ ...SPECIMEN, "jic-force": "1 3", "jic-displacement": "2 0", "jic-crack": "2 1", "jic-displacement-unit": "mm", "jic-crack-unit": "mm", "jic-crack-as": "extension", "jic-stiffness": "young", "jic-force-times": "2" });
    expect(said("about")).toBe("");
    await press('[data-jic="start"]');
    expect(shell.toughness.mock.lastCall![0].curve).toEqual({ from: "test", force: { table: 0, column: 3, unit: null }, displacement: { table: 1, column: 0, unit: "mm" }, crack: { table: 1, column: 1, unit: "mm" }, crack_as: "extension", force_times: 2, displacement_times: 1, stiffness: "young" });
    // The table of the force goes, and the others keep their columns.
    await press('[data-curve="remove"]');
    expect(get<HTMLSelectElement>('[data-result-control="jic-force"]').value).toBe("");
    expect(get<HTMLSelectElement>('[data-result-control="jic-displacement"]').value).toBe("2 0");
    expect(said("about")).toBe("Still missing: Force on the specimen.");
  });

  it("says why there is none", async () => {
    const toughness = vi.fn(async (): Promise<Series[]> => {
      throw new Error("These two curves have no step with both numbers.");
    });
    const { set, press, fill } = await withCurves({ toughness });
    set("jic-from", "growth");
    fill({ ...SPECIMEN, "jic-j": "1 0", "jic-extension": "2 0" });
    await press('[data-jic="start"]');
    expect([said("news"), canStart()]).toEqual(["These two curves have no step with both numbers.", true]);
  });
});
