/**
 * Bridge between the front-end and the Tauri shell / sidecar. The only module
 * that knows the backend URL and auth token: all sidecar HTTP goes through `api<T>()`.
 */

import type { AgentInfo, AgentNews, AgentShell, HistoryLine } from "./platform/agent_client.ts";
import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import {
  nativeDialogFiltersFromUnknown,
  type FileFilterDescriptor,
} from "./platform/file_filters.ts";
import type { ResultsOffer, RunDetails, RunList, RunHistoryShell } from "./platform/run_history.ts";
import type { AnalysisShell, BothAt, CompareFacts, CompareFound, CracksFound, CurveProgress, Facts, Followed, MeshErrorFound, RunKey, Series } from "./platform/run_analysis.ts";
import type { Eroded, Overview, Probe, Recovered, ResultShell } from "./platform/run_results.ts";
import type { BlenderSetup, BlenderShell, Drawn, Progress } from "./workflows/result_blender.ts";
import type { ChosenPlace, PictureShell } from "./workflows/result_saving.ts";
import type { ReadableFolders, ReadableFoldersShell } from "./platform/readable_folders.ts";
import type { AssistantInfo, AssistantShell } from "./workflows/assistant_section.ts";
import type { LocalServer, LocalServerShell } from "./workflows/local_models_section.ts";
import type { ClusterSettings, ClusterShell, Fetching, FetchOffer, Jobs, Looked, Outcome, ShownPlan, Target } from "./platform/cluster_client.ts";
import type { FolderUsage, ResultsInfo, ResultsShell } from "./platform/results_folder.ts";

export interface BackendInfo {
  port: number;
  token: string;
  providers: string[];
}

export interface ApiError {
  status: number;
  body: unknown;
  message: string;
}

export class ApiRequestError extends Error {
  readonly status: number;
  readonly body: unknown;

  constructor(err: ApiError) {
    super(err.message);
    this.name = "ApiRequestError";
    this.status = err.status;
    this.body = err.body;
  }
}

let _backendCache: BackendInfo | null = null;
/** Counts the restarts: an answer from before the last one names a service that has ended. */
let _restarts = 0;

/** Call `get_backend` once (cached); throws `"sidecar not ready"` while the sidecar starts. */
export async function getBackend(): Promise<BackendInfo> {
  if (_backendCache !== null) return _backendCache;
  const asked = _restarts;
  const result = await invoke<BackendInfo>("get_backend");
  if (asked === _restarts) _backendCache = result;
  return result;
}

/** Clear the backend cache and invoke `restart_backend`. */
export async function restartBackend(): Promise<void> {
  _restarts += 1;
  _backendCache = null;
  await invoke("restart_backend");
  _restarts += 1;
  _backendCache = null;
}

/** The last start gave no service. */
export class LaunchFailedError extends Error {
  /** Name of the event that the shell sent. */
  readonly event: string;

  constructor(event: string, message: string) {
    super(message);
    this.name = "LaunchFailedError";
    this.event = event;
  }
}

async function launchFailure(): Promise<LaunchFailedError | null> {
  const failure = await invoke<{ event: string; message: string } | null>("launch_failure").catch(() => null);
  return typeof failure?.event === "string" ? new LaunchFailedError(failure.event, failure.message) : null;
}

/** The error string the Rust shell emits while the sidecar is still starting. */
const SIDECAR_NOT_READY_MSG = "sidecar not ready";

function isSidecarNotReady(err: unknown): boolean {
  if (err instanceof Error) {
    return err.message.toLowerCase().includes(SIDECAR_NOT_READY_MSG);
  }
  if (typeof err === "string") {
    return err.toLowerCase().includes(SIDECAR_NOT_READY_MSG);
  }
  return false;
}

/**
 * Poll `get_backend` until the sidecar is up (the shell emits no ready event); throws
 * `LaunchFailedError` when its start has failed.
 * Only the "sidecar not ready" rejection keeps polling; other errors are re-thrown.
 */
