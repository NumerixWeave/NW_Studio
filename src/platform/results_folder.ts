/** Where the desktop shell keeps run results, how large they are, and when to warn. */

export interface ResultsInfo {
  folder: string;
  default_folder: string;
  /** GB, 10^9 bytes; 0 never warns. */
  warn_above_gb: number;
  /** The results of this session are removed when Studio closes. */
  temporary: boolean;
  /** Why the chosen folder is not used. */
  problem: string;
}

export interface FolderUsage {
  bytes: number;
  files: number;
  oldest_modified_ms: number | null;
  unreadable: number;
}

export interface ResultsState {
  info: ResultsInfo | null;
  usage: FolderUsage | null;
  measuring: boolean;
  error: string;
}

export interface ResultsShell {
  info(): Promise<ResultsInfo>;
  usage(): Promise<FolderUsage>;
  save(folder: string, warnAboveGb: number): Promise<void>;
}

export interface ResultsController {
  getState(): ResultsState;
  subscribe(listener: () => void): () => void;
  /** Read the settings and measure the folder. */
  refresh(): Promise<void>;
  /** Save the settings; true when the service must be started again because the folder is another one. */
  save(folder: string, warnAboveGb: number): Promise<boolean>;
}

export function createResultsController(shell: ResultsShell): ResultsController {
  const listeners = new Set<() => void>();
  let state: ResultsState = { info: null, usage: null, measuring: false, error: "" };
  let generation = 0;

  function update(next: Partial<ResultsState>): void {
    state = { ...state, ...next };
    for (const listener of listeners) listener();
  }

  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    async refresh() {
      const token = ++generation;
      try {
        const info = await shell.info();
        if (token !== generation) return;
        const sameFolder = info.folder === state.info?.folder && !info.temporary;
        update({ info, error: "", measuring: !info.temporary, usage: sameFolder ? state.usage : null });
        if (info.temporary) return;
        const usage = await shell.usage();
        if (token === generation) update({ usage, measuring: false });
      } catch (error) {
        if (token === generation) update({ measuring: false, usage: null, error: messageOf(error) });
      }
    },
    async save(folder, warnAboveGb) {
      const before = state.info;
      await shell.save(folder, warnAboveGb);
      const otherFolder = before === null || before.folder !== folder;
      if (before) {
        update({
          info: { ...before, folder, warn_above_gb: warnAboveGb },
          usage: otherFolder ? null : state.usage,
        });
      }
      return otherFolder;
    },
  };
}

/** The warning about the size of the folder, or null while it is below the limit. */
export function sizeWarning({ info, usage }: ResultsState): string | null {
  if (!info || !usage || info.warn_above_gb <= 0 || usage.bytes <= info.warn_above_gb * 1e9) return null;
  return `The results folder holds ${describeUsage(usage)}. Your limit is ${info.warn_above_gb} GB.`;
}

/** The warning that results will not be kept, or null when they are. */
export function temporaryWarning({ info }: ResultsState): string | null {
  if (!info?.temporary) return null;
  return `${info.problem || "The results folder is not used."} Results of this session are removed when Studio closes or restarts its service.`;
}

export interface ResultsWarning {
  /** Changes when there is something new to warn about, but not with every measurement. */
  key: string;
  text: string;
}

/** The most serious warning that applies now. */
export function resultsWarning(state: ResultsState): ResultsWarning | null {
  const { info } = state;
  if (!info) return null;
  const temporary = temporaryWarning(state);
  if (temporary !== null) return { key: `temporary ${info.problem}`, text: temporary };
  if (info.problem !== "") return { key: `problem ${info.problem}`, text: info.problem };
  const size = sizeWarning(state);
  return size === null ? null : { key: `size ${info.warn_above_gb} ${info.folder}`, text: size };
}

export function describeUsage(usage: FolderUsage): string {
  const files = `${usage.files.toLocaleString("en")} file${usage.files === 1 ? "" : "s"}`;
  const oldest = usage.oldest_modified_ms === null ? "" : `, the oldest from ${formatDate(usage.oldest_modified_ms)}`;
  const missing = usage.unreadable === 0 ? "" : ` (${usage.unreadable} entries could not be read)`;
  return `${formatBytes(usage.bytes)} in ${files}${oldest}${missing}`;
}

export function formatBytes(bytes: number): string {
  const units = ["bytes", "kB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 999.5 && unit < units.length - 1) {
    value /= 1000;
    unit += 1;
  }
  return `${unit === 0 || value >= 100 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

function formatDate(ms: number): string {
  return new Date(ms).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" });
}

export function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

let installed: ResultsController | null = null;

export function installResults(controller: ResultsController | null): ResultsController | null {
  installed = controller;
  return controller;
}

export function getResults(): ResultsController | null {
  return installed;
}
