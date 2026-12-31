import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  getClusters,
  installClusters,
  jobName,
  jobState,
  lookText,
  resourceFields,
  type ClusterShell,
  type FetchOffer,
  type Job,
  type Jobs,
  type Look,
  type Looked,
  type Outcome,
  type Seen,
  type ShownPlan,
  type Target,
} from "../../src/platform/cluster_client.ts";
import { createRunStore } from "../../src/platform/run_store.ts";
import type { RunHistoryShell } from "../../src/platform/run_history.ts";
import { renderClusterSection } from "../../src/workflows/cluster_section.ts";
import { openClusterDialog } from "../../src/workflows/cluster_submit.ts";
import { mountRunsPage } from "../../src/workflows/runs_page.ts";
import { mountWhereToRun } from "../../src/workflows/where_to_run.ts";

const settle = async (): Promise<void> => {
  for (let turn = 0; turn < 12; turn += 1) await Promise.resolve();
};
const DIGEST = "a".repeat(64);
const NOT_YET = "The installed NumerixWeave cannot pack a case for a cluster yet.";

const look = (state: Look["state"], extra: Partial<Look> = {}): Look => ({
  state,
  word: null,
  exit_code: null,
  started_at: null,
  ended_at: null,
  looked_ms: Date.now(),
  ...extra,
});
const job = (id: string, extra: Partial<Job> = {}): Job => ({
  id,
  job_id: "41",
  is_unsure: false,
  target: "small",
  name: `case-${id}`,
  submitted_at: new Date().toISOString(),
  run_folder: `/scratch/${id}`,
  can_fetch: true,
  is_own: true,
  is_missing: false,
  about_exit: null,
  unfinished: false,
  last: null,
  before: null,
  fetched: [],
  ...extra,
});
const jobsOf = (jobs: Job[], extra: Partial<Jobs> = {}): Jobs => ({
  jobs,
  open: [],
  left_out: 0,
  problem: null,
  sending: null,
  fetching: null,
  ended: [],
  elsewhere: [],
  ...extra,
});
const PLAN: ShownPlan = {
  plan: {
    target: "small",
    name: "beam",
    run_folder: "~/runs/@RUN_ID@",
    script: "#JOB --time=01:00:00\npython run.py",
    resources: null,
    files: 3,
    bytes: 2_000_000,
    exclude: ["*.tmp"],
    left_out: null,
    fetch: ["out"],
    digest: DIGEST,
  },
  command: ["python", "two words"],
  folder: "/cases/beam",
  resources: { time: "01:00:00", gpus: 0, memory: null },
  packed: null,
  held: { files: 4, bytes: 2_000_100, links: 1, largest: [{ path: "mesh.inp", bytes: 1_900_000 }] },
};

function shellOf(change: Partial<ClusterShell> = {}) {
  return {
    settings: vi.fn(async () => ({ program: "/bin/runner", words: ["api"], folder: null, own_jobs: 0 })),
    chooseProgram: vi.fn(async () => undefined),
    chooseStart: vi.fn(async () => undefined),
    clearStart: vi.fn(async () => undefined),
    saveWords: vi.fn(async () => undefined),
    removeProgram: vi.fn(async () => undefined),
    targets: vi.fn(async () => [
      { name: "large", kind: "pbs", is_default: false, partitions: [], nw_program: "/opt/nw/bin/numerixweave-capabilities" as string | null, kinds: {}, resources: { ncpus: 2 } },
      { name: "small", kind: "slurm", is_default: true, partitions: ["short"], nw_program: null, kinds: {}, resources: { partition: "short", memory: null, gpus: 0, time: "01:00:00" } },
    ] as Target[]),
    caseProblem: vi.fn(async (): Promise<string | null> => NOT_YET),
    check: vi.fn(async () => ({ answers: false, message: "no route" as string | null })),
    chooseFolder: vi.fn(async (): Promise<string | null> => "/cases/beam"),
    plan: vi.fn(async () => PLAN),
    submit: vi.fn(async (): Promise<Outcome> => ({ end: "submitted", repeated: false, job: { id: "a", job_id: "41", target: "small", name: "beam" } })),
    askAgain: vi.fn(async (): Promise<Outcome> => ({ end: "open", message: "" })),
    setAside: vi.fn(async () => undefined),
    stopSending: vi.fn(async () => undefined),
    jobs: vi.fn(async () => jobsOf([])),
    look: vi.fn(async (): Promise<Looked> => ({ seen: { last: look("running"), before: null, fetched: [] }, problem: null, is_silent: false })),
    dismiss: vi.fn(async () => undefined),
    log: vi.fn(async (): Promise<string | null> => "step 1"),
    cancel: vi.fn(async () => undefined),
    fetchOffer: vi.fn(async () => ({ size: { files: 2, bytes: 3e9, incomplete: [] } as FetchOffer["size"], problem: null, free: 1e10, unfinished: null })),
    fetch: vi.fn(async () => "a"),
    fetching: vi.fn(async () => null),
    stopFetching: vi.fn(async () => undefined),
    ...change,
  } satisfies ClusterShell;
}