export async function getBackendReady(
  opts: { intervalMs?: number; maxAttempts?: number } = {}
): Promise<BackendInfo> {
  if (_backendCache !== null) return _backendCache;

  const intervalMs = opts.intervalMs ?? 1000;
  const maxAttempts = opts.maxAttempts ?? 0; // 0 = unlimited

  const LOG_EVERY = 10; // log on attempt 1, then every Nth attempt

  let attempt = 0;
  while (true) {
    attempt++;
    try {
      return await getBackend();
    } catch (err) {
      if (!isSidecarNotReady(err)) {
        console.error("[tauri] getBackendReady: unexpected error on attempt", attempt, err);
        throw err;
      }

      // Nothing starts it again by itself, so waiting would not end.
      const failure = await launchFailure();
      if (failure) throw failure;

      if (attempt === 1 || attempt % LOG_EVERY === 0) {
        console.log(
          `[tauri] getBackendReady: sidecar not ready yet (attempt ${attempt}${maxAttempts > 0 ? `/${maxAttempts}` : ""})…`
        );
      }

      if (maxAttempts > 0 && attempt >= maxAttempts) {
        throw new Error(
          `Backend not ready after ${attempt} attempt(s). Is the sidecar running?`
        );
      }
      await new Promise<void>((resolve) => setTimeout(resolve, intervalMs));
    }
  }
}

/** Fetch a sidecar `path` (e.g. `/api/apps`) with the auth header; throws `ApiRequestError` on non-2xx. */
export async function api<T>(
  path: string,
  body?: unknown,
  init?: RequestInit
): Promise<T> {
  const { port, token } = await getBackend();
  const url = `http://127.0.0.1:${port}${path}`;

  // Caller headers go first so they cannot override X-Auth-Token or Content-Type.
  const headers: Record<string, string> = {
    ...((init?.headers as Record<string, string>) ?? {}),
    "X-Auth-Token": token,
  };
  if (body !== undefined && !headers["Content-Type"]) {
    headers["Content-Type"] = "application/json";
  }

  const response = await fetch(url, {
    ...init,
    headers,
    body: body !== undefined ? JSON.stringify(body) : init?.body,
    method: init?.method ?? (body !== undefined ? "POST" : "GET"),
  });

  if (!response.ok) {
    let parsed: unknown = null;
    const ct = response.headers.get("content-type") ?? "";
    if (ct.includes("application/json")) {
      try {
        parsed = await response.json();
      } catch {
        parsed = null;
      }
    } else {
      parsed = await response.text().catch(() => null);
    }
    throw new ApiRequestError({
      status: response.status,
      body: parsed,
      message: `API ${response.status} at ${path}`,
    });
  }

  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    return response.json() as Promise<T>;
  }
  return response.text() as unknown as Promise<T>;
}

/** Authenticated streaming fetch that preserves the response body (protocol SSE). */
export async function apiStreamRequest(
  path: string,
  init: RequestInit = {}
): Promise<Response> {
  const { port, token } = await getBackend();
  const url = `http://127.0.0.1:${port}${path}`;
  const headers: Record<string, string> = {
    ...((init.headers as Record<string, string>) ?? {}),
    "X-Auth-Token": token,
  };
  const response = await fetch(url, {
    method: "GET",
    ...init,
    headers,
  });
  if (!response.ok) {
    const parsed = await response.text().catch(() => null);
    throw new ApiRequestError({
      status: response.status,
      body: parsed,
      message: `API ${response.status} at ${path}`,
    });
  }
  return response;
}

/** Canonicalize `path` and reject anything outside `allowedRoots`. */
export async function resolveContainedPath(
  path: string,
  allowedRoots: readonly string[]
): Promise<string> {
  return invoke<string>("resolve_contained_path", {
    path,
    allowedRoots: [...allowedRoots],
  });
}

/** Results folder and size limit, kept by the desktop shell. */
export const resultsShell: ResultsShell = {
  info: () => invoke<ResultsInfo>("results_info"),
  usage: () => invoke<FolderUsage>("results_usage"),
  save: (folder, warnAboveGb) => invoke<void>("save_results_settings", { folder, warnAboveGb }),
};

export const readableFoldersShell: ReadableFoldersShell = {
  list: () => invoke<ReadableFolders>("readable_folders"),
  add: (folder) => invoke<void>("add_readable_folder", { folder }),
  remove: (folder) => invoke<void>("remove_readable_folder", { folder }),
};

export const assistantShell: AssistantShell = {
  info: () => invoke<AssistantInfo>("assistant_info"),
  folderList: () => invoke<string>("assistant_folder_list"),
};

export const localServerShell: LocalServerShell = {
  info: () => invoke<LocalServer>("local_server"),
  save: (address) => invoke<LocalServer>("save_local_server", { address }),
};

