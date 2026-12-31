/** Jobs on clusters: what the desktop shell knows of them, and the words for it. */

import { formatBytes } from "./results_folder.ts";
import { startedText, type RunState } from "./run_history.ts";

export interface ClusterSettings {
  /** The cluster program; null when there are no clusters. */
  program: string | null;
  /** Words between the program and its commands. */
  words: string[];
  /** Where it starts. */
  folder: string | null;
  /** Jobs of this Studio that are no longer listed after a change of the program. */
  own_jobs: number;
}

/** null is "not set". */
export type Resources = Record<string, number | string | null>;

export interface Target {
  name: string;
  kind: string;
  is_default: boolean;
  /** Proposals; others may exist. */
  partitions: string[];
  /** What can be set, with the defaults. */
  resources: Resources;
  /** What a field takes, when the program tells. */
  kinds: Record<string, "number" | "text">;
  /** NumerixWeave there, as it was named for the last case. */
  nw_program: string | null;
}

/** What the approval of a case names. */
export interface RunWith {
  backend: string;
  processes: number | null;
}

export type JobSource =
  | { kind: "folder"; command: string[]; fetch: string[] }
  /** `program` is NumerixWeave on the cluster. */
  | { kind: "case"; path: string; program: string; options: RunWith };

export interface Wanted {
  target: string;
  name: string;
  source: JobSource;
  /** Only what differs from the defaults of the cluster. */
  resources: Resources;
}

/** Files in a folder. */
export interface Held {
  files: number;
  bytes: number;
  links: number;
  largest: { path: string; bytes: number }[];
}

export interface ShownPlan {
  plan: {
    target: string;
    name: string;
    run_folder: string;
    script: string;
    /** What the job file asks for; null when the program does not tell. */
    resources: Resources | null;
    files: number;
    bytes: number;
    exclude: string[];
    /** null when the program does not tell. A folder as a whole is one entry, with a slash at the end. */
    left_out: { files: number; entries: number; names: string[] } | null;
    fetch: string[];
    digest: string;
  };
  command: string[];
  folder: string;
  resources: Resources;
  /** The whole folder, before the program leaves anything out. */
  held: Held;
  /** For a case: what NumerixWeave has packed. */
  packed: PackedCase | null;
}

export interface PackedCase {
  digest: string;
  title: string;
  application: string;
  version: string;
  /** The lock file of the frozen case. */
  lock: string;
  warnings: string[];
  differences: string[];
  options: { backend: string; processes?: number };
}

export type Outcome =
  | { end: "submitted"; job: Pick<Job, "id" | "job_id" | "target" | "name">; repeated: boolean }
  /** Surely no job. */
  | { end: "refused"; message: string }
  /** There may be a job. */
  | { end: "open"; message: string };

export type JobState = "queued" | "running" | "done" | "failed" | "cancelled" | "unknown";

export interface Look {
  state: JobState;
  /** The word of the scheduler. */
  word: string | null;
  exit_code: number | null;
  started_at: string | null;
  ended_at: string | null;
  looked_ms: number;
}

export interface Seen {
  /** The last answer of the cluster; null before the first. */
  last: Look | null;
  /** The last one with a state, when the scheduler has forgotten the job since. */
  before: Look | null;
  /** Runs in the results folder. */
  fetched: string[];
}

export interface Job extends Seen {
  id: string;
  /** Empty when it is not known. */
  job_id: string;
  /** The scheduler was asked, and nobody knows whether it took the job. */
  is_unsure: boolean;
  target: string;
  name: string;
  submitted_at: string;
  run_folder: string;
  can_fetch: boolean;
  /** Submitted from this Studio. */
  is_own: boolean;
  /** The cluster program no longer lists it. */
  is_missing: boolean;
  /** What the exit code of a case means, when it says more than "failed". */
  about_exit: string | null;
  /** A fetch of its results did not end. */
  unfinished: boolean;
}

export interface OpenSubmission {
  key: string;
  target: string;
  name: string;
  clicked_ms: number;
  message: string;
}

export interface Fetching {
  id: string;
  files: number;
  bytes: number;
}

/** A submission that is going on now. */
export interface Sending {
  key: string;
  target: string;
  name: string;
  since_ms: number;
}

/** A click that made no job. */
export interface Ended {
  key: string;
  target: string;
  name: string;
  ended_ms: number;
  message: string;
}

/** Jobs that only another program, other words or another start folder know. */
export interface Elsewhere {
  program: string;
  words: string[];
  /** null for a folder of Studio. */
  folder: string | null;
  jobs: string[];
}

export interface Looked {
  /** null when there was no news. */
  seen: Seen | null;
  problem: string | null;
  /** The cluster did not answer at all. */
  is_silent: boolean;
}

export interface Jobs {
  jobs: Job[];
  open: OpenSubmission[];
  left_out: number;
  problem: string | null;
  sending: Sending | null;
  fetching: Fetching | null;
  /** Kept until the user dismisses them. */
  ended: Ended[];
  elsewhere: Elsewhere[];
}

/**
 * What may become a run: `all` that was named, or `what_is_there` of a job that has ended, or the same
 * `while_it_runs`, after the user has agreed.
 */
export type Take = "all" | "what_is_there" | "while_it_runs";

export interface FetchOffer {
  /** null when the program cannot say. */
  size: { files: number; bytes: number; incomplete: string[] } | null;
  problem: string | null;
  free: number | null;
  unfinished: Held | null;
}