const $ = (selector: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`${selector} is not there`);
  return found;
};
const press = async (selector: string): Promise<void> => {
  $(selector).click();
  await settle();
};
const type = (selector: string, value: string): void => {
  const control = $(selector) as HTMLInputElement;
  control.value = value;
  control.dispatchEvent(new Event("input", { bubbles: true }));
};

beforeEach(() => vi.useFakeTimers({ now: new Date(2026, 4, 3, 9, 5) }));
afterEach(() => {
  vi.clearAllTimers();
  vi.useRealTimers();
  installClusters(null);
  document.body.replaceChildren();
});

describe("words for jobs", () => {
  it("never calls a job running when nobody could look", () => {
    const seen: Seen = { last: look("running"), before: null, fetched: [] };
    expect(jobState(seen).text).toBe("Running");
    expect(jobState(seen, "no route").text).toBe("Not known: no answer");
    expect(lookText(seen, "no route")).toBe("Today 09:05. It was running then.");
    expect(jobState({ ...seen, last: null }).text).toBe("Not looked at yet");
    const forgotten: Seen = { last: look("unknown"), before: look("running"), fetched: [] };
    expect(jobState(forgotten).tone).toBe("problem");
    expect(lookText(forgotten)).toContain('last known state is "running"');
    const failed: Seen = { last: look("failed", { word: "TIMEOUT" }), before: null, fetched: [] };
    expect(jobState(failed, "no route").text).toBe("Failed (TIMEOUT)");
  });

  it("names jobs and orders resources", () => {
    expect(jobName("Bar, 2 mm/μ")).toBe("Bar-2-mm");
    expect(jobName("///")).toBe("case");
    expect(resourceFields({ place: null, gpus: 1, new_field: 1, time: "1" })).toEqual(["time", "gpus", "place", "new_field"]);
  });
});

