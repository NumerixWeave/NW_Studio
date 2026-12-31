import { afterEach, describe, expect, it, vi } from "vitest";
import {
  cellOfLayer,
  firstField,
  readNumbers,
  readSurface,
  type Choice,
  type Cut,
  type Overview,
  type Probe,
  type Recovered,
  type Reduce,
  type ResultShell,
  type ShiftOf,
  type Wanted,
} from "../../src/platform/run_results.ts";
import type { AnalysisShell, Seen, Selection, Series } from "../../src/platform/run_analysis.ts";
import { angleFor, titleFrom, type Asked, type BlenderSetup, type Drawn, type Progress } from "../../src/workflows/result_blender.ts";
import { movedPlaces, onFace, placeOf, suggestedFactor } from "../../src/workflows/result_shape.ts";
import type { Frame, Texts } from "../../src/workflows/result_saving.ts";
import { mountResultView, type Picture, type Spot } from "../../src/workflows/result_view.ts";

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

/** As the shell packs them: [is mean, low, its place, high, its place, numbers…]. */
function numbersOf(values: number[], isMean = false, range = [Math.min(...values), 1, Math.max(...values), 2]): ArrayBuffer {
  const bytes = new ArrayBuffer(20 + 4 * values.length);
  const whole = new Uint32Array(bytes);
  const real = new Float32Array(bytes);
  whole[0] = isMean ? 1 : 0;
  real[1] = range[0]!;
  whole[2] = range[1]!;
  real[3] = range[2]!;
  whole[4] = range[3]!;
  real.set(values, 5);
  return bytes;
}

/** One square of element 7 with the nodes 10 to 13. */
function surfaceOf(): ArrayBuffer {
  const bytes = new ArrayBuffer(28 + 68);
  new Uint32Array(bytes)[0] = 1;
  new Float32Array(bytes).set([0, 0, 0, 1, 1, 0], 1);
  new Float32Array(bytes).set([0, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0], 7);
  new Uint32Array(bytes).set([7, 10, 11, 12, 13], 19);
  return bytes;
}

/** Every corner moves by the same way. */
function shiftOf(by: number[]): ArrayBuffer {
  return new Float32Array([Math.hypot(...by), ...by, ...by, ...by, ...by]).buffer;
}

const choice = (reduce: Reduce, name: string, unit: string | null = null, about = ""): Choice => ({ reduce, name, unit, about, can_recover: true });

const MESH: Overview = {
  version: "v1",
  grid: null,
  elements: 8,
  nodes: 14,
  length_unit: null,
  has_regions: false,
  regions: [],
  node_sets: [],
  face_sets: [],
  element_sets: [],
  has_energies: false,
  reactions: [],
  displacements: [],
  steps: [
    { step: 0, time: 0, fields: ["displacement", "stress"] },
    { step: 5, time: 0.5, fields: ["displacement", "stress"] },
    { step: 10, time: 1, fields: ["displacement"] },
  ],
  fields: {
    displacement: { at: "node", components: [], unit: "mm", measure: null, quantity: null, choices: [choice("length", "length", "mm"), choice({ component: 0 }, "number 1", "mm")], missing: null, points: 1, can_recover: false, why_not: null },
    stress: { at: "element", components: ["xx", "yy"], unit: null, measure: "Cauchy", quantity: null, choices: [choice("mises", "equivalent (von Mises)"), choice({ component: 0 }, "xx"), choice({ component: 1 }, "yy")], missing: null, points: 1, can_recover: false, why_not: null },
  },
};
const GRID: Overview = {
  ...MESH,
  grid: { shape: [2, 3, 5], spacing: [1, 1, 2], origin: [0, 0, 10] },
  steps: [{ step: 0, time: null, fields: ["phase"] }],
  fields: { phase: { at: "cell", components: [], unit: null, measure: null, quantity: null, choices: [choice({ component: 0 }, "")], missing: null, points: 1, can_recover: false, why_not: null } },
};

/** The two later steps say what is eroded. */
const ERODING: Overview = {
  ...MESH,
  steps: MESH.steps.map((step) => ({ ...step, fields: step.step === 0 ? step.fields : [...step.fields, "eroded"] })),
  fields: {
    ...MESH.fields,
    eroded: { at: "element", components: [], unit: null, measure: null, quantity: "eroded", choices: [choice({ component: 0 }, "")], missing: null, points: 1, can_recover: false, why_not: null },
  },
};

const inMpa = (choices: Choice[]): Choice[] => choices.map((one) => ({ ...one, unit: "MPa" }));

/** The stress is at integration points and can be recovered. */
const RECOVERING: Overview = {
  ...ERODING,
  has_regions: true,
  fields: { ...ERODING.fields, stress: { ...MESH.fields.stress!, unit: "MPa", choices: inMpa(MESH.fields.stress!.choices), can_recover: true } },
};

/** Raw values from 1 to 4 in the whole part, recovered ones from 0.5 to 6 on the drawn faces. */
function recoveredOf(marks: number, means: number, neighbours = 0, linear = 0): ArrayBuffer {
  const bytes = new ArrayBuffer(48 + 16);
  const whole = new Uint32Array(bytes);
  whole.set([marks, 0, 3, 0, 5, 0, 10, 0, 12, means, neighbours, linear]);
  const real = new Float32Array(bytes);
  [1, 4, 0.5, 6].forEach((value, n) => (real[1 + 2 * n] = value));
  real.set([0.5, 2, 6, 3], 12);
  return bytes;
}

async function viewOf(overview: Overview, change: Partial<ResultShell> = {}, canDraw = true) {
  const shell = {
    open: vi.fn(async () => overview),
    surface: vi.fn(async (_run: string, _version: string, _cut: Cut | null, _erodedIn: number | null) => surfaceOf()),
    shift: vi.fn(async (_run: string, _version: string, _step: number, _field: string, _of: ShiftOf) => shiftOf([0, 0, 0.01])),
    outline: vi.fn(async (_run: string, _version: string, _cut: Cut | null, _erodedIn: number | null) => new Float32Array([0, 0, 0, 1, 0, 0]).buffer as ArrayBuffer),
    eroded: vi.fn(async (_run: string, _version: string, _step: number) => ({ count: 0, key: "" })),
    numbers: vi.fn(async (_run: string, _version: string, _wanted: Wanted) => numbersOf([1, 2, 3, 4])),
    probe: vi.fn(async (): Promise<Probe> => ({ value: 2.5, components: [2.5], points: 1, mean: "none", at_points: null, is_eroded: false })),
    probeRecovered: vi.fn(async (_run: string, _version: string, _wanted: Wanted, _node: number): Promise<Recovered[]> => []),
    close: vi.fn(async () => undefined),
    ...change,
  };
  let click: (spot: Spot) => void = () => {};
  const picture = {
    useColours: vi.fn(),
    showLines: vi.fn(),
    showSurface: vi.fn(),
    showLayer: vi.fn(),
    mark: vi.fn(),
    highlight: vi.fn((_of: string, _marks: Uint8Array | null) => true),
    outline: vi.fn(),
    drawInside: vi.fn(),
    onPick: (listener: (spot: Spot) => void) => void (click = listener),
    whole: vi.fn(),
    frame: vi.fn((times: number): Frame => ({ width: 100 * times, height: 50 * times, ratio: times })),
    png: vi.fn(async (_frame: Frame, _texts: Texts, _withMark: boolean) => new Uint8Array([1])),
    look: vi.fn(() => ({ position: [0, -5, 0], target: [0, 0, 0], up: [0, 0, 1], angle: 30, background: [0.1, 0.1, 0.1], missing: [0.5, 0.5, 0.5], colours: [[0, 0, 0, 1], [1, 1, 0, 0]] }) as ReturnType<Picture["look"]>),
    destroy: vi.fn(),
  } satisfies Picture;
  const found: BlenderSetup = { blender: "/b", blender_problem: null, nw_blender: "/n", nw_blender_problem: null, has_light: false, has_cutaway: false };
  const blender = {
    setup: vi.fn(async () => found),
    chooseBlender: vi.fn(async () => found),
    chooseNwBlender: vi.fn(async () => found),
    filmFile: vi.fn(async (name: string): Promise<{ id: number; name: string } | null> => ({ id: 6, name: `${name}.mp4` })),
    draw: vi.fn(async (_run: string, _version: string, asked: Asked, _hear: (progress: Progress) => void): Promise<Drawn> => ({ saved: asked.film ? 1 : asked.steps.length, file: "b.png", problem: null, notes: [] })),
    stop: vi.fn(async () => undefined),
    openPage: vi.fn(async (_url: string) => undefined),
  };
  const analysis = {
    select: vi.fn(async (_run: string, _version: string, _selection: Selection, _seen: Seen) => new Uint8Array([4, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1]).buffer),
    size: vi.fn(async () => 1),
    curve: vi.fn(() => new Promise<Series>(() => {})),
    cracks: vi.fn(),
    crackFaces: vi.fn(),
    followCracks: vi.fn(),
    stop: vi.fn(async () => undefined),
    against: vi.fn(),
    tableFile: vi.fn(async () => null),
    save: vi.fn(async () => ""),
    load: vi.fn(async () => null),
  } satisfies AnalysisShell;
  const pictures = {
    file: vi.fn(async (name: string): Promise<{ id: number; name: string } | null> => ({ id: 4, name: `${name}.png` })),
    folder: vi.fn(async (_name: string): Promise<{ id: number; name: string } | null> => ({ id: 5, name: "film" })),
    write: vi.fn(async (_place: number, number: number, _png: Uint8Array) => `p_${number}.png`),
  };
  const host = document.createElement("div");
  document.body.appendChild(host);
  const close = mountResultView(host, {
    shell,
    pictures,
    blender,
    analysis,
    others: vi.fn(async () => []),
    runId: "r1",
    draw: async () => {
      if (!canDraw) throw new Error("This window cannot draw.");
      return picture;
    },
  });
  await settle();
  const get = <T extends HTMLElement>(selector: string): T => host.querySelector<T>(selector)!;
  const set = async (id: string, value: string, event: string): Promise<void> => {
    const control = get<HTMLInputElement>(`[data-result-control="${id}"]`);
    control.value = value;
    control.dispatchEvent(new Event(event, { bubbles: true }));
    await settle();
  };
  const ask = async (place: string): Promise<string> => {
    get<HTMLInputElement>("[data-result-place]").value = place;
    get("form").dispatchEvent(new Event("submit", { cancelable: true }));
    await settle();
    return get("[data-result-value]").textContent!;
  };
  const pick = async (spot: Spot): Promise<void> => {
    click(spot);
    await settle();
  };
  const status = (): string => get(".nw-results__status").textContent!;
  const save = async (which: "one" | "all" | "stop"): Promise<string> => {
    get(`[data-result-save="${which}"]`).click();
    await settle();
    await settle();
    return get("[data-result-saved]").textContent!;
  };
  const openBlender = async (): Promise<void> => {
    const part = get<HTMLDetailsElement>("[data-result-blender]");
    part.open = true;
    await settle();
    await settle();
  };
  const render = async (): Promise<string> => {
    get("[data-result-blender-start]").click();
    await settle();
    return get("[data-blender-news]").textContent!;
  };
  return { shell, picture, pictures, analysis, blender, openBlender, render, save, host, close, get, set, ask, pick, status, last: () => shell.numbers.mock.lastCall![2] };
}