/** Jobs on clusters. Each call is the answer to a click or, for the state of jobs, to the open page "Runs". */
export const clusterShell: ClusterShell = {
  settings: () => invoke<ClusterSettings>("cluster_settings"),
  chooseProgram: () => invoke<void>("pick_cluster_program"),
  chooseStart: () => invoke<void>("pick_cluster_folder"),
  clearStart: () => invoke<void>("clear_cluster_folder"),
  saveWords: (words) => invoke<void>("save_cluster_words", { words }),
  removeProgram: () => invoke<void>("remove_cluster_program"),
  targets: () => invoke<Target[]>("cluster_targets"),
  check: (target) => invoke<{ answers: boolean; message: string | null }>("cluster_check", { target }),
  caseProblem: () => invoke<string | null>("cluster_case_problem"),
  chooseFolder: () => invoke<string | null>("pick_folder_to_send"),
  plan: (wanted) => invoke<ShownPlan>("cluster_plan", { wanted }),
  submit: (digest) => invoke<Outcome>("cluster_submit", { digest }),
  askAgain: (key) => invoke<Outcome>("cluster_ask_again", { key }),
  setAside: (key) => invoke<void>("cluster_set_aside", { key }),
  dismiss: (key) => invoke<void>("cluster_dismiss", { key }),
  stopSending: () => invoke<void>("cluster_stop_sending"),
  jobs: () => invoke<Jobs>("cluster_jobs"),
  look: (id) => invoke<Looked>("cluster_look", { id }),
  log: (id, errors) => invoke<string | null>("cluster_log", { id, errors }),
  cancel: (id) => invoke<void>("cluster_cancel", { id }),
  fetchOffer: (id) => invoke<FetchOffer>("cluster_fetch_offer", { id }),
  fetch: (id, mostBytes, anew, take) => invoke<string>("cluster_fetch", { id, mostBytes, anew, take }),
  fetching: () => invoke<Fetching | null>("cluster_fetching"),
  stopFetching: () => invoke<void>("cluster_stop_fetching"),
};

export const agentShell: AgentShell = {
  list: () => invoke<{ agents: AgentInfo[]; hint: string }>("agent_list"),
  start: (casePath, agent, from) => invoke<{ id: string; notice: string }>("agent_start", { case: casePath, agent, from: from ?? null }),
  send: (text, shown) => invoke<void>("agent_send", { text, shown }),
  answer: (card, yes) => invoke<boolean>("agent_answer", { card, yes }),
  stop: () => invoke<void>("agent_stop"),
  close: () => invoke<void>("agent_close"),
  admit: (id: number, admission: string, shown: string | null = null) => invoke<boolean>("agent_admit", { id, admission, shown }),
  takeOver: () => invoke<void>("agent_take_over"),
  letGoOn: () => invoke<void>("agent_let_go_on"),
  textBefore: () => invoke<string>("agent_text_before"),
  history: () => invoke<Awaited<ReturnType<AgentShell["history"]>>>("agent_history"),
  read: (id) => invoke<HistoryLine[]>("agent_history_read", { id }),
  until: (from) => invoke<{ lines: HistoryLine[]; is_whole: boolean }>("agent_history_until", { from }),
  delete: (id) => invoke<void>("agent_history_delete", { id }),
  keep: (keep) => invoke<void>("agent_history_keep", { keep }),
  listen: async (hear) => {
    const { listen } = await import("@tauri-apps/api/event");
    return listen<{ conversation: string } & AgentNews>("agent://event", (event) => hear(event.payload.conversation, event.payload));
  },
};

export const runHistoryShell: RunHistoryShell = {
  list: (casePath) => invoke<RunList>("list_runs", { casePath }),
  details: (runId) => invoke<RunDetails>("run_details", { runId }),
  log: (runId) => invoke<string>("run_log", { runId }),
  setup: (runId) => invoke<unknown>("run_setup", { runId }),
  record: (runId, record, files) => invoke<void>("record_run", { runId, record, ...files }),
  openInParaview: (runId) => invoke<void>("open_run_in_paraview", { runId }),
  offer: (runId) => invoke<ResultsOffer>("results_offer", { runId }),
  makeReadable: (runId) => invoke<void>("index_results", { runId }),
  chooseMesh: (runId) => invoke<ResultsOffer | null>("choose_mesh_file", { runId }),
  addFolder: () => invoke<string | null>("add_runs_folder"),
  removeFolder: (folder) => invoke<void>("remove_runs_folder", { folder }),
};