describe("sending a job", () => {
  const openDialog = async (change: Partial<ClusterShell> = {}, casePath: string | null = "/cases/beam.yaml") => {
    const shell = shellOf(change);
    const onEnd = vi.fn();
    openClusterDialog({ shell, casePath, caseName: "my beam", onEnd });
    await settle();
    return { shell, onEnd };
  };
  const fill = async (): Promise<void> => {
    await press("[data-cluster-action='folder']");
    type("#nw-cluster-command", "python\n two words \n\n");
    type("#nw-cluster-fetch", "out\n");
  };

  it("submits only the plan on the screen, after its own click", async () => {
    const { shell, onEnd } = await openDialog();
    expect($("[data-case-problem]").textContent).toBe(NOT_YET);
    expect([...($("#nw-cluster-what") as HTMLSelectElement).options].map((item) => item.value)).toEqual(["folder"]);
    await fill();
    expect(document.querySelector("[data-cluster-action='submit']")).toBeNull();
    await press("[data-cluster-action='plan']");
    expect(shell.plan).toHaveBeenCalledWith({
      target: "small",
      name: "my-beam",
      source: { kind: "folder", command: ["python", "two words"], fetch: ["out"] },
      resources: {},
    });
    const plan = $("[data-cluster-plan]").textContent!;
    for (const part of ["3 files, 2.0 MB", "mesh.inp (1.9 MB)", "python 'two words'", "1 of 4 files", "*.tmp", "1 link", "GPUs: 0", "The job file below decides", "Names between @ signs are filled in on the cluster"]) {
      expect(plan).toContain(part);
    }
    expect($("[data-cluster-script]").textContent).toBe(PLAN.plan.script);
    expect(shell.submit).not.toHaveBeenCalled();
    await press("[data-cluster-action='submit']");
    expect(shell.submit.mock.calls).toEqual([[DIGEST]]);
    expect(onEnd).toHaveBeenCalledOnce();
    expect(document.querySelector("[data-cluster-action='submit']")).toBeNull();
  });

  it("sends only what was changed, and shows what the job file really asks for", async () => {
    const target: Target = {
      name: "gpu", kind: "slurm", is_default: true, partitions: [], nw_program: null,
      kinds: { cpus_per_task: "number", cpus_per_gpu: "number", account: "text" },
      resources: { cpus_per_task: null, cpus_per_gpu: 12, account: null, time: "04:00:00" },
    };
    const plan = vi.fn(async () => ({ ...PLAN, plan: { ...PLAN.plan, resources: { cpus_per_task: 4, cpus_per_gpu: null, account: null, time: "04:00:00" } } }));
    await openDialog({ targets: vi.fn(async () => [target]), plan });
    await fill();
    expect(($("[data-cluster-resource='cpus_per_task']") as HTMLInputElement).type).toBe("number");
    expect(($("[data-cluster-resource='account']") as HTMLInputElement).type).toBe("text");
    type("[data-cluster-resource='cpus_per_task']", "4");
    await press("[data-cluster-action='plan']");
    expect(plan.mock.calls).toEqual([[expect.objectContaining({ resources: { cpus_per_task: 4 } })]]);
    const text = $("[data-cluster-plan]").textContent!;
    expect(text).toContain("The job file asks forTime limit: 04:00:00, Processors: 4.");
    expect(text).toContain("Processors for each GPU: not set instead of 12");
    // A default that is taken away is a change too.
    type("[data-cluster-resource='cpus_per_gpu']", "");
    await press("[data-cluster-action='plan']");
    expect(plan.mock.calls.at(-1)).toEqual([expect.objectContaining({ resources: { cpus_per_task: 4, cpus_per_gpu: null } })]);
    expect($("[data-cluster-plan]").textContent).not.toContain("instead of");
  });

  it("names the files that are left out", async () => {
    const left_out = { files: 1, entries: 1, names: ["results/"] };
    await openDialog({ plan: vi.fn(async () => ({ ...PLAN, plan: { ...PLAN.plan, left_out } })) });
    await fill();
    await press("[data-cluster-action='plan']");
    expect($("[data-cluster-note]").textContent).toContain("not sent: results/. It leaves out *.tmp.");
  });

  it("takes the plan away with every change, also one made while it was planned", async () => {
    let answer = (_: ShownPlan): void => {};
    const plan = vi.fn(async () => PLAN);
    await openDialog({ plan });
    await fill();
    await press("[data-cluster-action='plan']");
    type("[data-cluster-resource='gpus']", "2");
    expect(document.querySelector("[data-cluster-action='submit']")).toBeNull();
    plan.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    await press("[data-cluster-action='plan']");
    type("[data-cluster-resource='gpus']", "3");
    answer(PLAN);
    await settle();
    expect(document.querySelector("[data-cluster-action='submit']")).toBeNull();
  });

  it("refuses a number that is none, and a job without a folder", async () => {
    const { shell } = await openDialog();
    await press("[data-cluster-action='plan']");
    expect($("[data-cluster-message]").textContent).toContain("Choose the folder");
    await fill();
    type("[data-cluster-resource='gpus']", "1.5");
    await press("[data-cluster-action='plan']");
    expect($("[data-cluster-message]").textContent).toContain("whole number");
    expect(shell.plan).not.toHaveBeenCalled();
  });

  it("says when nobody knows whether there is a job", async () => {
    await openDialog({ submit: vi.fn(async (): Promise<Outcome> => ({ end: "open", message: "The connection was closed." })) });
    await fill();
    await press("[data-cluster-action='plan']");
    await press("[data-cluster-action='submit']");
    expect($("[data-cluster-message]").textContent).toMatch(/There may be a job or not: The connection was closed.*never makes a second job/);
  });

  it("keeps the form after the cluster has refused the job, for a new plan and a new click", async () => {
    const refused = "The cluster refused the job: Invalid account";
    const { shell, onEnd } = await openDialog({ submit: vi.fn(async (): Promise<Outcome> => ({ end: "refused", message: refused })) });
    await fill();
    type("[data-cluster-resource='partition']", "wrong");
    await press("[data-cluster-action='plan']");
    await press("[data-cluster-action='submit']");
    expect($("[data-cluster-message]").textContent).toContain(refused);
    expect(onEnd).toHaveBeenCalledOnce();
    expect(document.querySelector("[data-cluster-action='submit']")).toBeNull();
    type("[data-cluster-resource='partition']", "gpu");
    await press("[data-cluster-action='plan']");
    expect(shell.plan.mock.calls.at(-1)).toEqual([expect.objectContaining({ source: { kind: "folder", command: ["python", "two words"], fetch: ["out"] }, resources: { partition: "gpu" } })]);
    await press("[data-cluster-action='submit']");
    expect(shell.submit).toHaveBeenCalledTimes(2);
  });

  it("packs the case itself when NumerixWeave can, and says what the click approves", async () => {
    const packed = {
      digest: "sha256:abc",
      title: "beam",
      application: "app",
      version: "1.2",
      lock: "/cases/frozen/beam-1/experiment.lock.json",
      warnings: ["The mesh is coarse."],
      differences: [],
      options: { backend: "cuda" },
    };
    const plan = vi.fn(async () => ({ ...PLAN, packed }));
    const { shell } = await openDialog({ caseProblem: vi.fn(async () => null), plan });
    expect($("[data-cluster-action='folder']").closest<HTMLElement>("[hidden]")).not.toBeNull();
    await press("[data-cluster-action='plan']");
    expect($("[data-cluster-message]").textContent).toContain("Choose what the case runs on");
    ($("#nw-cluster-backend") as HTMLSelectElement).value = "cuda";
    await press("[data-cluster-action='plan']");
    const source = { kind: "case", path: "/cases/beam.yaml", program: "numerixweave-capabilities", options: { backend: "cuda", processes: null } };
    expect(plan.mock.calls).toEqual([[expect.objectContaining({ source })]]);
    const text = $("[data-cluster-plan]").textContent!;
    for (const part of ["sha256:abc", "cuda, 1 process", "asks for no GPU", "approval.json", "names of folders of this computer", "The mesh is coarse."]) {
      expect(text).toContain(part);
    }
    expect(shell.submit).not.toHaveBeenCalled();
  });

  it("warns when the scheduler could start a case again", async () => {
    const packed = { digest: "d", title: "t", application: "a", version: "1", lock: "/l", warnings: [], differences: [], options: { backend: "cpu" } };
    const scripts: [string, boolean][] = [
      ["#!/bin/bash\n#SBATCH --time=1\nrun", true],
      ["#SBATCH --time=1\n#SBATCH --no-requeue\nrun", false],
      ["#SBATCH --time=1\n# no --no-requeue\nrun", true],
      ["#PBS -l walltime=1\nrun", true],
      ["#PBS -r y\nrun", true],
      ["#PBS -r n\nrun", false],
      ["#JOB x\nrun", false],
    ];
    let script = "";
    const plan = vi.fn(async () => ({ ...PLAN, packed, plan: { ...PLAN.plan, script } }));
    await openDialog({ caseProblem: vi.fn(async () => null), plan });
    ($("#nw-cluster-backend") as HTMLSelectElement).value = "cpu";
    for (const [text, isNoted] of scripts) {
      script = text;
      type("#nw-cluster-name", "a");
      await press("[data-cluster-action='plan']");
      expect($("[data-cluster-plan]").textContent!.includes("start the job again"), text).toBe(isNoted);
    }
  });

  it("proposes the path of NumerixWeave on each cluster until the user writes one", async () => {
    await openDialog({ caseProblem: vi.fn(async () => null) });
    const where = $("#nw-cluster-where") as HTMLSelectElement;
    const program = $("#nw-cluster-program") as HTMLInputElement;
    const choose = (name: string): void => {
      where.value = name;
      where.dispatchEvent(new Event("change"));
    };
    expect(program.value).toBe("numerixweave-capabilities");
    choose("large");
    expect(program.value).toBe("/opt/nw/bin/numerixweave-capabilities");
    type("#nw-cluster-program", "/mine");
    choose("small");
    expect(program.value).toBe("/mine");
  });

  it("asks to save a case that has no file yet", async () => {
    await openDialog({ caseProblem: vi.fn(async () => null) }, null);
    expect($("[data-case-problem]").textContent).toContain("save it first");
    expect([...($("#nw-cluster-what") as HTMLSelectElement).options]).toHaveLength(1);
  });
});