afterEach(() => document.body.replaceChildren());

describe("the field that is shown first", () => {
  const field = (quantity: string | null = null) => ({ ...MESH.fields.displacement!, quantity });

  it("is the displacement, else the stress, else one that people look at", () => {
    const many = { acceleration: field("acceleration"), displacement: field(), internal_force: field("internal_force"), stress: field("stress") };
    expect(firstField(many)).toBe("displacement");
    expect(firstField({ ...many, u: field("displacement") })).toBe("u");
    const { displacement: _, ...others } = many;
    expect(firstField(others)).toBe("stress");
    expect(firstField({ eroded: field("eroded"), internal_force: field(), mass: field("nodal_mass"), peeq: field() })).toBe("peeq");
    expect(firstField({ mass: field() })).toBe("mass");
  });

  it("is drawn and chosen in the list, whose order stays", async () => {
    const steps = MESH.steps.map((step) => ({ ...step, fields: ["acceleration", ...step.fields] }));
    const view = await viewOf({ ...MESH, steps, fields: { acceleration: field("acceleration"), ...MESH.fields } });
    const buttons = [...view.host.querySelectorAll("[data-result-field]")];
    const chosen = buttons.filter((button) => button.getAttribute("aria-pressed") === "true");
    expect([buttons[0]!, ...chosen].map((button) => button.getAttribute("data-result-field"))).toEqual(["acceleration", "displacement"]);
    expect(view.shell.numbers.mock.calls[0]![2].field).toBe("displacement");
  });
});

describe("the bytes of the shell", () => {
  it("are read at the right places", () => {
    const surface = readSurface(surfaceOf());
    expect([...surface.owner, ...surface.nodes]).toEqual([7, 10, 11, 12, 13]);
    expect([...surface.places.slice(6, 9)]).toEqual([1, 1, 0]);
    expect(readNumbers(numbersOf([1, 5], true))).toMatchObject({
      isMean: true,
      range: { low: { value: 1, place: 1 }, high: { value: 5, place: 2 } },
    });
    expect(readNumbers(numbersOf([NaN], false, [NaN, 0, NaN, 0])).range).toBeNull();
  });

  it("name the cell behind a number of a layer", () => {
    expect(cellOfLayer(GRID.grid!, 0, 1, 4)).toEqual([1, 1, 1]);
    expect(cellOfLayer(GRID.grid!, 1, 2, 5)).toEqual([1, 2, 2]);
    expect(cellOfLayer(GRID.grid!, 2, 4, 3)).toEqual([1, 1, 4]);
  });
});

