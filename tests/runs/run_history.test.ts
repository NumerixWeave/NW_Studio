import { afterEach, describe, expect, it, vi } from "vitest";
import {
  createRunRecorder,
  optionsText,
  startedText,
  stateOf,
  type RunDetails,
  type RunEntry,
  type RunHistoryShell,
  type ResultsOffer,
} from "../../src/platform/run_history.ts";
import { createRunStore, type RunSnapshot, type RunStore } from "../../src/platform/run_store.ts";
import { mountRunsPage, type RunsPageOptions } from "../../src/workflows/runs_page.ts";

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
const put = (store: RunStore, change: Partial<RunSnapshot>): void => void store.replace({ ...store.getState(), ...change });

const RUNS: RunEntry[] = [
  { run_id: "r3", name: "bar", started_ms: 3000, record: { app_id: "tifem", state: "done", options: { processes: 2 } } },
  { run_id: "r2", name: "plate", started_ms: 2000, record: { app_id: "tifem", state: "failed", exit_code: 3 } },
  { run_id: "r1", name: "bar", started_ms: 1000, record: null },
];
const DETAILS: RunDetails = {
  folder: "/r/r3",
  shown: "/r/r3/config.yaml",
  config: "/r/r3/config.yaml",
  has_setup: true,
  viewable: "results/all.pvd",
  has_results: false,
  has_log: true,
};

async function pageOf(change: Partial<RunHistoryShell> = {}, options: Partial<RunsPageOptions> = {}) {
  const shell = {
    list: vi.fn(async () => ({ runs: RUNS, problem: null })),
    details: vi.fn(async () => DETAILS),
    log: vi.fn(async () => "the log"),
    setup: vi.fn(async () => ({})),
    record: vi.fn(async () => undefined),
    openInParaview: vi.fn(async () => undefined),
    offer: vi.fn(async () => ({ shown: ["960 elements"], missing: ["Units are not known."], is_beside: true })),
    makeReadable: vi.fn(async () => undefined),
    chooseMesh: vi.fn(async (): Promise<ResultsOffer | null> => null),
    addFolder: vi.fn(async (): Promise<string | null> => null),
    removeFolder: vi.fn(async () => undefined),
    ...change,
  };
  const store = createRunStore();
  const host = document.createElement("div");
  document.body.appendChild(host);
  const all = {
    shell,
    runs: store,
    currentCase: () => ({ appId: "tifem", name: "bar", path: "/cases/bar.yaml" }),
    appLabel: (id: string) => id.toUpperCase(),
    showFolder: vi.fn(async () => undefined),
    openSetup: vi.fn(async () => undefined),
    onCancel: vi.fn(),
    mountResults: vi.fn(() => vi.fn()),
    ...options,
  };
  const page = mountRunsPage(host, all);
  await page.refresh();
  const press = async (selector: string): Promise<void> => {
    host.querySelector<HTMLElement>(selector)!.click();
    await settle();
  };
  const ids = () => [...host.querySelectorAll("[data-run-id]")].map((item) => item.getAttribute("data-run-id"));
  return { ...all, shell, store, host, page, press, ids };
}

afterEach(() => document.body.replaceChildren());

describe("the note about a run", () => {
  it("records the start and the end once, in order, also without knowing the start", async () => {
    const store = createRunStore();
    const noted: unknown[] = [];
    let release = (): void => {};
    const record = vi.fn(async (id: string, entry: object, files: object) => {
      if (noted.length === 0) await new Promise<void>((resolve) => (release = resolve));
      noted.push([id, entry, files]);
    });
    const recorder = createRunRecorder(store, { record });
    recorder.expect({ app_id: "tifem", name: "bar", options: { processes: 2 } }, { mine: 1 });
    put(store, { phase: "running", runId: "r1" });
    put(store, { phase: "running", lastSequence: 4 });
    put(store, { phase: "failed", exitCode: 3, logs: [{ sequence: 1, stream: "stderr", text: "Traceback\n" }] });
    await settle();
    expect(noted).toEqual([]);
    release();
    await settle();
    const origin = { app_id: "tifem", name: "bar", options: { processes: 2 } };
    expect(noted).toEqual([
      ["r1", { ...origin, state: "running", exit_code: null }, { setup: { mine: 1 } }],
      ["r1", { ...origin, state: "failed", exit_code: 3 }, { log: "Traceback" }],
    ]);
    put(store, { phase: "completed", runId: "r2", exitCode: 0, logs: [] });
    await settle();
    expect(noted[2]).toEqual(["r2", { state: "done", exit_code: 0 }, {}]);
  });

  it("goes on after a note that could not be written", async () => {
    const store = createRunStore();
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const record = vi.fn().mockRejectedValueOnce(new Error("disk full")).mockResolvedValue(undefined);
    createRunRecorder(store, { record });
    put(store, { phase: "running", runId: "r1" });
    put(store, { phase: "completed" });
    await settle();
    expect(record).toHaveBeenCalledTimes(2);
    expect(warn).toHaveBeenCalledOnce();
    warn.mockRestore();
  });

  it("describes state, start and options", () => {
    const entry = (state?: string): RunEntry => ({ ...RUNS[0]!, record: state ? { state } : null });
    expect(stateOf(entry("running"), "r3").text).toBe("Running");
    expect(stateOf(entry("running"), null).text).toBe("Ended with Studio");
    expect(stateOf(entry(), null).text).toBe("End not known");
    expect(stateOf(RUNS[1]!, null).text).toBe("Failed (exit code 3)");
    expect(optionsText({ backend: "cpu", processes: 2, launcher: null })).toBe("backend cpu · processes 2");
    expect(optionsText(null)).toBe("Default settings");
    const day = new Date(2026, 4, 3, 9, 5);
    expect(startedText(day.getTime(), day)).toBe("Today 09:05");
    expect(startedText(day.getTime(), new Date(2026, 4, 4))).toBe("3 May 2026, 09:05");
  });
});

