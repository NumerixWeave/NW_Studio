/** Numbers that an analysis draws in place of a field: the difference of two runs, and the error of the mesh. */

import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AnalysisShell, Ask, BothAt, CompareAsked, CompareFacts, CompareFound, CurveProgress, MeshErrorAsked, MeshErrorFound, Row, RunKey, Series } from "../../src/platform/run_analysis.ts";
import type { Cut, Overview, ResultShell, Wanted } from "../../src/platform/run_results.ts";
import type { Answered } from "../../src/workflows/analysis_given.ts";
import type { Texts } from "../../src/workflows/result_saving.ts";
import { COLOURS, mountResultView, SIGNED_COLOURS, type Picture, type Spot } from "../../src/workflows/result_view.ts";

const settle = async (): Promise<void> => {
  for (let n = 0; n < 4; n++) await new Promise((resolve) => setTimeout(resolve, 0));
};

function numbersOf(low: number, high: number): ArrayBuffer {
  const bytes = new ArrayBuffer(36);
  new Float32Array(bytes).set([0, low, 0, high, 0, low, high, high, low]);
  new Uint32Array(bytes, 0, 1).set([0]);
  new Uint32Array(bytes, 8, 1).set([3]);
  new Uint32Array(bytes, 16, 1).set([7]);
  return bytes;
}

/** 200 numbers up to 4, and beyond them two of a tip. */
function withATip(isSigned: boolean): ArrayBuffer {
  const values = Array.from({ length: 200 }, (_, n) => ((n % 4) + 1) * (isSigned && n % 8 > 3 ? -1 : 1));
  [values[0], values[1]] = [100, isSigned ? -222 : 50];
  const bytes = new ArrayBuffer(20 + 4 * values.length);
  new Float32Array(bytes).set([0, Math.min(...values), 0, 100, 0, ...values]);
  return bytes;
}

function surfaceOf(): ArrayBuffer {
  const bytes = new ArrayBuffer(28 + 68);
  new Uint32Array(bytes)[0] = 1;
  new Float32Array(bytes).set([0, 0, 0, 1, 1, 0], 1);
  new Float32Array(bytes).set([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0], 7);
  new Uint32Array(bytes).set([7, 10, 11, 12, 13], 19);
  return bytes;
}

const choice = { reduce: "mises" as const, name: "equivalent (von Mises)", unit: "MPa", about: "", can_recover: true };
const FIELD = { at: "element" as const, components: [], unit: "MPa", measure: null, quantity: "stress", choices: [choice], missing: null, points: 8, can_recover: true, why_not: null };
const OWN: Overview = {
  version: "v1", grid: null, elements: 8, nodes: 14, length_unit: "mm", has_regions: true, regions: [[1, 'region 1 "steel"']], node_sets: [], face_sets: [], element_sets: [], has_energies: false, reactions: [], displacements: [],
  steps: [0, 5].map((step) => ({ step, time: step / 10, fields: ["stress"] })),
  fields: { stress: FIELD },
};
const OTHER: Overview = { ...OWN, version: "w2", steps: [0, 4].map((step) => ({ step, time: step / 8, fields: ["stress"] })) };

const row = (values: (number | null)[]): Row => ({ step: null, time: null, values });

function tableOf(title: string, change: Partial<Series> = {}): Series {
  const column = { unit: "MPa", is_place: false, ends: null, status: null, is_drawn: false, is_dots: false };
  return {
    title, status: "estimate", notes: [], reasons: [], singles: [], checks: [], compared: [], across: null, time_name: "time",
    columns: [{ ...column, name: "element", is_place: true }, { ...column, name: "difference" }],
    rows: [row([12345678, 2.5])],
    ...change,
  };
}

function foundOf(step: number, change: Partial<CompareFound> = {}): CompareFound {
  return {
    title: 'Difference of stress to run "B"', step, time: step / 10, other_step: 4, other_time: 0.5, steps: [0, 5], is_same_mesh: false, unit: "MPa",
    summary: { compared: 6, outside: 2, eroded: 0, crack: 1, empty: 0, small: 0, mean: 0.5, mean_square: 1.5, relative: 3, own_mean: 10, other_mean: 9.5, ends: [-1, 3], ends_at: [3, 7] },
    largest: tableOf("largest differences"), doubts: ["Read through shape functions."], notes: ["This run less the other one."],
    ...change,
  };
}