describe("the results of a run", () => {
  it("say where numbers are missing, and tell the step to a screen reader", async () => {
    const bytes = numbersOf([3, NaN], false, [3, 0, 3, 0]);
    new Uint32Array(bytes)[0] = 2;
    const { status, get } = await viewOf(GRID, { numbers: vi.fn(async () => bytes) });
    expect(status()).toContain("All numbers are 3.");
    expect(status()).toContain("left empty");
    expect(get('[data-result-control="layer"]').getAttribute("aria-valuetext")).toBe("Layer 2 of 0 to 4");
  });

  it("say when means are weighted by volume", async () => {
    const bytes = numbersOf([1, 2, 3, 4]);
    new Uint32Array(bytes)[0] = 1 + 4;
    const { status } = await viewOf(MESH, { numbers: vi.fn(async () => bytes) });
    expect(status()).toContain("mean of its integration points, weighted by their volume.");
    expect(status()).not.toContain("Places without");
    new Uint32Array(bytes)[0] = 1 + 4 + 32;
    const partly = await viewOf(MESH, { numbers: vi.fn(async () => bytes) });
    expect(partly.status()).toContain("weighted by their volume where it is known.");
  });

  it("wait with opening until the last closing is done", async () => {
    let done = (): void => {};
    const first = await viewOf(MESH, { close: vi.fn(() => new Promise<undefined>((resolve) => (done = () => resolve(undefined)))) });
    first.close();
    const second = await viewOf(MESH);
    expect(second.shell.open).not.toHaveBeenCalled();
    done();
    await settle();
    expect(second.shell.open).toHaveBeenCalledOnce();
  });

  it("start with the last step of the first field, and say what is seen", async () => {
    const { picture, last, status, shell } = await viewOf(MESH);
    expect(last()).toEqual({ step: 10, field: "displacement", reduce: "length", layer: null, cut: null, without_eroded: false, recovered: false, over: "mean" });
    expect(picture.showSurface).toHaveBeenCalledOnce();
    expect(picture.showSurface.mock.lastCall!.slice(2)).toEqual([1, 4]);
    expect(status()).toContain("Displacement, length, step 10");
    expect(status()).toContain("4 mm at node 2");
    expect(shell.surface).toHaveBeenCalledOnce();
  });

  it("go to a step that has the chosen field, and name means and the measure", async () => {
    const { get, last, status, shell } = await viewOf(MESH, { numbers: vi.fn(async () => numbersOf([1, 2, 3, 4], true)) });
    get('[data-result-field="stress"]').click();
    await settle();
    expect(shell.numbers.mock.lastCall).toEqual(["r1", "v1", { step: 5, field: "stress", reduce: "mises", layer: null, cut: null, without_eroded: false, recovered: false, over: "mean" }]);
    expect(last().reduce).toBe("mises");
    expect(status()).toContain("equivalent (von Mises), Cauchy");
    expect(status()).toContain("mean of its integration points");
    expect(status()).toContain("names no unit");
    expect(shell.surface).toHaveBeenCalledOnce();
  });

  it("show nothing under the name of a step that cannot be read", async () => {
    const { get, set, status, host } = await viewOf(MESH);
    get('[data-result-field="stress"]').click();
    await settle();
    await set("step", "2", "input");
    expect(status()).toBe('Step 10 has no field "stress".');
    expect(get(".nw-results__canvas").hidden).toBe(true);
    await set("step", "1", "input");
    expect(host.querySelector<HTMLElement>(".nw-results__canvas")!.hidden).toBe(false);
  });

  it("read only the last step while the slider moves", async () => {
    const waiting: (() => void)[] = [];
    const numbers = vi.fn(async (_r: string, _v: string, _w: Wanted) => {
      await new Promise<void>((resolve) => waiting.push(resolve));
      return numbersOf([1, 2, 3, 4]);
    });
    const { set, status } = await viewOf(MESH, { numbers });
    await set("step", "0", "input");
    await set("step", "1", "input");
    await set("step", "0", "input");
    waiting.shift()!();
    await settle();
    waiting.shift()!();
    await settle();
    expect(numbers.mock.calls.map((call) => call[2].step)).toEqual([10, 0]);
    expect(status()).toContain("step 0");
  });

  it("keep a range of colours that the user set over the steps, until it is given up", async () => {
    const { set, get, picture, status } = await viewOf(MESH);
    const colours = () => picture.showSurface.mock.lastCall!.slice(2);
    await set("high", "100", "change");
    expect(colours()).toEqual([1, 100]);
    await set("step", "0", "input");
    expect(colours()).toEqual([1, 100]);
    // The lower end first: it stays until the upper one is there.
    await set("low", "200", "change");
    expect(colours()).toEqual([1, 100]);
    expect(status()).toContain("must be below");
    await set("high", "300", "change");
    expect(colours()).toEqual([200, 300]);
    get("[data-result-fit]").click();
    expect(colours()).toEqual([1, 4]);
  });

  it("read the value at a typed place, and follow it to another step", async () => {
    const { ask, set, shell, get } = await viewOf(MESH);
    expect(await ask("12")).toBe("Node 12, step 10: length 2.5 mm.");
    await set("step", "0", "input");
    expect(shell.probe.mock.lastCall!.slice(2)).toEqual([{ step: 0, field: "displacement", reduce: "length", layer: null, cut: null, without_eroded: false, recovered: false, over: "mean" }, [12]]);
    expect(await ask("1.5")).toBe("Type one whole number.");
    await ask("12");
    get('[data-result-field="stress"]').click();
    await settle();
    expect(get("[data-result-value]").textContent).toBe("");
  });

  it("name the components at a place, where the run does", async () => {
    const probe = vi.fn(async (): Promise<Probe> => ({ value: 5, components: [3, null], points: 8, mean: "weighted", at_points: null, is_eroded: false }));
    const { ask, get } = await viewOf(MESH, { probe });
    expect(await ask("12")).toContain("Components: 3, not a number. Means of 8 integration points, weighted by their volume.");
    get('[data-result-field="stress"]').click();
    await settle();
    expect(await ask("7")).toContain("Components: xx 3, yy not a number.");
  });

  it("show invariants with their own unit and note, and the ends at the integration points", async () => {
    const stress = {
      ...MESH.fields.stress!,
      unit: "MPa",
      points: 8,
      can_recover: true,
      choices: [choice("mises", "equivalent (von Mises)", "MPa"), choice({ invariant: "triaxiality" }, "triaxiality", "", "Mean over equivalent."), { ...choice({ invariant: "signed_mises" }, "signed von Mises", "MPa"), can_recover: false }],
    };
    const probe = vi.fn(async (): Promise<Probe> => ({ value: 0.5, components: [3, 4], points: 8, mean: "plain", at_points: [null, 0.75], is_eroded: false }));
    const { get, set, last, status, save, picture, ask } = await viewOf({ ...MESH, fields: { ...MESH.fields, stress } }, { probe });
    get('[data-result-field="stress"]').click();
    await set("part", "1", "change");
    expect(last().reduce).toEqual({ invariant: "triaxiality" });
    expect(status()).toContain("Stress, triaxiality, Cauchy, step 5");
    expect(status()).toContain(": 4 at element 2; lowest: 1 at element 1. Mean over equivalent.");
    expect(status()).not.toContain("names no unit");
    expect(await ask("7")).toBe(
      "Element 7, step 5: triaxiality 0.5. At its 8 integration points it goes from not a number to 0.75. Components: xx 3, yy 4. Means of 8 integration points."
    );
    await set("recovery", "largest", "change");
    expect(last()).toMatchObject({ over: "largest", recovered: false });
    expect(status()).toContain("Cauchy, largest at a point, step 5");
    expect(status()).toContain("the largest number at one of its integration points");
    await save("one");
    expect(picture.png.mock.lastCall![1]).toMatchObject({ high: "4", caption: expect.stringContaining("triaxiality, Cauchy, largest at a point") });
    // A number that jumps is not offered as recovered, and a wish for that waits.
    await set("recovery", "spr", "change");
    expect(last()).toMatchObject({ over: "mean", recovered: true });
    await set("part", "2", "change");
    expect(last()).toMatchObject({ recovered: false });
    expect([...get<HTMLSelectElement>('[data-result-control="recovery"]').options].map((one) => one.value)).toEqual(["raw", "largest", "smallest"]);
  });

  it("read the value under a click: the nearest node, or the element", async () => {
    const { pick, get, shell, picture } = await viewOf(MESH);
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(shell.probe.mock.lastCall![3]).toEqual([12]);
    expect(picture.mark).toHaveBeenLastCalledWith([1, 1, 0]);
    get('[data-result-field="stress"]').click();
    await settle();
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(shell.probe.mock.lastCall![3]).toEqual([7]);
    expect(get<HTMLInputElement>("[data-result-place]").value).toBe("7");
  });

  it("show a grid in layers", async () => {
    const { last, set, ask, picture, shell, status } = await viewOf(GRID);
    expect(last().layer).toEqual([2, 2]);
    expect(shell.surface).not.toHaveBeenCalled();
    await set("axis", "0", "change");
    expect(last().layer).toEqual([0, 1]);
    await set("layer", "0", "input");
    expect(picture.showLayer.mock.lastCall!.slice(1, 3)).toEqual([0, 0]);
    expect(status()).toContain("layer 0 across x");
    expect(await ask("1 2")).toContain("three whole numbers");
    await ask("1, 2, 4");
    expect(shell.probe.mock.lastCall![3]).toEqual([1, 2, 4]);
    expect(picture.mark).toHaveBeenLastCalledWith([1.5, 2.5, 19]);
  });

  it("are cut across an axis, with faces and numbers of the same cut", async () => {
    const { set, get, shell, last, status, picture } = await viewOf(MESH);
    expect(get('[data-result-control="cut-place"]').parentElement!.hidden).toBe(true);
    await set("cut", "0", "change");
    const cut = { axis: 0, at: 0.5, above: false };
    expect(shell.surface.mock.lastCall).toEqual(["r1", "v1", cut, null]);
    expect(last().cut).toEqual(cut);
    expect(status()).toContain("middle up to x = 0.5");
    expect(status()).toContain("also beyond the cut");
    await set("cut-place", "50", "input");
    get('[data-result-control="cut-side"]').click();
    await settle();
    expect(last().cut).toEqual({ axis: 0, at: 0.25, above: true });
    const calls = shell.surface.mock.calls.length;
    await set("step", "0", "input");
    expect(shell.surface).toHaveBeenCalledTimes(calls);
    await set("cut", "1", "change");
    expect(last().cut!.above).toBe(false);
    await set("cut", "", "change");
    expect(shell.surface.mock.lastCall![2]).toBeNull();
    expect(picture.mark).toHaveBeenLastCalledWith(null);
  });

  it("can be cut only when the ends of the part are known, also when its numbers cannot be read", async () => {
    let release = (): void => {};
    const surface = vi.fn(async () => {
      await new Promise<void>((resolve) => (release = resolve));
      return surfaceOf();
    });
    const numbers = vi.fn(async () => Promise.reject(new Error("The file is missing.")));
    const { get, status } = await viewOf(MESH, { surface, numbers });
    const list = get<HTMLSelectElement>('[data-result-control="cut"]');
    expect(list.disabled).toBe(true);
    release();
    await settle();
    expect(status()).toBe("The file is missing.");
    expect(list.disabled).toBe(false);
  });

  it("leave out eroded elements until they are asked for, and read a surface only when it changes", async () => {
    const eroded = vi.fn(async (_run: string, _version: string, step: number) => (step === 10 ? { count: 2, key: "b" } : { count: 1, key: "a" }));
    const { shell, last, status, set, get } = await viewOf(ERODING, { eroded });
    expect(shell.surface.mock.lastCall).toEqual(["r1", "v1", null, 10]);
    expect(last().without_eroded).toBe(true);
    expect(status()).toContain("2 eroded elements are left out.");
    await set("step", "1", "input");
    expect(shell.surface.mock.lastCall![3]).toBe(5);
    expect(status()).toContain("1 eroded element is left out.");
    // The first step does not say what is eroded, so all of it is shown.
    await set("step", "0", "input");
    expect(shell.surface.mock.lastCall![3]).toBeNull();
    expect(last().without_eroded).toBe(false);
    await set("step", "2", "input");
    const box = get<HTMLInputElement>('[data-result-control="eroded"]');
    box.click();
    await settle();
    expect(shell.surface.mock.lastCall![3]).toBeNull();
    expect(status()).not.toContain("eroded element");
    const calls = shell.surface.mock.calls.length;
    await set("step", "1", "input");
    expect(shell.surface).toHaveBeenCalledTimes(calls);
  });

  it("draws lines between elements where they do not hide the colours, or as the user wants", async () => {
    const many = (): ArrayBuffer => {
      const faces = 4_001;
      const bytes = new ArrayBuffer(28 + faces * 68);
      new Uint32Array(bytes)[0] = faces;
      new Float32Array(bytes, 4, 6).set([0, 1, 0, 1, 0, 1]);
      return bytes;
    };
    const few = await viewOf(MESH);
    expect(few.get<HTMLInputElement>('[data-result-control="lines"]').checked).toBe(true);
    expect(few.picture.showLines).toHaveBeenLastCalledWith(true);
    const dense = await viewOf(MESH, { surface: vi.fn(async () => many()), numbers: vi.fn(async () => numbersOf(new Array<number>(4 * 4_001).fill(1))) });
    const box = (): HTMLInputElement => dense.get<HTMLInputElement>('[data-result-control="lines"]');
    expect(box().checked).toBe(false);
    expect(dense.picture.showLines).toHaveBeenLastCalledWith(false);
    box().click();
    expect(dense.picture.showLines).toHaveBeenLastCalledWith(true);
    await dense.set("step", "0", "input");
    expect(dense.picture.showLines).toHaveBeenLastCalledWith(true);
  });

  it("leave out eroded elements in a cut too, and cut the whole part", async () => {
    const eroded = vi.fn(async () => ({ count: 1, key: "a" }));
    const far = (): ArrayBuffer => {
      const bytes = surfaceOf();
      new Float32Array(bytes)[4] = 10;
      return bytes;
    };
    const { shell, last, set, ask } = await viewOf(ERODING, { eroded, surface: vi.fn(async () => far()), probe: vi.fn(async () => ({ value: 0, components: [0], points: 1, mean: "none" as const, is_eroded: true })) });
    const calls = shell.surface.mock.calls.length;
    // The same elements are eroded in the step before, so the surface stays.
    await set("step", "1", "input");
    expect(shell.surface).toHaveBeenCalledTimes(calls);
    await set("cut", "0", "change");
    await set("cut-place", "200", "input");
    const cut = { axis: 0, at: 10, above: false };
    expect(shell.surface.mock.lastCall).toEqual(["r1", "v1", cut, 5]);
    expect(last()).toMatchObject({ cut, without_eroded: true });
    expect(await ask("7")).toContain("is eroded in this step.");
    expect((shell.probe.mock.lastCall as unknown[])[2]).toMatchObject({ without_eroded: true });
  });

  it("leave eroded elements out of the range where the window cannot draw", async () => {
    const { last, status } = await viewOf(ERODING, { eroded: vi.fn(async () => ({ count: 1, key: "a" })) }, false);
    expect(last().without_eroded).toBe(true);
    expect(status()).toContain("1 eroded element is left out.");
  });

  it("offer the switch for eroded elements only where the run has them", async () => {
    const { get, shell } = await viewOf(MESH);
    expect(get('[data-result-control="eroded"]').parentElement!.hidden).toBe(true);
    expect(shell.eroded).not.toHaveBeenCalled();
  });

  it("can be cut again after a cut that leaves nothing", async () => {
    const surface = vi.fn(async (_run: string, _version: string, cut: { at: number } | null) => {
      if (cut?.at === 0) throw new Error("No element lies on this side of the cut.");
      return surfaceOf();
    });
    const { set, status, get } = await viewOf(MESH, { surface });
    await set("cut", "0", "change");
    await set("cut-place", "0", "input");
    expect(status()).toContain("No element");
    await set("cut-place", "100", "input");
    expect(status()).toContain("x = 0.5");
    expect(get(".nw-results__canvas").hidden).toBe(false);
  });

  it("still give values where nothing can be drawn", async () => {
    const { ask, status, shell, get } = await viewOf(MESH, {}, false);
    expect(status()).toContain("This window cannot draw. Displacement");
    expect(shell.surface).not.toHaveBeenCalled();
    expect(get(".nw-results__stage").hidden).toBe(true);
    expect(await ask("3")).toContain("Node 3");
  });

  it("show recovered values with a range of their own beside that of the raw ones", async () => {
    const numbers = vi.fn(async (_r: string, _v: string, of: Wanted) => (of.recovered ? recoveredOf(1 + 8 + 16, 2, 1, 30) : numbersOf([1, 2, 3, 4], true)));
    const { get, set, last, status, picture } = await viewOf(RECOVERING, { numbers });
    const list = get('[data-result-control="recovery"]');
    expect(list.parentElement!.hidden).toBe(true);
    get('[data-result-field="stress"]').click();
    await settle();
    expect(list.parentElement!.hidden).toBe(false);
    expect(last().recovered).toBe(false);
    await set("recovery", "spr", "change");
    expect(last().recovered).toBe(true);
    const [, values, low, high] = picture.showSurface.mock.lastCall!;
    expect([...values, low, high]).toEqual([0.5, 2, 6, 3, 0.5, 6]);
    expect(status()).toContain("Cauchy, recovered (SPR), step 5");
    expect(status()).toContain("Highest recovered value on the drawn faces: 6 MPa at node 12; lowest: 0.5 MPa at node 10.");
    expect(status()).toContain("Highest raw value of the whole part, also inside it: 4 MPa at element 5; lowest: 1 MPa at element 3.");
    expect(status()).toContain("For the raw values, each element has the mean");
    expect(status()).toContain("Nodes without a number are grey.");
    expect(status()).toContain("Each region has a fit of its own.");
    expect(status()).toContain("Eroded elements take no part");
    expect(status()).toContain("At 2 drawn nodes the points do not allow a fit");
    expect(status()).toContain("At 1 drawn node the value comes from the fits of neighbouring nodes.");
    expect(status()).toContain("At 30 drawn nodes the fit is linear, not quadratic.");
    // Colours that the user set stay, so that both can be compared.
    await set("high", "100", "change");
    await set("recovery", "raw", "change");
    expect(last().recovered).toBe(false);
    expect(picture.showSurface.mock.lastCall!.slice(2)).toEqual([0.5, 100]);
    // The wish stays, but goes only with a field that can be recovered.
    await set("recovery", "spr", "change");
    get('[data-result-field="displacement"]').click();
    await settle();
    expect(last().recovered).toBe(false);
  });

  it("give the recovered value at a node for each region, also after a click", async () => {
    const side: Recovered = { region: 1, value: 6, components: [6, 2], elements: 4, source: "fit" };
    const probeRecovered = vi.fn(async (_r: string, _v: string, _w: Wanted, node: number) =>
      node === 10 ? [] : [side, { ...side, region: 2, value: 9, elements: 1, source: "mean" }, { ...side, region: 3, source: "neighbours" }, { ...side, region: 4, source: "linear" }, { ...side, region: 5, source: "linear_neighbours" }]
    );
    const numbers = vi.fn(async (_r: string, _v: string, of: Wanted) => (of.recovered ? recoveredOf(8, 0) : numbersOf([1, 2, 3, 4])));
    const { get, set, pick, ask, shell } = await viewOf({ ...RECOVERING, regions: [[2, 'region 2 "rim"']] }, { numbers, probeRecovered });
    get('[data-result-field="stress"]').click();
    await settle();
    await ask("7");
    await set("recovery", "spr", "change");
    // An element is not a node, so the place is asked for anew.
    expect(get("[data-result-value]").textContent).toBe("");
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(probeRecovered.mock.lastCall!.slice(2)).toEqual([expect.objectContaining({ step: 5, field: "stress", recovered: true }), 12]);
    expect(shell.probe).toHaveBeenCalledOnce();
    const text = get("[data-result-value]").textContent!;
    expect(text).toContain("Node 12, step 5, equivalent (von Mises), recovered (SPR). Region 1: 6 MPa, from 4 elements. Components: xx 6, yy 2.");
    expect(text).toContain('Region 2 "rim": 9 MPa, from 1 element, the mean of their points');
    expect(text).toContain("Region 3: 6 MPa, from the fits of neighbouring nodes.");
    expect(text).toContain("Region 4: 6 MPa, from 4 elements with a linear fit.");
    expect(text).toContain("Region 5: 6 MPa, from linear fits of neighbouring nodes.");
    expect(await ask("10")).toContain("No element is left at this node");
  });

  it("keep their unit when the colours change while another field is read", async () => {
    let finish = (_numbers: ArrayBuffer): void => {};
    const numbers = vi.fn((_r: string, _v: string, of: Wanted) =>
      of.field === "stress" ? new Promise<ArrayBuffer>((resolve) => (finish = resolve)) : Promise.resolve(numbersOf([1, 2, 3, 4]))
    );
    const { get, set, status } = await viewOf(RECOVERING, { numbers });
    get('[data-result-field="stress"]').click();
    await settle();
    await set("high", "9", "change");
    expect(status()).toContain("Displacement");
    expect(status()).toContain("4 mm at node");
    expect(status()).not.toContain("MPa");
    finish(numbersOf([1, 2, 3, 4]));
    await settle();
    expect(status()).toContain("4 MPa at element");
  });

  it("say where all elements count as one region, and why a field has no recovered values", async () => {
    const stress = RECOVERING.fields.stress!;
    const { get, set, status } = await viewOf({ ...RECOVERING, has_regions: false }, { numbers: vi.fn(async () => recoveredOf(8, 0)) });
    get('[data-result-field="stress"]').click();
    await set("recovery", "spr", "change");
    expect(status()).toContain("names no regions, so all elements count as one region");
    expect(status()).not.toContain("do not allow a fit");
    expect(status()).not.toContain("grey");
    const other = await viewOf({ ...MESH, fields: { ...MESH.fields, stress: { ...stress, can_recover: false, why_not: "This field has 27." } } });
    expect(other.get("[data-result-why-not]").hidden).toBe(true);
    other.get('[data-result-field="stress"]').click();
    await settle();
    expect(other.get("[data-result-why-not]").textContent).toBe("This field has 27.");
    expect(other.get("[data-result-why-not]").hidden).toBe(false);
    expect(other.get('[data-result-control="recovery"]').parentElement!.hidden).toBe(true);
  });

  it("say why they cannot be read, and give the memory back", async () => {
    const failed = await viewOf(MESH, { open: vi.fn(async () => Promise.reject(new Error("The index is damaged."))) });
    expect(failed.status()).toBe("The index is damaged.");
    const { close, picture, shell, host } = await viewOf(MESH);
    close();
    close();
    expect(picture.destroy).toHaveBeenCalledOnce();
    expect(shell.close).toHaveBeenCalledOnce();
    expect(host.childElementCount).toBe(0);
  });
});