describe("runs without an index of their results", () => {
  it("offers to make one, and shows the results only after the click", async () => {
    let isReadable = false;
    const details = vi.fn(async () => ({ ...DETAILS, can_index: !isReadable, has_results: isReadable }));
    const makeReadable = vi.fn(async () => void (isReadable = true));
    const page = await pageOf({ details, makeReadable });
    await settle();
    const offer = page.host.querySelector("[data-results-offer]")!;
    expect(offer.textContent).toContain("960 elements");
    expect(offer.textContent).toContain("Units are not known.");
    expect(offer.textContent).toContain("adds one file, view.json, beside the results");
    expect(page.host.querySelector("[data-run-action='results']")).toBeNull();
    expect(makeReadable).not.toHaveBeenCalled();
    await page.press("[data-make-readable]");
    expect(makeReadable).toHaveBeenCalledWith("r3");
    expect(page.host.querySelector("[data-results-offer]")).toBeNull();
    expect(page.host.querySelector("[data-run-action='results']")).not.toBeNull();
  });

  it("says why there can be none, and where the list goes for a run elsewhere", async () => {
    const details = vi.fn(async () => ({ ...DETAILS, can_index: true }));
    const refused = await pageOf({ details, offer: vi.fn(async () => Promise.reject("computed in several pieces")) });
    await settle();
    expect(refused.host.querySelector("[data-results-offer]")!.textContent).toContain("several pieces");
    expect(refused.host.querySelector("[data-make-readable]")).toBeNull();

    const offer = vi.fn(async () => ({ shown: ["a"], missing: [], is_beside: false }));
    const failing = await pageOf({ details, offer, makeReadable: vi.fn(async () => Promise.reject("disk full")) });
    await settle();
    expect(failing.host.querySelector("[data-results-offer]")!.textContent).toContain("in a folder of its own");
    await failing.press("[data-make-readable]");
    expect(failing.host.querySelector("[data-results-offer] [role='status']")!.textContent).toBe("disk full");
    expect(failing.host.querySelector<HTMLButtonElement>("[data-make-readable]")!.disabled).toBe(false);
  });

  it("updates its own list only when there is news, and opens the results again", async () => {
    const details = vi.fn(async () => ({ ...DETAILS, has_results: true, can_renew: true }));
    let isNews = false;
    const offer = vi.fn(async () => ({ shown: ["3 steps, 0 to 9"], missing: [], is_beside: true, before: "2 steps, 0 to 5", is_news: isNews }));
    const makeReadable = vi.fn(async () => void (isNews = false));
    const close = vi.fn();
    const mountResults = vi.fn((place: HTMLElement) => {
      place.append("a picture");
      return close;
    });
    const page = await pageOf({ details, offer, makeReadable }, { mountResults });
    const section = () => page.host.querySelector<HTMLElement>("[data-results-offer]")!;
    await settle();
    expect(section().hidden).toBe(true);
    await page.press("[data-run-action='results']");
    isNews = true;
    await page.page.refresh();
    await settle();
    expect(section().hidden).toBe(false);
    expect(section().textContent).toContain("2 steps, 0 to 5");
    expect(section().textContent).toContain("3 steps, 0 to 9");
    expect(close).not.toHaveBeenCalled();
    await page.press("[data-make-readable]");
    await settle();
    expect(close).toHaveBeenCalledOnce();
    expect(mountResults).toHaveBeenCalledTimes(2);
    expect(page.host.textContent!.split("a picture")).toHaveLength(2);
    expect(section().hidden).toBe(true);
  });

  it("keeps the open results when the list cannot be updated", async () => {
    const details = vi.fn(async () => ({ ...DETAILS, has_results: true, can_renew: true }));
    const offer = vi.fn(async () => ({ shown: [], missing: [], is_beside: true, is_news: true }));
    const close = vi.fn();
    const page = await pageOf({ details, offer, makeReadable: vi.fn(async () => Promise.reject("disk full")) }, { mountResults: vi.fn(() => close) });
    await settle();
    await page.press("[data-run-action='results']");
    await page.press("[data-make-readable]");
    expect(page.host.querySelector("[data-results-offer]")!.textContent).toContain("disk full");
    expect(close).not.toHaveBeenCalled();
    const silent = await pageOf({ details, offer: vi.fn(async () => Promise.reject("several outputs")) });
    await settle();
    expect(silent.host.querySelector<HTMLElement>("[data-results-offer]")!.hidden).toBe(true);
  });

  it("asks for the mesh file, and says what it gives or why it is not used", async () => {
    const details = vi.fn(async () => ({ ...DETAILS, has_results: true, can_renew: true }));
    const without = { shown: ["960 elements"], missing: [], is_beside: true, is_news: false, choose_mesh: "The mesh file plate.inp is away." };
    const found = { ...without, shown: ["2 regions, from the mesh file plate.inp"], is_news: true };
    const answers = [async () => null, async () => Promise.reject("plate.inp is not used"), async () => found];
    const chooseMesh = vi.fn(async (): Promise<ResultsOffer | null> => answers.shift()!());
    const page = await pageOf({ details, offer: vi.fn(async () => without), chooseMesh });
    await settle();
    const section = page.host.querySelector<HTMLElement>("[data-results-offer]")!;
    expect(section.hidden).toBe(false);
    expect(section.textContent).toContain("plate.inp is away");
    expect(section.querySelector("[data-make-readable]")).toBeNull();
    await page.press("[data-choose-mesh]");
    expect(section.querySelector("[role='status']")!.textContent).toBe("");
    await page.press("[data-choose-mesh]");
    expect(section.querySelector("[role='status']")!.textContent).toBe("plate.inp is not used");
    section.querySelector<HTMLElement>("[data-choose-mesh]")!.focus();
    await page.press("[data-choose-mesh]");
    expect(section.textContent).toContain("2 regions, from the mesh file plate.inp");
    expect(document.activeElement).toBe(section.querySelector("[data-make-readable]"));
    expect(page.shell.makeReadable).not.toHaveBeenCalled();
    await page.press("[data-make-readable]");
    expect(page.shell.makeReadable).toHaveBeenCalledWith("r3");
  });

  it("waits with the offer until the run has ended", async () => {
    const page = await pageOf({ details: vi.fn(async () => ({ ...DETAILS, can_index: true })) });
    put(page.store, { phase: "running", runId: "r3" });
    await settle();
    expect(page.host.querySelector("[data-results-offer]")).toBeNull();
  });

  it("adds the runs of a folder, shows the first, and takes the folder off again", async () => {
    const far: RunEntry = { run_id: "/far/one", name: "one", started_ms: 1, record: null, added: "/far" };
    let isAdded = false;
    const list = vi.fn(async () => ({ runs: isAdded ? [...RUNS, far] : RUNS, problem: null }));
    const addFolder = vi.fn(async (): Promise<string | null> => {
      isAdded = true;
      return "/far/one";
    });
    const removeFolder = vi.fn(async () => void (isAdded = false));
    const page = await pageOf({ list, addFolder, removeFolder });
    expect(page.host.querySelector("[data-run-action='remove']")).toBeNull();
    await page.press("[data-add-runs]");
    expect(page.host.querySelector("[aria-pressed='true']")!.getAttribute("data-run-id")).toBe("/far/one");
    await page.press("[data-run-action='remove']");
    expect(removeFolder).toHaveBeenCalledWith("/far");
    expect(page.ids()).toEqual(["r3", "r1", "r2"]);
  });

  it("shows added folders without runs, and takes them off the list", async () => {
    let folders = [
      { folder: "/away", runs: 0, problem: "This folder is not available now." },
      { folder: "/empty", runs: 0, problem: null },
      { folder: "/many", runs: 3, problem: "Studio did not look at 5 others." },
    ];
    const list = vi.fn(async () => ({ runs: RUNS, problem: null, folders }));
    const removeFolder = vi.fn(async (gone: string) => void (folders = folders.filter(({ folder }) => folder !== gone)));
    const page = await pageOf({ list, removeFolder });
    const shown = () => [...page.host.querySelectorAll("[data-added-folders] li span")].map((item) => item.textContent);
    expect(shown()).toEqual([
      "/away: This folder is not available now.",
      "/empty: No runs in it now.",
      "/many: 3 runs. Studio did not look at 5 others.",
    ]);
    await page.press("[data-remove-folder='/away']");
    expect(removeFolder).toHaveBeenCalledWith("/away");
    expect(shown()).toHaveLength(2);
    folders = [];
    await page.page.refresh();
    expect(page.host.querySelector<HTMLElement>("[data-added-folders]")!.hidden).toBe(true);
    const failing = await pageOf({
      list: vi.fn(async () => ({ runs: [], problem: null, folders: [{ folder: "/x", runs: 0, problem: null }] })),
      removeFolder: vi.fn(async () => Promise.reject("disk full")),
    });
    await failing.press("[data-remove-folder='/x']");
    expect(failing.host.querySelector("[role='status']")!.textContent).toBe("disk full");
  });

  it("says why a folder was not added", async () => {
    const page = await pageOf({ addFolder: vi.fn(async () => Promise.reject("Studio finds no run in /far.")) });
    await page.press("[data-add-runs]");
    expect(page.host.querySelector("[role='status']")!.textContent).toBe("Studio finds no run in /far.");
    expect(page.ids()).toEqual(["r3", "r1", "r2"]);
  });
});