function errorOf(step: number): MeshErrorFound {
  return {
    step, time: 0, steps: [0, 5], relative: 12, aim: 5, unit: "√J", name: "energy norm of the error", error: 0.12, stress: 1, elements: 8, holders: 2, holders_volume: 0.1, too_large: 5,
    largest: tableOf("largest errors of the mesh"), doubts: ["It is not a bound."], notes: ["Volumes are those before any displacement."],
  };
}

async function viewOf(change: Partial<AnalysisShell> = {}, other: Overview = OTHER) {
  const shell = {
    open: vi.fn(async (id: string) => (id === "r1" ? OWN : other)),
    surface: vi.fn(async (_run: string, _version: string, _cut: Cut | null, _eroded: number | null) => surfaceOf()),
    numbers: vi.fn(async (_run: string, _version: string, _wanted: Wanted) => numbersOf(1, 4)),
    probe: vi.fn(async () => ({ value: 2.5, components: [2.5], points: 1, mean: "none", at_points: null, is_eroded: false })),
    close: vi.fn(async () => undefined),
  };
  const analysis = {
    facts: vi.fn(async () => ({ analyses: [{ key: "a", name: "error of the mesh", missing: [] }], asks: [], corrections: [], found: [] })),
    size: vi.fn(async () => 1),
    stop: vi.fn(async () => undefined),
    compareFacts: vi.fn(async (_run: RunKey, _other: RunKey, _asked: CompareAsked): Promise<CompareFacts> => ({ own: [], other: [] })),
    compareStep: vi.fn(async (_run: RunKey, _other: RunKey, _asked: CompareAsked, step: number) => foundOf(step)),
    compareNumbers: vi.fn(async (_run: RunKey, _other: RunKey, _asked: CompareAsked, _wanted: Wanted) => numbersOf(-1, 3)),
    compareAt: vi.fn(async () => [{ region: null, own: 5, other: 3, gap: null } as BothAt]),
    compareSize: vi.fn(async () => 100),
    compareSeries: vi.fn(async (_run: RunKey, _other: RunKey, _asked: CompareAsked, _of: unknown, _hear: (progress: CurveProgress) => void) => tableOf("difference over time", { rows: [{ step: 0, time: 0, values: [1, 2] }] })),
    meshErrorStep: vi.fn(async (_run: string, _version: string, _asked: MeshErrorAsked, step: number) => errorOf(step)),
    meshErrorNumbers: vi.fn(async (_run: string, _version: string, _asked: MeshErrorAsked, _shown: string, _wanted: Wanted) => numbersOf(0, 2)),
    meshErrorAt: vi.fn(async () => [0.05, 1.7]),
    ...change,
  };
  let click: (spot: Spot) => void = () => {};
  const picture = {
    useColours: vi.fn(), showLines: vi.fn(), showSurface: vi.fn(), showLayer: vi.fn(), mark: vi.fn(), highlight: vi.fn(() => true), outline: vi.fn(), drawInside: vi.fn(),
    onPick: (listener: (spot: Spot) => void) => void (click = listener),
    whole: vi.fn(),
    frame: vi.fn((times: number) => ({ width: 100 * times, height: 50 * times, ratio: times })),
    png: vi.fn(async (_frame: unknown, _texts: Texts, _withMark: boolean) => new Uint8Array([1])),
    look: vi.fn(),
    destroy: vi.fn(),
  };
  const answered: Answered = new Map();
  const host = document.createElement("div");
  document.body.append(host);
  const close = mountResultView(host, {
    shell: shell as unknown as ResultShell,
    analysis: analysis as unknown as AnalysisShell,
    pictures: { file: vi.fn(async (name: string) => ({ id: 4, name })), folder: vi.fn(async () => ({ id: 5, name: "film" })), write: vi.fn(async () => "p.png") },
    blender: { setup: vi.fn() } as never,
    runId: "r1",
    answered,
    others: vi.fn(async () => [{ id: "r2", name: "B" }]),
    draw: async () => picture as unknown as Picture,
  });
  await settle();
  const get = <T extends HTMLElement>(selector: string): T => host.querySelector<T>(selector)!;
  const set = async (id: string, value: string, event = "change"): Promise<void> => {
    const control = get<HTMLInputElement>(`[data-result-control="${id}"]`);
    control.value = value;
    control.dispatchEvent(new Event(event, { bubbles: true }));
    await settle();
  };
  const press = async (selector: string): Promise<void> => {
    get(selector).click();
    await settle();
  };
  get<HTMLDetailsElement>("[data-result-analysis]").open = true;
  await settle();
  const pick = async (): Promise<void> => {
    click({ face: 0, point: [0.1, 0.1, 0] });
    await settle();
  };
  return { answered, shell, analysis, picture, host, close, get, set, press, pick, status: () => get(".nw-results__status").textContent! };
}