describe("the analysis of what is on the screen", () => {
  it("gets the clicked face, and is asked again for another step only when that changes the picture", async () => {
    const { get, pick, analysis, picture, set, shell } = await viewOf(ERODING, { eroded: vi.fn(async (_r: string, _v: string, step: number) => ({ count: step === 5 ? 1 : 0, key: step === 5 ? "a" : "" })) });
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(analysis.select).not.toHaveBeenCalled();
    get<HTMLDetailsElement>("[data-result-analysis]").open = true;
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(analysis.select.mock.lastCall!.slice(2)).toEqual([
      { of: "nodes", changes: [{ add: { face: { element: 7, nodes: [10, 11, 12, 13], angle: 5, is_flat: true } } }] },
      { step: 10, cut: null, without_eroded: false, layer: null },
    ]);
    expect([...picture.highlight.mock.lastCall![1]!]).toEqual([1, 1, 1, 1]);
    await set("step", "1", "input");
    expect(analysis.select.mock.lastCall![3]).toEqual({ step: 5, cut: null, without_eroded: true, layer: null });
    expect(shell.surface).toHaveBeenCalledTimes(2);
  });

  it("marks the selection again after all steps were saved, which drew other faces", async () => {
    const eroded = vi.fn(async (_run: string, _version: string, step: number) => ({ count: step, key: String(step) }));
    const { get, pick, picture, save } = await viewOf(ERODING, { eroded });
    get<HTMLDetailsElement>("[data-result-analysis]").open = true;
    await pick({ face: 0, point: [0.9, 0.8, 0] });
    expect(picture.highlight).toHaveBeenCalledOnce();
    await save("all");
    expect(picture.highlight).toHaveBeenCalledTimes(2);
    expect(picture.highlight.mock.invocationCallOrder[1]).toBeGreaterThan(picture.showSurface.mock.invocationCallOrder.at(-1)!);
  });

  it("ends with the results", async () => {
    const { get, set, analysis, close } = await viewOf(MESH);
    get<HTMLDetailsElement>("[data-result-analysis]").open = true;
    await set("curve-of", "whole", "change");
    get('[data-curve="start"]').click();
    await settle();
    expect(analysis.curve).toHaveBeenCalledOnce();
    close();
    expect(analysis.stop).toHaveBeenCalledOnce();
  });

  it("goes to the nearest saved step from a curve that has more of them", async () => {
    const { get, set, analysis, last } = await viewOf(MESH);
    const column = { name: "force", unit: "N", is_place: false, ends: null, status: null, is_drawn: true, is_dots: false };
    const rows = [1, 4].map((step) => ({ step, time: step, values: [step] }));
    analysis.curve.mockResolvedValue({ title: "force", status: "from_file", notes: [], reasons: [], singles: [], checks: [], compared: [], across: null, time_name: "time", columns: [column], rows });
    get<HTMLDetailsElement>("[data-result-analysis]").open = true;
    await set("curve-of", "whole", "change");
    get('[data-curve="start"]').click();
    await settle();
    const { steps } = MESH;
    for (const [key, step] of [["End", 4], ["Home", 1]] as const) {
      get(".nw-chart__plot").dispatchEvent(new KeyboardEvent("keydown", { key }));
      await settle();
      const near = steps.map((one) => one.step).sort((a, b) => Math.abs(a - step) - Math.abs(b - step))[0];
      expect(last().step).toBe(near);
    }
  });
});