export const resultShell: ResultShell = {
  open: (runId) => invoke<Overview>("view_open", { runId }),
  surface: (runId, version, cut, erodedIn) => invoke<ArrayBuffer>("view_surface", { runId, version, cut, erodedIn }),
  eroded: (runId, version, step) => invoke<Eroded>("view_eroded", { runId, version, step }),
  shift: (runId, version, step, field, of) => invoke<ArrayBuffer>("view_shift", { runId, version, step, field, of }),
  outline: (runId, version, cut, erodedIn) => invoke<ArrayBuffer>("view_outline", { runId, version, cut, erodedIn }),
  numbers: (runId, version, wanted) => invoke<ArrayBuffer>("view_values", { runId, version, wanted }),
  probe: (runId, version, wanted, place) => invoke<Probe>("view_probe", { runId, version, wanted, place }),
  probeRecovered: (runId, version, wanted, node) => invoke<Recovered[]>("view_probe_recovered", { runId, version, wanted, node }),
  close: () => invoke<void>("view_close"),
};

/** Pictures of results. The desktop shell keeps the place that the user has chosen, and names the files. */
export const pictureShell: PictureShell = {
  file: (name) => invoke<ChosenPlace | null>("pick_picture_file", { name }),
  folder: (name) => invoke<ChosenPlace | null>("pick_picture_folder", { name }),
  // The bytes are the whole message, which is much faster than a list of numbers in JSON.
  write: (place, number, png) =>
    invoke<string>("save_picture", png, { headers: { "picture-place": String(place), "picture-number": String(number) } }),
};

function bothOf(run: RunKey, other: RunKey) {
  return { runId: run.id, version: run.version, otherId: other.id, otherVersion: other.version };
}

/** One analysis at a time goes through the steps of a run in the background. */
export const analysisShell: AnalysisShell = {
  select: (runId, version, selection, seen) => invoke<ArrayBuffer>("analysis_select", { runId, version, selection, seen }),
  size: (runId, version, asked) => invoke<number>("analysis_size", { runId, version, asked }),
  curve: (runId, version, asked, hear) => invoke<Series>("analysis_curve", { runId, version, asked, progress: new Channel<CurveProgress>(hear) }),
  cracks: (runId, version, asked, step) => invoke<CracksFound>("analysis_cracks", { runId, version, asked, step }),
  crackFaces: (runId, version, asked, step) => invoke<ArrayBuffer>("analysis_crack_faces", { runId, version, asked, step }),
  followCracks: (runId, version, asked, hear) => invoke<Followed>("analysis_follow_cracks", { runId, version, asked, progress: new Channel<CurveProgress>(hear) }),
  stopCracks: () => invoke<void>("analysis_stop_cracks"),
  facts: (runId, version, question) => invoke<Facts>("analysis_facts", { runId, version, question }),
  questionSize: (runId, version, question) => invoke<number>("analysis_question_size", { runId, version, question }),
  question: (runId, version, question, hear) => invoke<Series>("analysis_question", { runId, version, question, progress: new Channel<CurveProgress>(hear) }),
  compareFacts: (run, other, asked) => invoke<CompareFacts>("compare_facts", { ...bothOf(run, other), asked }),
  compareStep: (run, other, asked, step) => invoke<CompareFound>("compare_step", { ...bothOf(run, other), asked, step }),
  compareNumbers: (run, other, asked, wanted) => invoke<ArrayBuffer>("compare_numbers", { ...bothOf(run, other), asked, wanted }),
  compareAt: (run, other, asked, step, place) => invoke<BothAt[]>("compare_at", { ...bothOf(run, other), asked, step, place }),
  compareSize: (run, other, asked) => invoke<number>("compare_size", { ...bothOf(run, other), asked }),
  compareSeries: (run, other, asked, of, hear) => invoke<Series>("compare_series", { ...bothOf(run, other), asked, of, progress: new Channel<CurveProgress>(hear) }),
  meshErrorStep: (runId, version, asked, step) => invoke<MeshErrorFound>("mesh_error_step", { runId, version, asked, step }),
  meshErrorNumbers: (runId, version, asked, shown, wanted) => invoke<ArrayBuffer>("mesh_error_numbers", { runId, version, asked, shown, wanted }),
  meshErrorAt: (runId, version, asked, step, element) => invoke<[number | null, number | null]>("mesh_error_at", { runId, version, asked, step, element }),
  stop: () => invoke<void>("analysis_stop"),
  against: (y, yColumn, x, xColumn) => invoke<Series>("analysis_against", { y, yColumn, x, xColumn }),
  toughness: (question) => invoke<Series[]>("analysis_toughness", { question }),
  tableFile: (name) => invoke<ChosenPlace | null>("pick_table_file", { name }),
  save: (place, series) => invoke<string>("save_table", { place, series }),
  load: () => invoke<Series | null>("open_table"),
};