type View = Awaited<ReturnType<typeof viewOf>>;

async function compared(change: Partial<AnalysisShell> = {}, other: Overview = OTHER): Promise<View> {
  const view = await viewOf(change, other);
  await view.set("compare-run", "r2");
  await view.press('[data-compare="show"]');
  return view;
}

const range = ({ picture }: View): unknown[] => picture.showSurface.mock.lastCall!.slice(2);

afterEach(() => document.body.replaceChildren());

describe("the difference to another run", () => {
  it("is drawn with colours around zero, and said to be one", async () => {
    const view = await compared();
    const { analysis, picture, status, get } = view;
    expect(analysis.compareStep.mock.lastCall).toEqual([
      { id: "r1", version: "v1" },
      { id: "r2", version: "w2" },
      { field: "stress", reduce: "mises", over: "mean", recovered: false, other_field: "stress", matching: "time", is_relative: false, is_agreed: false, given: {}, other_given: {}, other_name: "B" },
      5,
    ]);
    expect(range(view)).toEqual([-3, 3]);
    expect(picture.useColours).toHaveBeenLastCalledWith(SIGNED_COLOURS);
    expect(status()).toContain('Difference of stress to run "B", step 5');
    expect(status()).toContain('Step 5 (time 0.5) less step 4 (time 0.5) of "B"');
    expect(status()).toContain("Highest of the whole part, also inside it: 3 MPa at element 7; lowest: -1 MPa at element 3.");
    expect(status()).toContain("2 outside of the other body, 1 on a crack of the other run");
    expect(status()).toContain("Read through shape functions.");
    expect(get("[data-compare-summary]").textContent).toContain("root mean square 1.5 MPa, which is 3 %");
    expect(get('[aria-label="Compare with another run"] table').textContent).toContain("12345678");
    // Blender would draw the field under the name of the difference.
    expect(get("[data-result-blender]").hidden).toBe(true);
  });

  it("follows the steps and a cut, and is computed once for each step", async () => {
    const { analysis, set } = await compared();
    await set("cut", "0");
    expect(analysis.compareStep).toHaveBeenCalledTimes(1);
    expect(analysis.compareNumbers.mock.lastCall![3].cut).toMatchObject({ axis: 0 });
    await set("step", "0", "input");
    expect(analysis.compareStep.mock.lastCall![3]).toBe(0);
  });

  it("keeps zero in the middle of a range that the user sets", async () => {
    const view = await compared();
    await view.set("high", "2");
    expect(range(view)).toEqual([-2, 2]);
    await view.set("low", "-5");
    expect(range(view)).toEqual([-5, 5]);
    // Zero as an end would get a colour of the ends.
    for (const id of ["low", "high"]) {
      await view.set(id, "0");
      expect(range(view)).toEqual([-5, 5]);
      expect(view.status()).toContain("cannot end at 0");
    }
  });

  it("has colours for most of the part, not for a few large values at a crack tip", async () => {
    const view = await compared({ compareNumbers: vi.fn(async () => withATip(true)) });
    expect(range(view)).toEqual([-4, 4]);
    const words = "The colours end at ±4 MPa; 1 % of the drawn values lie beyond, down to -222 MPa and up to 100 MPa, in the colours of the ends.";
    expect(view.status()).toContain(words);
    await view.press('[data-result-save="one"]');
    expect(view.picture.png.mock.lastCall![1].caption).toContain(words);
    await view.press('[data-result-save="all"]');
    expect(view.picture.png.mock.lastCall![1]).toMatchObject({ high: "4 MPa", caption: expect.stringContaining(words) });
    await view.press("[data-result-full]");
    expect(range(view)).toEqual([-222, 222]);
    expect(view.status()).not.toContain("The colours end");
    await view.press("[data-result-full]");
    expect(range(view)).toEqual([-4, 4]);
    // The field itself keeps all of its range.
    view.shell.numbers.mockImplementation(async () => withATip(true));
    await view.press('[data-compare="show"]');
    expect(range(view)).toEqual([-222, 100]);
    expect(view.get("[data-result-full]").hidden).toBe(true);
    expect(view.status()).not.toContain("The colours end");
  });

  it("goes away with the field shown again", async () => {
    const view = await compared();
    await view.press('[data-compare="show"]');
    expect(range(view)).toEqual([1, 4]);
    expect(view.picture.useColours).toHaveBeenLastCalledWith(COLOURS);
    expect(view.status()).toContain("Stress, equivalent (von Mises), step 5");
    expect(view.get("[data-compare-summary]")).toBeNull();
    expect(view.get("[data-result-blender]").hidden).toBe(false);
  });

  it("changes with the way of matching and with percent", async () => {
    const { analysis, set, status } = await compared();
    await set("compare-steps", "4");
    expect(analysis.compareStep.mock.lastCall![2].matching).toEqual({ step: 4 });
    await set("compare-as", "relative");
    expect(analysis.compareStep.mock.lastCall![2].is_relative).toBe(true);
    expect(status()).toContain("3 % at element 7");
  });

  it("offers no match by time when a run names none", async () => {
    const { analysis, get } = await compared({}, { ...OTHER, steps: OTHER.steps.map((step) => ({ ...step, time: null })) });
    expect([...get<HTMLSelectElement>('[data-result-control="compare-steps"]').options].map(({ value }) => value)).toEqual(["number", "0", "4"]);
    expect(analysis.compareStep.mock.lastCall![2].matching).toBe("number");
  });

  it("asks about what only one run names, and shows no field under its name meanwhile", async () => {
    const compareStep = vi.fn(async (_run: RunKey, _other: RunKey, asked: CompareAsked, step: number) => {
      if (!asked.is_agreed) throw new Error("Only one of the two runs names the kind of the shear strain. Say that it is the same in both.");
      return foundOf(step);
    });
    const { get, press, status } = await compared({ compareStep });
    const agreed = get<HTMLInputElement>('[data-result-control="compare-agreed"]');
    expect(agreed.parentElement!.hidden).toBe(false);
    expect(status()).toContain("Only one of the two runs");
    expect(get(".nw-results__canvas").hidden).toBe(true);
    await press('[data-result-control="compare-agreed"]');
    expect(get(".nw-results__canvas").hidden).toBe(false);
    expect(status()).toContain("Difference of stress");
  });

  const units = (is_needed: boolean): Ask => ({ what: { kind: "units" }, label: "Units of the run", choices: [["m, kg, s", "m, kg, s"], ["mm, t, s", "mm, t, s"]], units: [], about: "The run names no unit.", said: null, is_needed });
  const answer = (view: View, name: string, legend: string): HTMLSelectElement => {
    const forms = [...view.get(`[aria-label="${name}"]`).querySelectorAll("fieldset")];
    return forms.find((form) => form.querySelector("legend")!.textContent === legend)!.querySelector("select")!;
  };
  const say = async (control: HTMLSelectElement, value: string): Promise<void> => {
    control.value = value;
    control.dispatchEvent(new Event("change", { bubbles: true }));
    await settle();
  };

  it("asks once about the units of each run, also for the error of the mesh", async () => {
    const compareFacts = vi.fn(async (_run: RunKey, _other: RunKey, asked: CompareAsked) => ({ own: [units(false)], other: [units(asked.given.units !== undefined && asked.other_given.units === undefined)] }));
    const view = await compared({ compareFacts, facts: vi.fn(async () => ({ analyses: [], asks: [units(false)], corrections: [], found: [] })) });
    const compare = "Compare with another run";
    await say(answer(view, compare, "About this run"), "m, kg, s");
    expect(view.analysis.compareStep.mock.lastCall![2]).toMatchObject({ given: { units: "m, kg, s" }, other_given: {} });
    // The same answer counts for the error of the mesh, and stands there.
    expect(answer(view, "Error of the mesh", "About the run").value).toBe("m, kg, s");
    expect(answer(view, compare, "About the other run").closest(".nw-analysis__ask")!.textContent).toContain("Units of the run (needed)");
    await say(answer(view, compare, "About the other run"), "mm, t, s");
    expect(view.analysis.compareStep.mock.lastCall![2]).toMatchObject({ given: { units: "m, kg, s" }, other_given: { units: "mm, t, s" } });
    await view.press('[data-mesh-error="show"]');
    expect(view.analysis.meshErrorStep.mock.lastCall![2].given).toEqual({ units: "m, kg, s" });
    // The other run is chosen again, or opened itself: it is not asked again.
    await view.set("compare-run", "");
    await view.set("compare-run", "r2");
    expect(answer(view, compare, "About the other run").value).toBe("mm, t, s");
    const answered = view.answered.get(JSON.stringify(["r2", "w2"]))!;
    expect([...answered.values()].map(({ value }) => value)).toEqual(["mm, t, s"]);
  });

  it("wants a field when none has the same name", async () => {
    const { analysis, get, set } = await compared({}, { ...OTHER, fields: { sigma: FIELD } });
    expect(analysis.compareStep).not.toHaveBeenCalled();
    expect(get("[data-compare-news]").textContent).toContain('has no field "stress"');
    await set("compare-field", "sigma");
    expect(analysis.compareStep.mock.lastCall![2].other_field).toBe("sigma");
  });

  it("tells both numbers at a clicked place", async () => {
    const { pick, get, analysis } = await compared();
    await pick();
    expect(analysis.compareAt).toHaveBeenLastCalledWith(expect.anything(), expect.anything(), expect.anything(), 5, [7]);
    expect(get("[data-result-value]").textContent).toBe("Element 7, step 5: difference 2 MPa; this run 5 MPa, the other 3 MPa.");
  });

  it("names the regions that meet at a clicked node", async () => {
    const compareAt = vi.fn(async (): Promise<BothAt[]> => [{ region: 1, own: 5, other: 3, gap: null }, { region: -1, own: 5, other: null, gap: "it lies outside of the other body" }]);
    const { pick, get } = await compared({ compareAt });
    await pick();
    expect(get("[data-result-value]").textContent).toBe('Element 7, step 5: in region 1 "steel" difference 2 MPa; this run 5 MPa, the other 3 MPa; in the elements without a region no difference, because it lies outside of the other body; this run 5 MPa, the other no number.');
  });

  it("is in a saved picture with what one has to know", async () => {
    const { press, picture } = await compared();
    await press('[data-result-save="one"]');
    const texts = picture.png.mock.lastCall![1];
    expect([texts.low, texts.high]).toEqual(["-3 MPa", "3 MPa"]);
    expect(texts.caption).toContain('Difference of stress to run "B", step 5');
    expect(texts.caption).toContain("Read through shape functions.");
  });

  it("goes over all steps into the curves, and so does a curve of the other run", async () => {
    const { press, analysis, get, set } = await compared();
    await press('[data-compare="all"]');
    expect(analysis.compareSeries.mock.lastCall![3]).toBeNull();
    expect(get("[data-compare-news]").textContent).toContain('"Curves over time": difference over time');
    expect(get('[aria-label="Curves over time"]').textContent).toContain("difference over time");
    await press('[data-compare="curve"]');
    expect(analysis.compareSeries.mock.lastCall![3]).toBe("whole");
    await set("compare-of", "selection");
    await press('[data-compare="curve"]');
    expect(get("[data-compare-news]").textContent).toBe("Select something above.");
  });

  it("asks before it reads much", async () => {
    const { press, analysis, get } = await compared({ compareSize: vi.fn(async () => 5e9) });
    await press('[data-compare="all"]');
    expect(analysis.compareSeries).not.toHaveBeenCalled();
    expect(get("[data-compare-news]").textContent).toContain("5.0 GB");
    expect(get('[data-compare="all"]').textContent).toBe("Read it");
    await press('[data-compare="all"]');
    expect(analysis.compareSeries).toHaveBeenCalledOnce();
  });
});