describe("saved pictures", () => {
  /** Each step has a range of its own. */
  const ranges: Record<number, number[]> = { 0: [-3, 1, 2, 2], 5: [0, 1, 7, 2], 10: [1, 1, 4, 2] };
  const numbers = () => vi.fn(async (_r: string, _v: string, wanted: Wanted) => numbersOf([1, 2, 3, 4], false, ranges[wanted.step]));

  it("show the screen with its scale and what it is, in the size that was chosen", async () => {
    const { save, set, picture, pictures } = await viewOf(ERODING, { eroded: vi.fn(async () => ({ count: 2, key: "b" })) });
    await set("cut", "0", "change");
    expect(await save("one")).toBe('Saved as "p_1.png".');
    const [frame, texts, withMark] = picture.png.mock.lastCall!;
    expect(frame.width).toBe(100);
    expect(texts).toEqual({
      high: "4 mm",
      low: "1 mm",
      caption: "Displacement, length, step 10, time 1, the elements with their middle up to x = 0.5. The other elements are left out. 2 eroded elements are left out.",
    });
    expect(withMark).toBe(true);
    expect(pictures.file).toHaveBeenCalledWith("displacement_length_step_10");
    expect(pictures.write).toHaveBeenCalledWith(4, 1, new Uint8Array([1]));
    await set("picture-size", "2", "change");
    await save("one");
    expect(picture.png.mock.lastCall![0].width).toBe(200);
  });

  it("are not written when the user gives up the dialog, and say why they could not be written", async () => {
    const { save, pictures, picture, shell } = await viewOf(MESH);
    pictures.file.mockResolvedValue(null);
    pictures.folder.mockResolvedValue(null);
    expect(await save("one")).toBe("");
    const reads = shell.numbers.mock.calls.length;
    expect(await save("all")).toBe("");
    expect(shell.numbers).toHaveBeenCalledTimes(reads);
    expect(pictures.write).not.toHaveBeenCalled();
    pictures.file.mockResolvedValue({ id: 1, name: "a.png" });
    picture.png.mockRejectedValueOnce(new Error("Too large."));
    expect(await save("one")).toBe("Too large.");
    pictures.write.mockRejectedValueOnce("The disk is full.");
    expect(await save("one")).toBe("The disk is full.");
  });

  it("of recovered values say so, and take their range", async () => {
    const recovered = vi.fn(async (_r: string, _v: string, of: Wanted) => (of.recovered ? recoveredOf(8 + 16, 0) : numbersOf([1, 2, 3, 4])));
    const { save, set, get, picture } = await viewOf(RECOVERING, { numbers: recovered });
    get('[data-result-field="stress"]').click();
    await set("recovery", "spr", "change");
    await save("one");
    await save("all");
    for (const [, texts] of picture.png.mock.calls) {
      expect(texts).toMatchObject({ low: "0.5 MPa", high: "6 MPa" });
      expect(texts.caption).toContain("recovered (SPR)");
      expect(texts.caption).toContain("Places without a number are grey.");
    }
    expect(picture.png.mock.calls.length).toBeGreaterThan(2);
  });

  it("of recovered values name the limits of the fit", async () => {
    const recovered = vi.fn(async (_r: string, _v: string, of: Wanted) => (of.recovered ? recoveredOf(8, 2) : numbersOf([1, 2, 3, 4])));
    const { save, set, get, picture } = await viewOf({ ...RECOVERING, has_regions: false }, { numbers: recovered });
    get('[data-result-field="stress"]').click();
    await set("recovery", "spr", "change");
    await save("one");
    const { caption } = picture.png.mock.lastCall![1];
    expect(caption).toContain("names no regions, so all elements count as one region");
    expect(caption).toContain("At 2 drawn nodes the points do not allow a fit; their mean is shown there.");
  });

  it("keep the name of what was drawn at the click, and are given up when the results close", async () => {
    const { save, get, picture, pictures, close } = await viewOf(MESH);
    let finish = (_png: Uint8Array): void => {};
    const held = (): Promise<Uint8Array> => new Promise((resolve) => (finish = resolve));
    picture.png.mockImplementationOnce(held as never);
    await save("one");
    get('[data-result-field="stress"]').click();
    await settle();
    finish(new Uint8Array([1]));
    await settle();
    expect(pictures.file.mock.calls).toEqual([["displacement_length_step_10"]]);
    picture.png.mockImplementationOnce(held as never);
    await save("one");
    close();
    finish(new Uint8Array([1]));
    await settle();
    expect(pictures.file).toHaveBeenCalledOnce();
  });

  it("of all steps have one range of colours, and leave the window as it was", async () => {
    const { save, pictures, picture, shell, get, set, ask, status } = await viewOf(MESH, { numbers: numbers() });
    await ask("12");
    await set("step", "1", "input");
    const before = status();
    const probes = shell.probe.mock.calls.length;
    picture.mark.mockClear();
    expect(await save("all")).toBe('Saved 3 pictures in "film", all with the same range of colours.');
    expect(pictures.folder).toHaveBeenCalledWith("displacement_length");
    expect(pictures.write.mock.calls.map((call) => call.slice(0, 2))).toEqual([[5, 1], [5, 2], [5, 3]]);
    for (const [, texts, withMark] of picture.png.mock.calls) {
      expect(texts).toMatchObject({ high: "7 mm", low: "-3 mm" });
      expect(texts.caption).toContain("same range of colours");
      expect(withMark).toBe(false);
    }
    expect(picture.png.mock.calls.map((call) => /step (\d+)/.exec(call[1].caption)![1])).toEqual(["0", "5", "10"]);
    // The step, its own range, the marked place and its value.
    expect(status()).toBe(before);
    expect(picture.showSurface.mock.lastCall!.slice(2)).toEqual([0, 7]);
    expect(get<HTMLInputElement>('[data-result-control="step"]').value).toBe("1");
    expect(get("[data-result-fit]").hidden).toBe(true);
    expect(picture.mark).not.toHaveBeenCalled();
    expect(shell.probe).toHaveBeenCalledTimes(probes);
    expect(get(".nw-results__stage").hasAttribute("inert")).toBe(false);
  });

  it("of all steps keep the colours that the user has set, and take only steps that have the field", async () => {
    const { save, pictures, picture, shell, get, set } = await viewOf(MESH, { numbers: numbers() });
    get('[data-result-field="stress"]').click();
    await settle();
    await set("high", "100", "change");
    const reads = shell.numbers.mock.calls.length;
    await save("all");
    expect(pictures.write).toHaveBeenCalledTimes(2);
    expect(picture.png.mock.calls.map((call) => call[1].high)).toEqual(["100", "100"]);
    // No search for a range: two pictures, and the view as it was.
    expect(shell.numbers).toHaveBeenCalledTimes(reads + 3);
    expect(picture.showSurface.mock.lastCall!.slice(2)).toEqual([0, 100]);
  });

  it("of all steps keep the cut and leave out what is eroded in each step", async () => {
    const eroded = vi.fn(async (_run: string, _version: string, step: number) => ({ count: step, key: String(step) }));
    const { save, set, shell, picture, host } = await viewOf(ERODING, { eroded });
    await set("cut", "2", "change");
    shell.numbers.mockClear();
    await save("all");
    expect(shell.numbers.mock.calls.every((call) => call[2].cut?.axis === 2)).toBe(true);
    expect(picture.png.mock.calls.map((call) => call[1].caption.includes("eroded"))).toEqual([false, true, true]);
    expect(host.querySelector("[inert]")).toBeNull();
  });

  it("stop when the user wants it, and say how many there are", async () => {
    const { save, pictures, picture, get, status } = await viewOf(MESH, { numbers: numbers() });
    const before = status();
    let release = (): void => {};
    pictures.write.mockImplementationOnce(async () => {
      await new Promise<void>((resolve) => (release = resolve));
      return "p_1.png";
    });
    expect(await save("all")).toBe("Saving picture 1 of 3…");
    expect(get(".nw-results__stage").hasAttribute("inert")).toBe(true);
    expect(get<HTMLButtonElement>('[data-result-save="one"]').disabled).toBe(true);
    get('[data-result-save="stop"]').click();
    release();
    await settle();
    expect(get("[data-result-saved]").textContent).toBe('Stopped. 1 of 3 pictures is saved in "film".');
    expect(picture.png).toHaveBeenCalledOnce();
    expect(status()).toBe(before);
    expect(get('[data-result-save="stop"]').hidden).toBe(true);
    // The next series is not stopped by the click of the last one.
    expect(await save("all")).toContain("Saved 3 pictures");
  });

  it("end at a step that cannot be read, or a file that is there", async () => {
    const broken = numbers();
    const { save, pictures, picture, set, ask, get, status } = await viewOf(MESH, { numbers: broken });
    await set("high", "9", "change");
    const value = await ask("12");
    expect(value).toContain("Node 12, step 10");
    picture.mark.mockClear();
    const before = status();
    pictures.write.mockResolvedValueOnce("p_1.png").mockRejectedValueOnce('There is already a file "p_2.png".');
    expect(await save("all")).toBe('There is already a file "p_2.png". 1 of 3 pictures is saved in "film".');
    const read = broken.getMockImplementation()!;
    broken.mockImplementation(async (r, v, wanted) => (wanted.step === 5 ? Promise.reject(new Error("The file is missing.")) : read(r, v, wanted)));
    expect(await save("all")).toBe('The file is missing. 1 of 3 pictures is saved in "film".');
    expect(status()).toBe(before);
    expect(get(".nw-results__canvas").hidden).toBe(false);
    // The marked place still has its value.
    expect(get("[data-result-value]").textContent).toBe(value);
    expect(get<HTMLInputElement>("[data-result-place]").value).toBe("12");
    expect(picture.mark).not.toHaveBeenCalled();
  });

  it("leave no value of a marked place when the step from before cannot be shown again", async () => {
    const broken = numbers();
    const { save, ask, get, status } = await viewOf(MESH, { numbers: broken });
    expect(await ask("12")).toContain("Node 12, step 10");
    broken.mockRejectedValue(new Error("The file is missing."));
    expect(await save("all")).toBe('The file is missing. 0 of 3 pictures are saved in "film".');
    expect(status()).toBe("The file is missing.");
    expect(get(".nw-results__canvas").hidden).toBe(true);
    expect(get("[data-result-value]").textContent).toBe("");
  });

  it("end when the view is closed, without another file", async () => {
    const { save, pictures, picture, shell, close } = await viewOf(MESH, { numbers: numbers() });
    let release = (): void => {};
    picture.png.mockImplementationOnce(async () => {
      await new Promise<void>((resolve) => (release = resolve));
      return new Uint8Array([1]);
    });
    await save("all");
    const reads = shell.numbers.mock.calls.length;
    close();
    release();
    await settle();
    expect(pictures.write).not.toHaveBeenCalled();
    expect(shell.numbers).toHaveBeenCalledTimes(reads);
    expect(shell.close).toHaveBeenCalledOnce();
  });

  it("of a grid show the chosen layer", async () => {
    const { save, set, picture, get } = await viewOf(GRID);
    await set("layer", "1", "input");
    await save("one");
    expect(picture.png.mock.lastCall![1].caption).toBe("Phase, step 0, layer 1 across z. The run names no unit.");
    // There is only one step.
    expect(get('[data-result-save="all"]').hidden).toBe(true);
  });

  it("are offered only while there is a picture", async () => {
    const blind = await viewOf(MESH, {}, false);
    expect(blind.get('[data-result-save="one"]').closest("[hidden]")).not.toBeNull();
    const { get, set } = await viewOf(MESH);
    const button = get<HTMLButtonElement>('[data-result-save="one"]');
    expect(button.closest("[hidden]")).toBeNull();
    get('[data-result-field="stress"]').click();
    await settle();
    await set("step", "2", "input");
    expect(button.disabled).toBe(true);
    await set("step", "1", "input");
    expect(button.disabled).toBe(false);
  });
});