describe("where to run", () => {
  it("is not there without a cluster program, and offers no case that cannot be sent", async () => {
    const host = document.body.appendChild(document.createElement("div"));
    const onChange = vi.fn();
    const shell = shellOf();
    shell.settings.mockResolvedValueOnce({ program: null as unknown as string, words: [], folder: null, own_jobs: 0 });
    installClusters({ shell, currentCase: () => ({ name: "bar", path: "/c.yaml" }) });
    expect(getClusters()).not.toBeNull();
    mountWhereToRun(host, "where", onChange)();
    const stop = mountWhereToRun(host, "where", onChange);
    await settle();
    expect(shell.targets).toHaveBeenCalledOnce();
    const where = $("[data-where]") as HTMLSelectElement;
    expect([...where.options].map((item) => item.text)).toEqual(["This computer", "Cluster large", "Cluster small"]);
    expect($("[data-where-send]").hidden).toBe(true);
    where.value = "large";
    where.dispatchEvent(new Event("change"));
    expect(onChange).toHaveBeenLastCalledWith(false);
    expect($("[data-where-about]").textContent).toBe(NOT_YET);
    await press("[data-where-send]");
    expect(($("#nw-cluster-where") as HTMLSelectElement).value).toBe("large");
    stop();
  });
});

describe("settings", () => {
  it("shows whether the program works, and says that a cluster does not answer", async () => {
    const shell = shellOf();
    document.body.appendChild(renderClusterSection(shell));
    await settle();
    expect(shell.check).not.toHaveBeenCalled();
    await press("[data-cluster-check='small']");
    expect($("[data-cluster-section]").textContent).toContain("small: does not answer: no route");
    type("#nw-cluster-words", " api  v2 ");
    await press("[data-settings-action='cluster-words']");
    expect(shell.saveWords).toHaveBeenCalledWith(["api", "v2"]);
  });

  it("goes back to a folder of Studio only when another one is set", async () => {
    const shell = shellOf();
    document.body.appendChild(renderClusterSection(shell));
    await settle();
    expect(document.querySelector("[data-settings-action='cluster-start-clear']")).toBeNull();
    shell.settings.mockResolvedValue({ program: "/p", words: [], folder: "/work" as unknown as null, own_jobs: 0 });
    document.body.replaceChildren(renderClusterSection(shell));
    await settle();
    await press("[data-settings-action='cluster-start-clear']");
    expect(shell.clearStart).toHaveBeenCalledOnce();
  });

  it("warns before jobs are no longer listed", async () => {
    const shell = shellOf();
    shell.settings.mockResolvedValue({ program: "/p", words: [], folder: null, own_jobs: 2 });
    document.body.appendChild(renderClusterSection(shell));
    await settle();
    await press("[data-settings-action='cluster-start']");
    expect($("[data-confirm-dialog]").textContent).toContain("2 jobs of this Studio");
    await press("[data-confirm-answer='cancel']");
    expect(shell.chooseStart).not.toHaveBeenCalled();
    await press("[data-settings-action='cluster-start']");
    await press("[data-confirm-answer='confirm']");
    expect(shell.chooseStart).toHaveBeenCalledOnce();
  });
});