describe("the error of the mesh", () => {
  it("is drawn by element, with its doubts and the hint", async () => {
    const view = await viewOf();
    const { press, analysis, picture, get, status, pick } = view;
    await press('[data-mesh-error="show"]');
    expect(analysis.meshErrorStep.mock.lastCall!.slice(2)).toEqual([{ analysis: { kind: "mesh_error", norm: "energy" }, given: {}, aim: 5 }, 5]);
    expect(range(view)).toEqual([0, 2]);
    expect(picture.useColours).toHaveBeenLastCalledWith(COLOURS);
    expect(status()).toContain("Estimated error of the stress in the whole part: 12 %. It is not a bound.");
    expect(get("[data-mesh-error-summary]").textContent).toContain("For 5 %, 5 elements should be smaller");
    await pick();
    expect(get("[data-result-value]").textContent).toBe("Element 7, step 5: energy norm of the error 0.05 √J; for the wanted error it should be 1.7 times finer.");
  });

  it("has colours for most of the part too", async () => {
    const view = await viewOf({ meshErrorNumbers: vi.fn(async () => withATip(false)) });
    await view.press('[data-mesh-error="show"]');
    expect(range(view)).toEqual([1, 4]);
    expect(view.status()).toContain("The colours end at 1 √J and 4 √J; 1 % of the drawn values lie beyond, up to 100 √J");
  });

  it("says in a saved picture what the user has typed", async () => {
    const typed = "From the user, not from the run: Young's modulus 210 GPa.";
    const { press, picture } = await viewOf({ meshErrorStep: vi.fn(async (_run: string, _version: string, _asked: MeshErrorAsked, step: number) => ({ ...errorOf(step), doubts: ["It is not a bound.", typed] })) });
    await press('[data-mesh-error="show"]');
    await press('[data-result-save="one"]');
    expect(picture.png.mock.lastCall![1].caption).toContain(typed);
  });

  it("follows the wanted error, the norm and the map", async () => {
    const { press, set, analysis, get } = await viewOf();
    await press('[data-mesh-error="show"]');
    await set("mesh-error-aim", "2");
    expect(analysis.meshErrorStep.mock.lastCall![2].aim).toBe(2);
    await set("mesh-error-norm", "plain");
    expect(analysis.meshErrorStep.mock.lastCall![2].analysis.norm).toBe("plain");
    await set("mesh-error-as", "finer");
    expect(analysis.meshErrorNumbers.mock.lastCall![3]).toBe("finer");
    await set("mesh-error-aim", "0");
    expect(get("[data-mesh-error-step]").textContent).toContain("above 0");
  });

  it("gives the picture to the difference, and an element is no place of recovered values", async () => {
    const { press, set, get, pick, analysis } = await viewOf();
    await set("recovery", "spr");
    await press('[data-mesh-error="show"]');
    await pick();
    // Element 7 would be read as node 7.
    expect(get<HTMLButtonElement>('[data-curve="start"]').disabled).toBe(true);
    await set("compare-run", "r2");
    await press('[data-compare="show"]');
    expect(analysis.compareStep.mock.lastCall![2].recovered).toBe(true);
    expect(get('[data-mesh-error="show"]').textContent).toBe("Show the error in this step");
    expect(get("[data-mesh-error-summary]")).toBeNull();
  });
});

it("keeps units and names of runs in the head of a table as they are", () => {
  const css = readFileSync("src/components.css", "utf8");
  const heads = [...css.matchAll(/([^{}]*\.nw-table th[^{}]*)\{([^}]*)\}/g)].map(([, , rules]) => rules!);
  expect(heads.length).toBeGreaterThan(0);
  expect(heads.join("")).not.toContain("text-transform");
  // A long reason beside a number of the solver is read without scrolling.
  expect(css).toMatch(/\[data-curve-compared\] td:last-child \{[^}]*white-space: normal/);
});