describe("the runs page", () => {
  it("puts the runs of the open case first and shows the latest one", async () => {
    const { host, ids } = await pageOf();
    expect(ids()).toEqual(["r3", "r1", "r2"]);
    expect([...host.querySelectorAll("h2")].map((title) => title.textContent)).toEqual(["Runs of this case", "Other runs"]);
    expect(host.querySelector("[data-run-detail]")!.textContent).toContain("processes 2");
    expect(host.querySelector("[aria-pressed='true']")!.getAttribute("data-run-id")).toBe("r3");
  });

  it("filters by name, application and state", async () => {
    const { host, ids } = await pageOf();
    const filter = host.querySelector("input")!;
    filter.value = "tifem failed";
    filter.dispatchEvent(new Event("input"));
    expect(ids()).toEqual(["r2"]);
    filter.value = "zzz";
    filter.dispatchEvent(new Event("input"));
    expect(host.querySelector("[role='status']")!.textContent).toBe("No run matches.");
  });

  it("opens results, folder, setup and log, and says what went wrong", async () => {
    const page = await pageOf({ openInParaview: vi.fn(async () => Promise.reject("ParaView was not found")) });
    await page.press("[data-run-action='paraview']");
    expect(page.host.querySelector(".nw-runs__message")!.textContent).toBe("ParaView was not found");
    await page.press("[data-run-action='folder']");
    expect(page.showFolder).toHaveBeenCalledWith("/r/r3/config.yaml");
    await page.press("[data-run-action='setup']");
    expect(page.openSetup).toHaveBeenCalledWith("r3", DETAILS);
    await page.press("[data-run-action='log']");
    expect(page.host.querySelector<HTMLElement>("[data-run-log]")!.hidden).toBe(false);
    expect(page.host.querySelector("[data-run-log]")!.textContent).toBe("the log");
  });

  it("does not offer ParaView without a file for it", async () => {
    const { host } = await pageOf({ details: vi.fn(async () => ({ ...DETAILS, viewable: null, has_log: false, has_setup: false, config: null })) });
    expect(host.querySelector("[data-run-action='setup']")).toBeNull();
    expect(host.querySelector("[data-run-action='paraview']")).toBeNull();
    expect(host.querySelector("[data-run-action='log']")).toBeNull();
    expect(host.textContent).toContain("no file that ParaView opens");
  });

  it("follows the run that is going on", async () => {
    const { host, store, press, onCancel, shell } = await pageOf();
    put(store, { phase: "running", runId: "r3", progress: { stage: "solving", step: 3, total_steps: 10 } as never });
    await settle();
    expect(shell.list).toHaveBeenCalledTimes(2);
    expect(host.querySelector("[data-run-progress-text]")!.textContent).toBe("solving · step 3 of 10");
    await press("[data-run-action='cancel']");
    expect(onCancel).toHaveBeenCalled();
    put(store, { phase: "failed", exitCode: 9 });
    await settle();
    expect(host.querySelector("[data-run-action='cancel']")).toBeNull();
    // The note on disk is older than what Studio has just seen.
    expect(host.querySelector("[data-run-detail]")!.textContent).toContain("Failed (exit code 9)");
  });

  it("explains an empty or unavailable list", async () => {
    const empty = await pageOf({ list: vi.fn(async () => ({ runs: [], problem: null })) });
    expect(empty.host.textContent).toContain("no runs in the results folder yet");
    const failed = await pageOf({ list: vi.fn(async () => Promise.reject("Results are kept in a temporary folder")) });
    expect(failed.host.textContent).toContain("temporary folder");
  });

  it("lists runs of frozen versions with the open case, and shows notes of a run", async () => {
    const frozen: RunEntry = { run_id: "/cases/frozen/bar-1/runs/x", name: "", started_ms: 4000, record: { app_id: "tifem" }, frozen: true };
    const noted: RunEntry = { ...RUNS[0]!, record: { ...RUNS[0]!.record, notes: ["nothing holds z"] } };
    const { host, shell, press, ids } = await pageOf({ list: vi.fn(async () => ({ runs: [frozen, noted], problem: "The results folder is away." })) });
    expect(shell.list).toHaveBeenCalledWith("/cases/bar.yaml");
    expect(ids()[0]).toBe(frozen.run_id);
    expect(host.textContent).toContain("The results folder is away.");
    expect(host.querySelector("[data-run-detail]")!.textContent).toContain("In a terminal, from a frozen case");
    await press("[data-run-id='r3']");
    expect(host.querySelector("[data-run-notes]")!.textContent).toBe("nothing holds z");
  });

  it("shows the results in the page, and keeps them until they are closed or another run is chosen", async () => {
    const close = vi.fn();
    const mountResults = vi.fn((place: HTMLElement) => {
      place.textContent = "the picture";
      return close;
    });
    const details = vi.fn(async () => ({ ...DETAILS, has_results: true }));
    const { page, press, host } = await pageOf({ details }, { mountResults });
    const button = () => host.querySelector('[data-run-action="results"]')!;
    await press('[data-run-action="results"]');
    expect(mountResults).toHaveBeenCalledWith(expect.any(HTMLElement), "r3");
    expect(button().textContent).toBe("Close the results");
    await page.refresh();
    expect(host.textContent).toContain("the picture");
    expect(button().textContent).toBe("Close the results");
    expect(close).not.toHaveBeenCalled();
    await press('[data-run-action="results"]');
    expect(close).toHaveBeenCalledOnce();
    expect(host.textContent).not.toContain("the picture");
    await press('[data-run-action="results"]');
    await press('[data-run-id="r2"]');
    expect(close).toHaveBeenCalledTimes(2);
    expect(host.textContent).not.toContain("the picture");
    await press('[data-run-action="results"]');
    page.destroy();
    expect(close).toHaveBeenCalledTimes(3);
  });

  it("never shows the results of one run under the name of another", async () => {
    let release = (): void => {};
    const details = vi.fn(async (id: string) => {
      if (id === "r2") await new Promise<void>((resolve) => (release = resolve));
      return { ...DETAILS, has_results: true };
    });
    const close = vi.fn();
    const mountResults = vi.fn((place: HTMLElement, id: string) => {
      place.textContent = `picture of ${id}`;
      return close;
    });
    const { press, host } = await pageOf({ details }, { mountResults });
    await press('[data-run-id="r2"]');
    expect(host.querySelector("[data-run-detail]")!.hasAttribute("inert")).toBe(true);
    await press('[data-run-action="results"]');
    release();
    await settle();
    expect(host.textContent).not.toContain("picture of r3");
    expect(close).toHaveBeenCalledOnce();
    expect(host.querySelector("[data-run-detail]")!.hasAttribute("inert")).toBe(false);
    expect(host.querySelector('[data-run-action="results"]')!.textContent).toBe("Show the results");
  });

  it("offers the results of a run only when it has ended", async () => {
    const { store, host } = await pageOf({ details: vi.fn(async () => ({ ...DETAILS, has_results: true })) });
    put(store, { phase: "running", runId: "r3" });
    await settle();
    expect(host.querySelector('[data-run-action="results"]')).toBeNull();
    expect(host.textContent).toContain("when the run has ended");
    put(store, { phase: "completed", exitCode: 0 });
    await settle();
    expect(host.querySelector('[data-run-action="results"]')).not.toBeNull();
  });
});