/** Commands of the desktop shell. */
export interface ClusterShell {
  settings(): Promise<ClusterSettings>;
  /** The desktop shell asks for the file and the folders, so the window cannot name one. */
  chooseProgram(): Promise<void>;
  chooseStart(): Promise<void>;
  /** Start in a folder of Studio again. */
  clearStart(): Promise<void>;
  saveWords(words: string[]): Promise<void>;
  removeProgram(): Promise<void>;
  targets(): Promise<Target[]>;
  check(target: string): Promise<{ answers: boolean; message: string | null }>;
  /** Why the open case cannot be sent; null when it can. NumerixWeave is asked, which takes a moment. */
  caseProblem(): Promise<string | null>;
  chooseFolder(): Promise<string | null>;
  plan(wanted: Wanted): Promise<ShownPlan>;
  submit(digest: string): Promise<Outcome>;
  askAgain(key: string): Promise<Outcome>;
  setAside(key: string): Promise<void>;
  dismiss(key: string): Promise<void>;
  stopSending(): Promise<void>;
  /** Contacts no cluster. */
  jobs(): Promise<Jobs>;
  look(id: string): Promise<Looked>;
  /** null while there is no log. */
  log(id: string, errors: boolean): Promise<string | null>;
  cancel(id: string): Promise<void>;
  fetchOffer(id: string): Promise<FetchOffer>;
  /** Gives back the id of the new run. */
  fetch(id: string, mostBytes: number, anew: boolean, take: Take): Promise<string>;
  fetching(): Promise<Fetching | null>;
  stopFetching(): Promise<void>;
}

export interface Clusters {
  shell: ClusterShell;
  /** The open case; its path is null until it is saved. */
  currentCase: () => { name: string; path: string | null };
}

let installed: Clusters | null = null;
const listeners = new Set<() => void>();

export function installClusters(clusters: Clusters | null): void {
  installed = clusters;
}

/** The clusters of the desktop app; null without it. */
export function getClusters(): Clusters | null {
  return installed;
}

/** Hear when the user has chosen another cluster program. Gives back what ends it. */
export function onClusterSettings(listener: () => void): () => void {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export function tellClusterSettings(): void {
  for (const listener of [...listeners]) listener();
}

/** What is known about a job. `problem` is why the last try to look gave nothing. */
export function jobState(job: Seen & { is_unsure?: boolean }, problem?: string): RunState {
  const { last } = job;
  if (job.is_unsure) return { text: "Sent, number not known", tone: "problem" };
  if (last && isOver(last.state)) {
    if (last.state === "done") return { text: "Ended", tone: "ok" };
    if (last.state === "cancelled") return { text: "Cancelled", tone: "plain" };
    const why = last.exit_code !== null ? ` (exit code ${last.exit_code})` : last.word ? ` (${last.word})` : "";
    return { text: `Failed${why}`, tone: "problem" };
  }
  if (problem) return { text: "Not known: no answer", tone: "problem" };
  if (!last) return { text: "Not looked at yet", tone: "plain" };
  if (last.state === "queued") return { text: "Waiting", tone: "active" };
  if (last.state === "running") return { text: "Running", tone: "active" };
  return { text: "Not known: the cluster does not list it", tone: "problem" };
}

const PLAIN: Record<JobState, string> = {
  queued: "waiting",
  running: "running",
  done: "ended",
  failed: "failed",
  cancelled: "cancelled",
  unknown: "not known",
};

/** When the cluster answered last, and what it said then if that is not what is shown. */
export function lookText({ last, before }: Seen, problem?: string, now = new Date()): string {
  if (!last) return "The cluster has not answered about this job yet.";
  const at = startedText(last.looked_ms, now);
  if (isOver(last.state)) return at;
  if (problem) return `${at}. It was ${PLAIN[last.state]} then.`;
  if (last.state === "unknown" && before) {
    return `${at}. The last known state is "${PLAIN[before.state]}", ${startedText(before.looked_ms, now)}.`;
  }
  return at;
}

export function isOver(state: JobState): boolean {
  return state === "done" || state === "failed" || state === "cancelled";
}

/** A time that the cluster program gave. */
export function timeText(text: string | null, now = new Date()): string {
  const ms = text === null ? NaN : Date.parse(text);
  return Number.isNaN(ms) ? "not known" : startedText(ms, now);
}

const NAMES: Record<string, string> = {
  time: "Time limit",
  gpus: "GPUs",
  cpus_per_task: "Processors",
  cpus_per_gpu: "Processors for each GPU",
  ncpus: "Processors",
  mpiprocs: "MPI processes",
  ompthreads: "Threads for each process",
  memory: "Memory",
  partition: "Partition or queue",
  account: "Account",
  qos: "Quality of service",
  container: "Container",
  chunks: "Chunks",
  place: "Placement",
};
const ORDER = Object.keys(NAMES);

export function resourceName(field: string): string {
  return NAMES[field] ?? field.replace(/_/g, " ");
}

/** The fields that people look at first come first. */
export function resourceFields(resources: Resources): string[] {
  const rank = (field: string): number => (ORDER.includes(field) ? ORDER.indexOf(field) : ORDER.length);
  return Object.keys(resources).sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}

/** At most `most` of the names. */
export function namesText(names: string[], total = names.length, most = 20): string {
  const shown = names.slice(0, most);
  const rest = total - shown.length;
  return shown.join(", ") + (rest > 0 ? ` and ${rest.toLocaleString("en")} more` : "");
}

export function filesText({ files, bytes }: { files: number; bytes: number }): string {
  return `${files.toLocaleString("en")} ${files === 1 ? "file" : "files"}, ${formatBytes(bytes)}`;
}

/** A name for a job from any text. */
export function jobName(text: string): string {
  return text.replace(/[^A-Za-z0-9_-]+/g, "-").replace(/^[-_]+|-+$/g, "").slice(0, 100) || "case";
}