export const blenderShell: BlenderShell = {
  setup: () => invoke<BlenderSetup>("blender_setup"),
  chooseBlender: () => invoke<BlenderSetup>("pick_blender"),
  chooseNwBlender: () => invoke<BlenderSetup>("pick_nw_blender"),
  filmFile: (name) => invoke<ChosenPlace | null>("pick_film_file", { name }),
  draw: (runId, version, asked, hear) => invoke<Drawn>("blender_draw", { runId, version, asked, progress: new Channel<Progress>(hear) }),
  stop: () => invoke<void>("blender_stop"),
  openPage: async (url) => {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  },
};

/** Show a path already accepted by containment checks in the file manager; opening it needs a wider permission. */
export async function revealContainedPath(path: string): Promise<void> {
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  await revealItemInDir(path);
}

const MESH_FILTERS: FileFilterDescriptor[] = [
  { label: "Mesh", extensions: ["inp", "msh", "vtu"], mediaTypes: [] },
];

export interface NativeOpenDialogOptions {
  filters: unknown;
  multiple?: boolean;
  title?: string;
}

/** Native open dialog with validated filters; empty or invalid filters are refused so the OS never shows `*.*`. */
export async function openNativeFileDialog(
  options: NativeOpenDialogOptions
): Promise<string | null> {
  const filters = nativeDialogFiltersFromUnknown(options.filters);
  const result = await open({
    multiple: options.multiple ?? false,
    title: options.title,
    filters,
  });
  if (result === null || result === undefined) return null;
  if (Array.isArray(result)) return result[0] ?? null;
  return result;
}

/** Mesh file picker (.inp, .msh, .vtu); `null` if cancelled. */
export async function openMeshDialog(): Promise<string | null> {
  return openNativeFileDialog({ filters: MESH_FILTERS });
}

/** Let the user choose a configuration to open; `null` if cancelled. Studio can save to it afterwards. */
export async function pickDocument(): Promise<string | null> {
  return invoke<string | null>("pick_document");
}

/** Let the user choose where to save; `null` if cancelled. */
export async function pickSavePath(name = "config.yaml"): Promise<string | null> {
  return invoke<string | null>("pick_save_path", { name });
}

export async function readTextFile(path: string): Promise<string> {
  return invoke<string>("read_text_file", { path });
}

/** The text of the open file, null when it is gone. Bytes that are no text are replaced. */
export async function readOpenFile(path: string): Promise<string | null> {
  return invoke<string | null>("read_open_file", { path });
}

/** What the desktop shell answers when a file no longer has the expected text. */
export const FILE_CHANGED = "The file was changed outside Studio.";

/**
 * Write a file that the user has chosen in a dialog. With `expected`, it is only written while it still has that text; otherwise the
 * call fails with `FILE_CHANGED`.
 */
export async function writeTextFile(path: string, contents: string, expected?: string): Promise<void> {
  await invoke("write_text_file", expected === undefined ? { path, contents } : { path, contents, expected });
}

export type WorkspaceStatus =
  | "ready"
  | "missing_python"
  | "needs_picker";

export async function ensureWorkspaceReady(): Promise<WorkspaceStatus> {
  return invoke<WorkspaceStatus>("ensure_workspace_ready");
}

/** Set the NumerixWeave workspace root; returns the resolved path. */
export async function selectWorkspace(folder: string): Promise<string> {
  return invoke<string>("select_workspace", { folder });
}

/** Set the folder containing `.venv/`; returns the resolved Python binary path. */
export async function selectPython(folder: string): Promise<string> {
  return invoke<string>("select_python", { folder });
}

/** @internal Reset the backend cache. */
export function _resetBackendCache(): void {
  _backendCache = null;
}