describe("jobs on the page Runs", () => {
  const RUNS = [{ run_id: "a", name: "bar", started_ms: 1, record: null }];
  const DETAILS = { folder: "/r/a", shown: "/r/a", config: null, has_setup: false, viewable: null, has_results: false, can_index: false, has_log: false };

  async function pageOf(change: Partial<ClusterShell>) {
    const shell = shellOf(change);
    const history = { list: vi.fn(async () => ({ runs: RUNS, problem: null })), details: vi.fn(async () => DETAILS) } as unknown as RunHistoryShell;
    const host = document.body.appendChild(document.createElement("div"));
    const page = mountRunsPage(host, {
      shell: history,
      runs: createRunStore(),
      currentCase: () => ({ appId: null, name: "bar", path: null }),
      appLabel: (id) => id,
      showFolder: vi.fn(),
      onCancel: vi.fn(),
      mountResults: vi.fn(() => vi.fn()),
      clusters: shell,
    });
    await page.refresh();
    await settle();
    return { shell, host, page };
  }
  const textOf = (id: string): string => $(`[data-job-id='${id}']`).textContent!;

  it("asks about own jobs that have not ended, in turn, and only in sight", async () => {
    const jobs = [job("a"), job("b", { last: look("done") }), job("c", { is_own: false }), job("d")];
    const { shell, host, page } = await pageOf({ jobs: vi.fn(async () => jobsOf([...jobs])) });
    expect(shell.look.mock.calls).toEqual([["a"], ["d"]]);
    expect(textOf("a")).toContain("Running");
    expect(textOf("c")).toContain("Not looked at yet");
    await vi.advanceTimersByTimeAsync(59_000);
    expect(shell.look).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(shell.look).toHaveBeenCalledTimes(4);
    jobs.push(job("e"));
    await page.refresh();
    await settle();
    expect(shell.look.mock.calls.at(-1)).toEqual(["e"]);
    shell.look.mockClear();
    host.hidden = true;
    await vi.advanceTimersByTimeAsync(600_000);
    expect(shell.look).not.toHaveBeenCalled();
  });

  it("says that the state is not known when a cluster is away, and asks it less often", async () => {
    const jobs = [job("a", { last: look("running") }), job("b")];
    const away = vi.fn(async (): Promise<Looked> => ({ seen: null, problem: "no route", is_silent: true }));
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf(jobs)), look: away });
    expect(shell.look).toHaveBeenCalledTimes(1);
    expect(textOf("a")).toContain("Not known: no answer");
    expect(textOf("a")).toContain("It was running then");
    expect(textOf("b")).toContain("Not known: no answer");
    await vi.advanceTimersByTimeAsync(110_000);
    expect(shell.look).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(shell.look).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(200_000);
    expect(shell.look).toHaveBeenCalledTimes(2);
  });

  it("cancels only after a question", async () => {
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf([job("a")])) });
    await press("[data-job-id='a']");
    await press("[data-job-action='cancel']");
    await press("[data-confirm-answer='cancel']");
    expect(shell.cancel).not.toHaveBeenCalled();
    await press("[data-job-action='cancel']");
    await press("[data-confirm-answer='confirm']");
    expect(shell.cancel.mock.calls).toEqual([["a"]]);
  });

  it("fetches after the size was shown, and then shows the run", async () => {
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf([job("a", { last: look("done") })])) });
    await press("[data-job-id='a']");
    expect($("[data-job-facts]").textContent).toContain("/scratch/a");
    await press("[data-job-action='fetch']");
    expect($("[data-fetch-offer]").textContent).toContain("2 files, 3.0 GB");
    expect(shell.fetch).not.toHaveBeenCalled();
    expect(($("[data-fetch-limit]") as HTMLInputElement).value).toBe("3.3");
    await press("[data-fetch-start]");
    expect(shell.fetch.mock.calls).toEqual([["a", 3_300_000_000, false, "all"]]);
    await settle();
    expect(document.querySelector("[data-job-facts]")).toBeNull();
    expect($("[data-run-id='a']").getAttribute("aria-pressed")).toBe("true");
  });

  it("says when the size is not known, shows what arrives, and keeps the reason of a stop", async () => {
    let end = (_: unknown): void => {};
    const { shell } = await pageOf({
      jobs: vi.fn(async () => jobsOf([job("a", { last: look("running") })])),
      fetchOffer: vi.fn(async () => ({ size: null, problem: null, free: 1e12, unfinished: null })),
      fetch: vi.fn(() => new Promise<string>((_, reject) => (end = reject))),
      fetching: vi.fn(async () => ({ id: "a", files: 1, bytes: 5e6 })) as unknown as ClusterShell["fetching"],
    });
    await press("[data-job-id='a']");
    await press("[data-job-action='fetch']");
    expect($("[data-fetch-offer]").textContent).toMatch(/not known.*may be incomplete/);
    await press("[data-fetch-start]");
    await vi.advanceTimersByTimeAsync(1100);
    expect($("[data-fetch-progress]").textContent).toBe("Arrived: 1 file, 5.0 MB.");
    await press("[data-fetch-stop]");
    expect(shell.stopFetching).toHaveBeenCalledOnce();
    end("Stopped.");
    await settle();
    await settle();
    expect($("[data-job-reply]").textContent).toBe("Stopped.");
  });

  it("lists a submission that is not settled, and sets it aside only after a question", async () => {
    const open = [{ key: "k", target: "small", name: "beam", clicked_ms: Date.now(), message: "No answer." }];
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf([], { open })) });
    expect($("[data-open-submission]").textContent).toContain("there may be a job or not");
    await press("[data-ask-again]");
    expect(shell.askAgain.mock.calls).toEqual([["k"]]);
    await press("[data-set-aside]");
    expect(shell.setAside).not.toHaveBeenCalled();
    expect($("[data-confirm-dialog]").textContent).toMatch(/may be running on the cluster.*second job/);
    await press("[data-confirm-answer='confirm']");
    expect(shell.setAside.mock.calls).toEqual([["k"]]);
  });

  it("shows a job without a number, and asks again for the submission that it comes from", async () => {
    const at = Date.now();
    const unsure = { is_unsure: true, job_id: "", name: "beam", submitted_at: new Date(at).toISOString() };
    const open = [{ key: "k", target: "small", name: "beam", clicked_ms: at + 400, message: "No answer." }];
    const old = new Date(at - 60_000).toISOString();
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf([job("a", unsure), job("b", { ...unsure, submitted_at: old })], { open })) });
    expect($("[data-job-id='a']").textContent).toContain("Sent, number not known");
    expect(shell.look).not.toHaveBeenCalled();
    await press("[data-job-id='a']");
    expect($("[data-job-action='cancel']").hidden && $("[data-job-action='look']").hidden).toBe(true);
    await press("[data-run-detail] [data-ask-again]");
    expect(shell.askAgain.mock.calls).toEqual([["k"]]);
    // One from an earlier click does not belong to it.
    await press("[data-job-id='b']");
    expect(document.querySelector("[data-run-detail] [data-ask-again]")).toBeNull();
    expect($("[data-run-detail]").textContent).toContain("cannot ask again");
    expect(shell.look).not.toHaveBeenCalled();
  });

  it("says before a fetch which results are not complete", async () => {
    const size = { files: 1, bytes: 5, incomplete: ["report.csv"] };
    await pageOf({ jobs: vi.fn(async () => jobsOf([job("a")])), fetchOffer: vi.fn(async () => ({ size, problem: null, free: 1e10, unfinished: null })) });
    await press("[data-job-id='a']");
    await press("[data-job-action='fetch']");
    expect($("[data-fetch-offer]").textContent).toContain("Not complete on the cluster: report.csv.");
  });

  it("takes what is there of an ended job, and of a running one only after a question", async () => {
    const size = { files: 1, bytes: 1e9, incomplete: ["report.csv"] };
    const fetchOffer = vi.fn(async () => ({ size, problem: null, free: 1e10, unfinished: null }));
    const { shell } = await pageOf({ jobs: vi.fn(async () => jobsOf([job("a", { last: look("failed") }), job("b")])), fetchOffer, fetch: vi.fn(async () => Promise.reject(new Error("No."))) });
    await press("[data-job-id='a']");
    await press("[data-job-action='fetch']");
    await press("[data-fetch-some]");
    expect(shell.fetch.mock.calls).toEqual([["a", 1.1e9, false, "what_is_there"]]);
    await press("[data-job-id='b']");
    await press("[data-job-action='fetch']");
    await press("[data-fetch-some]");
    await press("[data-confirm-answer='cancel']");
    expect(shell.fetch).toHaveBeenCalledOnce();
    await press("[data-fetch-some]");
    await press("[data-confirm-answer='confirm']");
    expect(shell.fetch.mock.calls.at(-1)).toEqual(["b", 1.1e9, false, "while_it_runs"]);
  });

  it("offers no part when nothing is missing", async () => {
    await pageOf({ jobs: vi.fn(async () => jobsOf([job("a", { last: look("done") })])) });
    await press("[data-job-id='a']");
    await press("[data-job-action='fetch']");
    expect(document.querySelector("[data-fetch-some]")).toBeNull();
  });

  it("goes on with other jobs of a cluster when one is not known there, and leaves out one that is not listed", async () => {
    const jobs = [job("gone", { is_missing: true }), job("odd"), job("b")];
    const odd = vi.fn(async (id: string): Promise<Looked> =>
      id === "odd" ? { seen: null, problem: "There is no run", is_silent: false } : { seen: { last: look("running"), before: null, fetched: [] }, problem: null, is_silent: false }
    );
    await pageOf({ jobs: vi.fn(async () => jobsOf(jobs)), look: odd });
    expect(odd.mock.calls).toEqual([["odd"], ["b"]]);
    expect(textOf("b")).toContain("Running");
  });

  it("shows a submission that goes on, and one that made no job until it is dismissed", async () => {
    const sending = { key: "s", target: "small", name: "beam", since_ms: Date.now() };
    const ended = [{ key: "e", target: "large", name: "plate", ended_ms: Date.now(), message: "Nothing was submitted. No room." }];
    const settings = vi.fn(async () => ({ program: null, words: [], folder: null, own_jobs: 0 }));
    const { shell } = await pageOf({ settings: settings as unknown as ClusterShell["settings"], jobs: vi.fn(async () => jobsOf([], { sending, ended })) });
    expect($("[data-cluster-jobs]").hidden).toBe(false);
    expect($("[data-sending]").textContent).toContain("beam to small");
    expect($("[data-ended]").textContent).toMatch(/plate to large, Today 09:05.*No room/);
    await press("[data-dismiss]");
    expect(shell.dismiss.mock.calls).toEqual([["e"]]);
  });

  it("names jobs that only another program knows", async () => {
    const elsewhere = [{ program: "/bin/old", words: ["api"], folder: "/work", jobs: ["beam (small)", "plate (large)"] }];
    await pageOf({ jobs: vi.fn(async () => jobsOf([], { elsewhere })) });
    expect($("[data-jobs-elsewhere]").textContent).toMatch(/2 jobs are not listed.*beam \(small\), plate \(large\).*\/bin\/old api, started in \/work/);
    // That folder is hidden, and nobody has chosen it.
    await pageOf({ jobs: vi.fn(async () => jobsOf([], { elsewhere: [{ ...elsewhere[0]!, folder: null }] })) });
    expect([...document.querySelectorAll("[data-jobs-elsewhere]")].at(-1)!.textContent).toContain("started in a folder of Studio");
  });

  it("says before a fetch that nothing was started", async () => {
    const failed = job("a", { last: look("failed", { exit_code: 78 }), about_exit: "NumerixWeave started nothing, so there may be no results." });
    await pageOf({ jobs: vi.fn(async () => jobsOf([failed])) });
    await press("[data-job-id='a']");
    await press("[data-job-action='fetch']");
    expect($("[data-fetch-offer]").textContent).toContain("there may be no results");
  });

  it("explains the exit code of a case that was not started", async () => {
    const failed = job("a", { last: look("failed", { exit_code: 78 }), about_exit: "NumerixWeave started nothing." });
    await pageOf({ jobs: vi.fn(async () => jobsOf([failed])) });
    await press("[data-job-id='a']");
    expect($("[data-run-detail]").textContent).toContain("NumerixWeave started nothing.");
  });

  it("stays away without a cluster program", async () => {
    const settings = vi.fn(async () => ({ program: null, words: [], folder: null, own_jobs: 0 }));
    const { shell } = await pageOf({ settings });
    expect($("[data-cluster-jobs]").hidden).toBe(true);
    expect(shell.look).not.toHaveBeenCalled();
  });
});