describe("pictures from Blender", () => {
  it("say what is missing, with the page where it is, and go on when it was chosen", async () => {
    const { blender, openBlender, get } = await viewOf(MESH);
    blender.setup.mockResolvedValueOnce({ blender: "/b", blender_problem: null, nw_blender: null, nw_blender_problem: "This NW Blender is too old.", has_light: false, has_cutaway: false });
    expect(blender.setup).not.toHaveBeenCalled();
    await openBlender();
    const setup = get("[data-blender-setup]");
    expect(setup.textContent).toContain("Blender: /b");
    expect(setup.textContent).toContain("This NW Blender is too old.");
    expect(get("[data-result-blender-start]").closest("[hidden]")).not.toBeNull();
    const button = (text: string): HTMLButtonElement => [...setup.querySelectorAll("button")].find((one) => one.textContent === text)!;
    button("Get NW Blender").click();
    expect(blender.openPage).toHaveBeenCalledWith("https://github.com/NumerixWeave/NW_blender");
    blender.chooseNwBlender.mockRejectedValueOnce("This is not the folder.");
    button("Choose NW Blender…").click();
    await settle();
    expect(get("[data-blender-news]").textContent).toBe("This is not the folder.");
    button("Choose NW Blender…").click();
    await settle();
    expect(get("[data-result-blender-start]").closest("[hidden]")).toBeNull();
  });

  it("show the step on the screen as the window does", async () => {
    const { openBlender, render, set, blender, pictures } = await viewOf(ERODING, { eroded: vi.fn(async () => ({ count: 2, key: "b" })) });
    await set("cut", "0", "change");
    await openBlender();
    expect(await render()).toBe('Saved as "b.png".');
    expect(pictures.file).toHaveBeenCalledWith("displacement_length_step_10");
    const [run, version, asked] = blender.draw.mock.lastCall!;
    expect([run, version]).toEqual(["r1", "v1"]);
    expect(asked).toMatchObject({ place: 4, steps: [10], film: null, colours: null, wanted: { step: 10, field: "displacement", without_eroded: true, cut: { axis: 0 } } });
    expect(asked.look).toEqual({
      preset: "overview",
      colors: [[0, 0, 0, 1], [1, 1, 0, 0]],
      width: 100,
      height: 50,
      camera: { position: [0, -5, 0], target: [0, 0, 0], up: [0, 0, 1], view_angle: 30 },
      background: [0.1, 0.1, 0.1],
      missing_color: [0.5, 0.5, 0.5],
      title: "Displacement, length, 2 eroded elements left out, cut, up to x = 0.5",
    });
  });

  it("have light, lines and a scale below only with an NW Blender that knows them", async () => {
    const { openBlender, render, set, get, blender } = await viewOf(MESH);
    const choices = ["light", "lines", "legend"].map((name) => get(`[data-result-control="blender-${name}"]`).closest("label")!);
    await openBlender();
    expect(choices.map((label) => label.hidden)).toEqual([true, true, true]);
    blender.chooseNwBlender.mockResolvedValueOnce({ blender: "/b", blender_problem: null, nw_blender: "/new", nw_blender_problem: null, has_light: true, has_cutaway: false });
    get<HTMLButtonElement>('[aria-label="Change NW Blender"]').click();
    await settle();
    expect(choices.map((label) => label.hidden)).toEqual([false, false, false]);
    await render();
    for (const key of ["light", "line_width", "legend"]) expect(blender.draw.mock.lastCall![2].look).not.toHaveProperty(key);
    await set("blender-light", "0.5", "change");
    await set("blender-lines", "1.5", "change");
    await set("blender-legend", "below", "change");
    await render();
    expect(blender.draw.mock.lastCall![2].look).toMatchObject({ light: 0.5, line_width: 1.5, legend: "below" });
  });

  it("show the elements beyond two limits, with a line about the cut", async () => {
    const { openBlender, render, set, get, blender, pictures } = await viewOf(ERODING, { eroded: vi.fn(async () => ({ count: 2, key: "b" })) });
    const presets = (): string[] => [...get<HTMLSelectElement>('[data-result-control="blender-preset"]').options].map((one) => one.value);
    await set("step", "1", "input");
    await set("cut", "0", "change");
    await openBlender();
    expect(presets()).toEqual(["overview", "custom"]);
    expect(get("[data-result-blender]").textContent).toContain("A newer NW Blender");
    blender.chooseNwBlender.mockResolvedValueOnce({ blender: "/b", blender_problem: null, nw_blender: "/new", nw_blender_problem: null, has_light: true, has_cutaway: true });
    get<HTMLButtonElement>('[aria-label="Change NW Blender"]').click();
    await settle();
    expect(presets()).toEqual(["overview", "custom", "layers"]);
    const number = get<HTMLSelectElement>('[data-result-control="blender-number-0"]');
    expect(number.closest("[hidden]")).not.toBeNull();
    await set("blender-preset", "layers", "change");
    expect(number.closest("[hidden]")).toBeNull();
    // The eroded elements are no number, and the scale belongs to the other presets.
    expect([...number.options].map((one) => one.text)).toEqual(["Displacement, length", "Displacement, number 1", "Stress, equivalent (von Mises)", "Stress, xx", "Stress, yy"]);
    expect(get('[data-result-control="blender-legend"]').closest("label")!.hidden).toBe(true);
    expect(await render()).toBe("Type a number for both limits.");
    expect(pictures.file).not.toHaveBeenCalled();
    await set("blender-number-0", "2", "change");
    await set("blender-limit-0", "300", "change");
    await set("blender-number-1", "0", "change");
    await set("blender-side-1", "below", "change");
    await set("blender-limit-1", "-0.5", "change");
    expect(get('[data-result-control="blender-limit-1"]').closest("label")!.textContent).toBe("Limit (mm)");
    expect(await render()).toBe('Saved as "b.png".');
    expect(pictures.file).toHaveBeenCalledWith("cutaway_stress_displacement_step_5");
    const asked = blender.draw.mock.lastCall![2];
    expect(asked).toMatchObject({ steps: [5], wanted: { without_eroded: true, cut: { axis: 0 } } });
    expect(asked.cutaway).toEqual({ about: "up to x = 0.5 kept", limits: [
      { field: "stress", reduce: "mises", is_above: true, limit: 300 },
      { field: "displacement", reduce: "length", is_above: false, limit: -0.5 },
    ] });
    // Nothing that belongs to a scale of colours, and no title, which the script would refuse.
    expect(asked.look).toEqual({
      preset: "custom",
      kind: "layers",
      palette: "standard",
      width: 100,
      height: 50,
      camera: { position: [0, -5, 0], target: [0, 0, 0], up: [0, 0, 1], view_angle: 30 },
    });
    // The third step has no stress.
    await set("blender-what", "all", "change");
    const note = "No element has T below -0.5 in step 0; the lowest mean is 2, the highest 3.";
    blender.draw.mockResolvedValueOnce({ saved: 2, file: "p_2.png", problem: null, notes: [note] });
    expect(await render()).toBe(`Saved 2 pictures in "film", each with the name of its step. ${note}`);
    expect(blender.draw.mock.lastCall![2].steps).toEqual([0, 5]);
    await set("blender-preset", "overview", "change");
    await render();
    expect(blender.draw.mock.lastCall![2].cutaway).toBeNull();
  });

  it("of all steps have one range of colours, and can be a film", async () => {
    const recovered = vi.fn(async (_r: string, _v: string, of: Wanted) => (of.recovered ? recoveredOf(8, 0) : numbersOf([1, 2, 3, 4], true)));
    const { openBlender, render, set, get, blender, pictures } = await viewOf(RECOVERING, { numbers: recovered });
    get('[data-result-field="stress"]').click();
    await settle();
    await openBlender();
    await set("blender-what", "all", "change");
    expect(await render()).toBe('Saved 2 pictures in "film", all with the same range of colours.');
    expect(pictures.folder).toHaveBeenCalledWith("stress_equivalent_von_Mises_");
    expect(blender.draw.mock.lastCall![2]).toMatchObject({ place: 5, steps: [0, 5], film: null, colours: null });
    expect(blender.draw.mock.lastCall![2].look["title"]).toBe("Stress, equivalent (von Mises), raw means of elements, eroded elements left out, Cauchy");
    await set("recovery", "spr", "change");
    await set("high", "9", "change");
    await set("blender-what", "film", "change");
    await set("blender-pace", "12", "change");
    await set("blender-preset", "custom", "change");
    await set("blender-palette", "alternate", "change");
    await set("blender-background", "white", "change");
    await set("blender-size", "1920x1080", "change");
    expect(await render()).toBe('Saved as "b.png".');
    const asked = blender.draw.mock.lastCall![2];
    expect(asked).toMatchObject({ place: 6, film: 12, colours: [0.5, 9], wanted: { recovered: true } });
    expect(asked.look).toMatchObject({ preset: "custom", kind: "overview", exposure: 0, palette: "alternate", background: [1, 1, 1], width: 1920, height: 1080 });
    expect(asked.look).not.toHaveProperty("colors");
    expect(asked.look["title"]).toContain("recovered (SPR)");
  });

  it("say how far they are, stop, and keep what is finished", async () => {
    const { openBlender, render, set, get, blender, close } = await viewOf(MESH);
    let release = (_drawn: Drawn): void => {};
    blender.draw.mockImplementation(async (_r, _v, _a, hear) => {
      hear({ stage: "drawing", number: 2 });
      return new Promise((resolve) => (release = resolve));
    });
    await openBlender();
    await set("blender-what", "all", "change");
    expect(await render()).toBe("Blender draws picture 2 of 3…");
    // The view can still be changed, and does not start a second drawing.
    await set("step", "1", "input");
    expect(get<HTMLButtonElement>("[data-result-blender-start]").disabled).toBe(true);
    blender.stop.mockClear();
    get("[data-result-blender-stop]").click();
    expect(blender.stop).toHaveBeenCalledOnce();
    release({ saved: 1, file: "p_1.png", problem: "Stopped.", notes: [] });
    await settle();
    expect(get("[data-blender-news]").textContent).toBe('Stopped. 1 of 3 pictures is saved in "film".');
    expect(get("[data-result-blender-stop]").hidden).toBe(true);
    await render();
    close();
    expect(blender.stop).toHaveBeenCalledTimes(2);
  });

  it("are not drawn when the user gives up the dialog, and not offered for a grid", async () => {
    const { openBlender, render, blender, pictures } = await viewOf(MESH);
    pictures.file.mockResolvedValue(null);
    await openBlender();
    expect(await render()).toBe("");
    expect(blender.draw).not.toHaveBeenCalled();
    const grid = await viewOf(GRID);
    await grid.openBlender();
    expect(grid.blender.setup).not.toHaveBeenCalled();
    expect(grid.get("[data-result-blender]").textContent).toContain("Blender draws meshes only.");
    expect(grid.get("[data-result-blender-start]").closest("[hidden]")).not.toBeNull();
  });

  it.each(["Stop", "closing the results"])("are not drawn after %s while the dialog is open", async (kind) => {
    const { openBlender, render, blender, pictures, get, close } = await viewOf(MESH);
    let answer = (_place: { id: number; name: string } | null): void => {};
    pictures.file.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    await openBlender();
    await render();
    const news = get("[data-blender-news]");
    if (kind === "Stop") get("[data-result-blender-stop]").click();
    else close();
    await settle();
    answer({ id: 4, name: "a.png" });
    await settle();
    expect(blender.draw).not.toHaveBeenCalled();
    expect(news.textContent).toBe("Stopped. Nothing was saved.");
    if (kind !== "Stop") return;
    // The next one is drawn again.
    expect(await render()).toBe('Saved as "b.png".');
  });

  it("have a title that fits, and lose nothing at the sides", () => {
    expect(titleFrom("A\nfield", ["", "raw"], ["step 1"])).toBe("A field, raw, step 1");
    const long = titleFrom("x".repeat(300), ["raw", "2 eroded elements left out"], ["step 1"]);
    expect(long).toHaveLength(100);
    expect(long.endsWith("…, raw, 2 eroded elements left out")).toBe(true);
    expect(angleFor(30, 1, 2)).toBe(30);
    expect(Math.tan((angleFor(30, 2, 1) * Math.PI) / 360)).toBeCloseTo(2 * Math.tan(Math.PI / 12));
  });
});

