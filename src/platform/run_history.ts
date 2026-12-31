/** Earlier runs in the results folder, and the note Studio leaves with each run it starts. */

import { isActiveSnapshot, viewStateOf, type RunSnapshot, type RunStore } from "./run_store.ts";

export interface RunRecord {
  app_id?: string | null;
  name?: string | null;
  state?: string | null;
  exit_code?: number | null;
  options?: Record<string, unknown> | null;
  /** What the check said about the case that was started all the same. */
  notes?: string[] | null;
}

export interface RunEntry {
  run_id: string;
  name: string;
  started_ms: number | null;
  record: RunRecord | null;
  /** Started in a terminal from a frozen case; it lies beside that case. */
  frozen?: boolean;
  /** The folder that the user has added, for a run that is not in the results folder. */
  added?: string | null;
}

export interface RunList {
  runs: RunEntry[];
  /** Why the runs in the results folder are not among them. */
  problem: string | null;
  /** Those that the user has added, also when there is no run in them now. */
  folders?: AddedFolder[];
}

export interface AddedFolder {
  folder: string;
  /** Runs in it that are in the list. */
  runs: number;
  /** Why they are not, or not all. */
  problem: string | null;
}

export interface RunDetails {
  folder: string;
  /** Path to show in the file manager. */
  shown: string;
  /** Configuration as the application got it; null when it keeps none under the usual name. */
  config: string | null;
  /** Studio kept the setup as the user wrote it. */
  has_setup: boolean;
  /** File for a 3D viewer, relative to the folder of the run. */
  viewable: string | null;
  /** Studio can show the results itself. */
  has_results: boolean;
  /** It cannot yet, but knows the files of the run. */
  can_index?: boolean;
  /** Its index is one of Studio, which can be made again when the files say more. */
  can_renew?: boolean;
  has_log: boolean;
}

/** What Studio could show of a run after `makeReadable`. */
export interface ResultsOffer {
  shown: string[];
  /** Left out or not known. */
  missing: string[];
  /** The index goes beside the results, else to a folder of Studio. */
  is_beside: boolean;
  /** The steps in the index that is there, when a new one would take its place. */
  before?: string | null;
  /** The new index would differ from the one that is there. */
  is_news?: boolean;
  /** Why there are no regions and node sets, where a mesh file from outside the run could give them. */
  choose_mesh?: string | null;
}

/** Kept beside the results: the setup at the start, the output at the end. */
export interface RunFiles {
  setup?: unknown;
  log?: string;
}

/** Commands of the desktop shell. */
export interface RunHistoryShell {
  /** Runs in the results folder and in added folders, and those of frozen versions of the given case. */
  list(casePath: string | null): Promise<RunList>;
  details(runId: string): Promise<RunDetails>;
  log(runId: string): Promise<string>;
  setup(runId: string): Promise<unknown>;
  record(runId: string, record: RunRecord, extra: RunFiles): Promise<void>;
  openInParaview(runId: string): Promise<void>;
  /** Writes nothing. An error says why the results cannot be shown. */
  offer(runId: string): Promise<ResultsOffer>;
  /** Also puts a new index in the place of one that Studio made. */
  makeReadable(runId: string): Promise<void>;
  /** Ask for the mesh file of a run. The offer with its regions and node sets, or null when the user gives up. */
  chooseMesh(runId: string): Promise<ResultsOffer | null>;
  /** Ask for a folder with runs, and list them where they are. The first of them, or null when the user gives up. */
  addFolder(): Promise<string | null>;
  /** Take such a folder off the list. Its files stay. */
  removeFolder(folder: string): Promise<void>;
}

/** What the document says about the run that is about to start. */
export type RunOrigin = Pick<RunRecord, "app_id" | "name" | "options" | "notes">;

export interface RunRecorder {
  /** Call before the start; the run gets its id later. */
  expect(origin: RunOrigin, setup?: unknown): void;
  stop(): void;
}

/** Note the start and the end of each run, also of one that is followed again after a window reload. */
export function createRunRecorder(
  store: RunStore,
  shell: Pick<RunHistoryShell, "record">,
  onRecorded: () => void = () => {}
): RunRecorder {
  let origin: RunOrigin | null = null;
  let setup: unknown;
  let noted = "";
  let queue: Promise<void> = Promise.resolve();

  function note(snapshot: RunSnapshot): void {
    const { runId } = snapshot;
    if (runId === null) return;
    const state = isActiveSnapshot(snapshot) ? "running" : viewStateOf(snapshot.phase);
    if (state === "idle" || noted === `${runId} ${state}`) return;
    noted = `${runId} ${state}`;
    const record: RunRecord = { ...origin, state, exit_code: snapshot.exitCode };
    const files: RunFiles = {};
    if (setup !== undefined) files.setup = setup;
    if (state !== "running") {
      origin = null;
      const text = outputOf(snapshot);
      if (text !== "") files.log = text;
    }
    setup = undefined;
    // One after the other, so that the end is not overwritten by the start.
    queue = queue
      .then(() => shell.record(runId, record, files))
      .then(onRecorded, (error: unknown) => console.warn("[run_history] the run was not noted:", error));
  }

  const stop = store.subscribe(() => note(store.getState()));
  return {
    expect(next, nextSetup) {
      origin = next;
      setup = nextSetup;
    },
    stop,
  };
}

const LOG_CHARACTERS = 200_000;

/** The end of the output and the errors of the run, as one text. */
function outputOf(snapshot: RunSnapshot): string {
  const lines = snapshot.logs.map((entry) => entry.text.replace(/\n$/, ""));
  const errors = snapshot.diagnostics.map((item) => `${item.severity}: ${item.message}`);
  const text = [...lines, ...errors].join("\n");
  return text.length > LOG_CHARACTERS ? `…${text.slice(-LOG_CHARACTERS)}` : text;
}

/** What Studio sees of a run now is newer than the note about it. */
export function withLiveState(entry: RunEntry, snapshot: RunSnapshot): RunEntry {
  if (snapshot.runId !== entry.run_id || isActiveSnapshot(snapshot)) return entry;
  const state = viewStateOf(snapshot.phase);
  if (state === "idle" || state === "running") return entry;
  return { ...entry, record: { ...entry.record, state, exit_code: snapshot.exitCode } };
}

export interface RunState {
  text: string;
  tone: "ok" | "problem" | "active" | "plain";
}

export function stateOf(entry: RunEntry, activeRunId: string | null): RunState {
  if (entry.run_id === activeRunId) return { text: "Running", tone: "active" };
  const exit = entry.record?.exit_code;
  switch (entry.record?.state) {
    case "done":
      return { text: "Finished", tone: "ok" };
    case "failed":
      return { text: exit ? `Failed (exit code ${exit})` : "Failed", tone: "problem" };
    case "cancelled":
      return { text: "Stopped by you", tone: "plain" };
    case "running":
      return { text: "Ended with Studio", tone: "problem" };
    default:
      return { text: "End not known", tone: "plain" };
  }
}

export function optionsText(options: Record<string, unknown> | null | undefined): string {
  const parts = Object.entries(options ?? {})
    .filter(([, value]) => value !== null && value !== undefined && value !== "")
    .map(([name, value]) => `${name.replace(/_/g, " ")} ${Array.isArray(value) ? value.join(", ") : String(value)}`);
  return parts.join(" · ") || "Default settings";
}

export function startedText(ms: number | null, now: Date = new Date()): string {
  if (ms === null) return "Start not known";
  const date = new Date(ms);
  const time = date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  if (date.toDateString() === now.toDateString()) return `Today ${time}`;
  return `${date.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" })}, ${time}`;
}