describe("the deformed shape", () => {
  /** The last step has no displacement. */
  const MOVING: Overview = {
    ...ERODING,
    length_unit: "mm",
    steps: ERODING.steps.map((step) => ({ ...step, fields: step.step === 10 ? ["stress", "eroded"] : step.fields })),
    displacements: [{ name: "displacement", is_named: true, has_units: true }],
  };
  const heights = (picture: { showSurface: ReturnType<typeof vi.fn> }): number[] => {
    const { places } = picture.showSurface.mock.lastCall![0] as { places: Float32Array };
    return [2, 5, 8, 11].map((n) => Number(places[n]!.toFixed(4)));
  };

  it("is off at first, and then moves the same faces in true size or by a factor that is suggested", async () => {
    const { shell, picture, set, get, status } = await viewOf(MOVING);
    expect(shell.shift).not.toHaveBeenCalled();
    expect(heights(picture)).toEqual([0, 0, 0, 0]);
    expect(status()).not.toContain("deformed");
    const { nodes } = picture.showSurface.mock.lastCall![0];
    await set("shape", "true", "change");
    expect(shell.shift.mock.lastCall!.slice(2)).toEqual([5, "displacement", { drawn: { cut: null, eroded_in: null } }]);
    expect(heights(picture)).toEqual([0.01, 0.01, 0.01, 0.01]);
    expect(status()).toContain("step 5, deformed, true size, the outer surface.");
    await set("shape", "times", "change");
    // The part is 1.41 mm large and moves by 0.01 mm.
    expect(get<HTMLInputElement>('[data-result-control="shape-factor"]').value).toBe("10");
    expect(heights(picture)).toEqual([0.1, 0.1, 0.1, 0.1]);
    expect(get("[data-result-shape-hint]").textContent).toContain("Largest displacement on the drawn faces: 0.01 mm.");
    const reads = shell.numbers.mock.calls.length;
    await set("shape-factor", "50", "change");
    expect(status()).toContain("deformed, 50 times");
    expect(heights(picture)[0]).toBe(0.5);
    get("[data-result-suggest]").click();
    expect(heights(picture)[0]).toBe(0.1);
    expect(shell.numbers).toHaveBeenCalledTimes(reads);
    // The surface is not looked for again, and the picture can tell that it is the same.
    expect(shell.surface).toHaveBeenCalledOnce();
    expect(picture.showSurface.mock.lastCall![0].nodes).toBe(nodes);
    await set("shape", "", "change");
    expect(heights(picture)).toEqual([0, 0, 0, 0]);
    expect(status()).not.toContain("deformed");
  });

  it("refuses a factor that is none, and never rounds one in its name", async () => {
    const { set, get, status, picture } = await viewOf(MOVING);
    await set("shape", "times", "change");
    for (const wrong of ["0", "-3", "", "1e99"]) {
      await set("shape-factor", wrong, "change");
      expect(get("[data-result-shape-hint]").textContent).toContain("must be above 0");
      expect(status()).toContain("deformed, 10 times");
      expect(heights(picture)[0]).toBe(0.1);
    }
    await set("shape-factor", "1.000001", "change");
    expect(status()).toContain("deformed, 1.000001 times");
  });

  it("holds for every field, and says where there is none", async () => {
    const { get, set, status, picture } = await viewOf(MOVING);
    await set("shape", "times", "change");
    get('[data-result-field="stress"]').click();
    await settle();
    expect(status()).toContain("equivalent (von Mises), Cauchy, step 5, deformed, 10 times");
    await set("step", "2", "input");
    expect(heights(picture)).toEqual([0, 0, 0, 0]);
    expect(status()).toContain("step 10, not deformed");
    expect(status()).toContain('Step 10 has no field "displacement", so the part is not deformed.');
    const lacking = await viewOf(MOVING, { shift: vi.fn(async () => new Float32Array([NaN]).buffer) });
    await lacking.set("shape", "true", "change");
    expect(lacking.status()).toContain('The field "displacement" lacks numbers in step 5, so the part is not deformed.');
    expect(heights(lacking.picture)).toEqual([0, 0, 0, 0]);
  });

  it("waits for the user when the run names no displacement, and doubts the size without units", async () => {
    const unnamed = { ...MOVING, displacements: [{ name: "displacement", is_named: false, has_units: false }] };
    const { set, shell, status, get, save, picture } = await viewOf(unnamed);
    await set("shape", "true", "change");
    expect(shell.shift).not.toHaveBeenCalled();
    expect(status()).toContain("No field is named as the displacement, so the part is not deformed.");
    expect(get("[data-result-shape-hint]").textContent).toContain("Choose the field");
    await set("shape-field", "displacement", "change");
    expect(status()).toContain("deformed, as large as in the file");
    expect(status()).toContain("not both known");
    await save("one");
    expect(picture.png.mock.lastCall![1].caption).toContain("not both known");
    expect(picture.png.mock.lastCall![1].caption).toContain('The field "displacement" is the displacement, as the user says.');
  });

  it("is not offered for a grid, nor without a field for it", async () => {
    for (const overview of [GRID, MESH]) {
      const { get } = await viewOf(overview);
      expect(get('[data-result-control="shape"]').closest<HTMLElement>(".nw-results__saving")!.hidden).toBe(true);
    }
  });

  it("goes with a cut and the eroded elements, whose places are those before", async () => {
    const eroded = vi.fn(async (_r: string, _v: string, step: number) => ({ count: step === 5 ? 1 : 0, key: step === 5 ? "a" : "" }));
    const { set, shell, status, picture } = await viewOf(MOVING, { eroded });
    await set("shape", "true", "change");
    await set("cut", "0", "change");
    expect(shell.shift.mock.lastCall![4]).toEqual({ drawn: { cut: { axis: 0, at: 0.5, above: false }, eroded_in: 5 } });
    expect(status()).toContain("The cut follows the places before the displacement.");
    expect(picture.outline).not.toHaveBeenCalled();
  });

  it("can have an outline of the part before, which goes with the deformation", async () => {
    const { set, get, shell, status, picture } = await viewOf(MOVING);
    const box = get<HTMLInputElement>('[data-result-control="shape-outline"]');
    await set("shape", "true", "change");
    box.click();
    await settle();
    expect([...picture.outline.mock.lastCall![0]]).toEqual([0, 0, 0, 1, 0, 0]);
    expect(status()).toContain("The lines show the part before the displacement.");
    await set("step", "0", "input");
    expect(shell.outline).toHaveBeenCalledOnce();
    await set("cut", "0", "change");
    expect(shell.outline).toHaveBeenCalledTimes(2);
    await set("shape", "", "change");
    expect(picture.outline.mock.lastCall).toEqual([null]);
  });

  it("is where a click is read, and takes the mark along", async () => {
    const shift = vi.fn(async (_r: string, _v: string, step: number) => shiftOf([step === 5 ? 3 : 1, 0, 0]));
    const { set, pick, get, picture } = await viewOf(MOVING, { shift });
    await set("shape", "true", "change");
    // The square now reaches from 3 to 4 along x. Before, this place was nearest to node 11.
    await pick({ face: 0, point: [3.1, 0.9, 0] });
    expect(get<HTMLInputElement>("[data-result-place]").value).toBe("13");
    expect(picture.mark.mock.lastCall).toEqual([[3, 1, 0]]);
    await set("step", "0", "input");
    expect(picture.mark.mock.lastCall![0].map((x: number) => Number(x.toFixed(5)))).toEqual([1, 1, 0]);
    await set("shape", "", "change");
    expect(picture.mark.mock.lastCall![0].map((x: number) => Number(x.toFixed(5)))).toEqual([0, 1, 0]);
  });

  it("takes what an analysis draws inside of the part along", async () => {
    const { set, get, analysis, picture, shell, status } = await viewOf(MOVING);
    const bytes = new ArrayBuffer(4 + 4 + 48);
    new Uint32Array(bytes)[0] = 1;
    const list = { title: "cracks", columns: [], rows: [], notes: [], status: "estimate" };
    const totals = { cracks: 1, closed: 0, longest: 1, length: 1, area: 1, volume: 1 };
    const crack = { element: 3, elements: 1, length: 1, with_branches: 1, area: 1, volume: 1, thickness: 1, tips: [], normal: null, touches: [] };
    analysis.crackFaces.mockResolvedValue(bytes);
    const spread = { spots: 0, elements: 0, volume: 0, share: 0, largest: 0 };
    analysis.cracks.mockResolvedValue({ step: 5, totals, others: null, cracks: [crack], spread, list, parts: list, part_count: 1, rule: "", doubts: [] });
    await set("shape", "times", "change");
    get<HTMLDetailsElement>("[data-result-analysis]").open = true;
    await settle();
    get('[data-crack="find"]').click();
    await settle();
    await settle();
    await settle();
    expect(shell.shift.mock.calls.some((call) => "cracks" in call[4])).toBe(true);
    expect(picture.drawInside.mock.lastCall![0].places[2]).toBeCloseTo(0.1);
    await set("shape-factor", "20", "change");
    expect(picture.drawInside.mock.lastCall![0].places[2]).toBeCloseTo(0.2);
    await set("shape", "", "change");
    expect(picture.drawInside.mock.lastCall![0].places[2]).toBe(0);
    // A problem with these faces alone leaves the part on the screen.
    shell.shift.mockImplementation(async (_r, _v, _step, _field, of) => ("cracks" in of ? Promise.reject("The cracks are away.") : shiftOf([0, 0, 0.01])));
    await set("step", "0", "input");
    await set("shape", "true", "change");
    expect(status()).toContain("deformed, true size");
    expect(status()).toContain("are not drawn, because their displacement cannot be read: The cracks are away.");
    expect(picture.drawInside.mock.lastCall![0]).toBeNull();
  });

  it("is named in saved pictures and their files, with one factor for all steps", async () => {
    const { set, get, save, picture, pictures } = await viewOf(MOVING);
    get('[data-result-field="stress"]').click();
    await settle();
    await set("shape", "times", "change");
    await set("shape-factor", "50", "change");
    await save("one");
    expect(pictures.file.mock.lastCall![0]).toContain("deformed_50_times");
    expect(picture.png.mock.lastCall![1].caption).toContain("deformed, 50 times");
    await save("all");
    for (let n = 0; n < 5; n++) await settle();
    const captions = picture.png.mock.calls.slice(1).map((call) => call[1].caption);
    expect(captions).toHaveLength(3);
    expect(captions.map((text) => /(not deformed|deformed, 50 times)/.exec(text)![1])).toEqual(["deformed, 50 times", "deformed, 50 times", "not deformed"]);
  });

  it("goes to Blender with its factor in the title", async () => {
    const { set, openBlender, render, blender } = await viewOf(MOVING);
    await openBlender();
    await render();
    expect(blender.draw.mock.lastCall![2].shape).toBeNull();
    await set("shape", "times", "change");
    await set("shape-factor", "50", "change");
    await render();
    const asked = blender.draw.mock.lastCall![2];
    expect(asked.shape).toEqual({ field: "displacement", factor: 50 });
    expect(asked.look.title).toContain("deformed, 50 times");
  });

  it("keeps the name, the cut and the doubt about the units in the longest title", async () => {
    const eroded = vi.fn(async () => ({ count: 1200, key: "a" }));
    const numbers = vi.fn(async () => numbersOf([1, 2, 3, 4], true));
    const unsure = { ...MOVING, displacements: [{ name: "displacement", is_named: false, has_units: false }] };
    const { set, get, openBlender, render, blender } = await viewOf(unsure, { eroded, numbers });
    get('[data-result-field="stress"]').click();
    await settle();
    await set("shape", "times", "change");
    await set("shape-field", "displacement", "change");
    await set("shape-factor", "50", "change");
    await set("cut", "0", "change");
    await openBlender();
    const title = async (): Promise<unknown> => {
      await render();
      return blender.draw.mock.lastCall![2].look.title;
    };
    expect(await title()).toBe("Stress, equivalent (von Mises), deformed, 50 times (unit unknown), raw means, eroded left out, cut");
    await set("shape-factor", "123456789.12345678", "change");
    expect(await title()).toMatch(/^Stress, equivalent .*, 123456789\.12345678x deformed \(unit unknown\), raw means, eroded left out, cut$/);
    await set("shape", "true", "change");
    expect(await title()).toMatch(/^Stress, .*deformed.* \(unit unknown\), .*, cut/);
  });

  it("names no unit for the largest displacement when the units are not both known", async () => {
    const unsure = { ...MOVING, displacements: [{ name: "displacement", is_named: true, has_units: false }] };
    const { set, get } = await viewOf(unsure);
    await set("shape", "true", "change");
    expect(get("[data-result-shape-hint]").textContent).toContain("Largest displacement on the drawn faces: 0.01 as in the file, because the units are not both known.");
  });

  it("leaves the picture undeformed, with the reason, when the displacement cannot be read", async () => {
    const shift = vi.fn(async () => Promise.reject("u.bin is too short."));
    const { set, get, status, picture, save } = await viewOf(MOVING, { shift });
    await set("shape", "true", "change");
    expect(get(".nw-results__canvas").hidden).toBe(false);
    expect(heights(picture)).toEqual([0, 0, 0, 0]);
    expect(status()).toContain("step 5, not deformed");
    expect(status()).toContain("The displacement cannot be read, so the part is not deformed: u.bin is too short.");
    await save("one");
    expect(picture.png.mock.lastCall![1].caption).toContain("u.bin is too short.");
    await set("shape", "", "change");
    expect(status()).not.toContain("deformed");
  });

  it("comes back without a deformation after another problem", async () => {
    const { set, get, shell } = await viewOf(MOVING);
    shell.numbers.mockRejectedValueOnce("The file is away.");
    await set("shape", "true", "change");
    expect(get(".nw-results__canvas").hidden).toBe(true);
    await set("shape", "", "change");
    expect(get(".nw-results__canvas").hidden).toBe(false);
  });

  it("asks for a factor where none can be suggested", async () => {
    const shift = vi.fn(async (_r: string, _v: string, step: number) => shiftOf([0, 0, step === 0 ? 0 : 0.01]));
    const { set, get } = await viewOf(MOVING, { shift });
    await set("step", "0", "input");
    await set("shape", "times", "change");
    const hint = (): string => get("[data-result-shape-hint]").textContent!;
    expect(hint()).toContain("Type a factor. Until then it is 1, also in saved pictures and in Blender.");
    await set("shape-factor", "3", "change");
    expect(hint()).not.toContain("Type a factor");
    const moving = await viewOf(MOVING);
    await moving.set("shape", "times", "change");
    expect(moving.get("[data-result-shape-hint]").textContent).not.toContain("Type a factor");
  });

  it("suggests a factor of one digit, and none when nothing moves", () => {
    expect([[0.01, 1.4], [0.001, 1], [0.02, 1], [5, 1], [1e-12, 1], [0, 1]].map(([longest, size]) => suggestedFactor(longest!, size!))).toEqual([10, 100, 5, 1, 1e6, null]);
  });

  it("keeps a place on a face that bends", () => {
    const surface = readSurface(surfaceOf());
    for (const point of [[0.7, 0.2, 0], [0.2, 0.7, 0]] as [number, number, number][]) {
      const on = onFace(surface, 0, point);
      placeOf(surface, on).forEach((x, axis) => expect(x).toBeCloseTo(point[axis]!));
      // Only the corner that is not in the triangle of the other place moves.
      const by = new Float32Array(12);
      by[point[0] > point[1] ? 11 : 5] = 1;
      const bent = { ...surface, places: movedPlaces(surface.places, { longest: 1, by }, 3) };
      expect(placeOf(bent, on)[2]).toBeCloseTo(0);
    }
  });
});
