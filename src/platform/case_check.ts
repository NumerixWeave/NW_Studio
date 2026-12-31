/**
 * The case check of the service, from protocol 1.3 on: whether the open case can run with the
 * chosen options, with the files it reads and the mesh taken into account.
 */

import type { CaseCheck, CaseFinding } from "./api.generated.ts";
import { capabilityRequest, getNegotiatedProtocol, protocolRangeContains } from "./capability_client.ts";
import { jsonEqual, utf8Length, type SimulationDocument } from "./document_store.ts";
import { pathForService, refusedFolder } from "./readable_folders.ts";
import { refusalMessage, type RunOptionValues } from "./run_options.ts";

const CHECK_SINCE = { major: 1, minor: 3, patch: 0 };
/** Files can change without Studio seeing it, so an answer is not used for long. */
const FRESH_MS = 30_000;
/** After a refusal, the user may have put a missing file in its place. */
const FRESH_REFUSAL_MS = 2_000;

export function serviceChecksCases(): boolean {
  const protocol = getNegotiatedProtocol()?.protocol;
  return protocol !== undefined && protocolRangeContains(protocol, CHECK_SINCE);
}

export interface CaseCheckState {
  status: "none" | "checking" | "done" | "failed";
  check: CaseCheck | null;
  /** The options that the check was made for. */
  options: RunOptionValues | undefined;
  error: string;
  /** The folder that the user would have to add before the service can answer; else "". */
  folder: string;
}

export interface CaseCheckController {
  getState(): CaseCheckState;
  subscribe(listener: () => void): () => void;
  /** Whether the answer is about the case and the run options as they are now. */
  isCurrent(): boolean;
  /** Check now. Null when the service gave no answer; the state says why. */
  run(): Promise<CaseCheck | null>;
  /** Like `run`, but a running check or an answer from just before is good enough. */
  ensure(): Promise<CaseCheck | null>;
  /** Forget the answer, which came from another service. */
  reset(): void;
}

export interface CaseCheckControllerInput {
  document: () => SimulationDocument;
  options: (appId: string) => Promise<RunOptionValues | undefined>;
  /** The options as chosen now, to see whether an answer is still about them. */
  chosen?: () => unknown;
  request?: <T>(path: string, body: unknown) => Promise<T>;
  now?: () => number;
}

export function createCaseCheckController(input: CaseCheckControllerInput): CaseCheckController {
  const request = input.request ?? (<T>(path: string, body: unknown) => capabilityRequest<T>(path, body));
  const now = input.now ?? (() => Date.now());
  const listeners = new Set<() => void>();
  const nothing: CaseCheckState = { status: "none", check: null, options: undefined, error: "", folder: "" };
  let state = nothing;
  let checked: { about: ReturnType<typeof about>; at: number; answer: Promise<CaseCheck | null> } | null = null;
  let generation = 0;

  function update(next: Partial<CaseCheckState>): void {
    state = { ...state, ...next };
    for (const listener of listeners) listener();
  }

  /** Everything that an answer depends on, apart from the files. */
  function about(): Record<string, unknown> {
    const { appId, authored, source } = input.document();
    return { appId, authored, path: source?.path ?? "", options: input.chosen?.() ?? null };
  }

  function isCurrent(): boolean {
    return checked !== null && jsonEqual(checked.about, about());
  }

  function run(): Promise<CaseCheck | null> {
    const document = input.document();
    if (document.appId === null) return Promise.resolve(null);
    const own = ++generation;
    const answer = ask(own, document, document.appId);
    checked = { about: about(), at: now(), answer };
    update({ status: "checking", error: "", folder: "" });
    return answer;
  }

  /** Whoever waits for a check that was replaced wants the one that replaced it. */
  function newer(): Promise<CaseCheck | null> {
    return checked?.answer ?? Promise.resolve(null);
  }

  async function ask(own: number, document: SimulationDocument, appId: string): Promise<CaseCheck | null> {
    try {
      const options = await input.options(appId);
      // Reading the options can be what brings them on screen.
      if (own === generation && checked) checked.about = { ...checked.about, options: input.chosen?.() ?? null };
      const content = yamlOf(document.authored ?? {});
      const check = await request<CaseCheck>(`/api/apps/${encodeURIComponent(appId)}/documents/check`, {
        content,
        // The case as it is on screen, also when it is not saved.
        source: { format: "yaml", path: pathForService(document.source?.path ?? ""), byte_length: utf8Length(content), sha256: "" },
        ...(options === undefined ? {} : { options }),
      });
      if (own !== generation) return newer();
      if (checked) checked.at = now();
      update({ status: "done", check, options });
      return check;
    } catch (error) {
      if (own !== generation) return newer();
      update({ status: "failed", check: null, error: refusalMessage(error), folder: refusedFolder(error) });
      return null;
    }
  }

  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    isCurrent,
    run,
    ensure() {
      if (checked === null || !isCurrent()) return run();
      if (state.status === "checking") return checked.answer;
      const fresh = state.check?.ready ? FRESH_MS : FRESH_REFUSAL_MS;
      return state.status === "done" && now() - checked.at < fresh ? checked.answer : run();
    },
    reset() {
      generation += 1;
      checked = null;
      state = nothing;
    },
  };
}

/**
 * The document as YAML, the one format that every application reads. JSON is YAML, except that
 * YAML 1.1 takes a number like 1e-7, without a decimal point, for a text.
 */
export function yamlOf(value: unknown): string {
  if (typeof value === "number") return JSON.stringify(value).replace(/^(-?\d+)e/, "$1.0e");
  if (Array.isArray(value)) return `[${value.map((item) => yamlOf(item ?? null)).join(", ")}]`;
  if (value !== null && typeof value === "object") {
    const entries = Object.entries(value).filter(([, item]) => item !== undefined);
    return `{${entries.map(([key, item]) => `${yamlText(key)}: ${yamlOf(item)}`).join(", ")}}`;
  }
  return yamlText(value);
}

/** YAML refuses some characters in a text, or reads them as spaces, unless they are escaped. */
function yamlText(value: unknown): string {
  return JSON.stringify(value).replace(
    /[\u007f-\u009f\u2028\u2029\ufeff\ufffe\uffff]/g,
    (character) => `\\u${character.charCodeAt(0).toString(16).padStart(4, "0")}`
  );
}

export interface FindingGroup {
  id: "fix" | "decide" | "know";
  title: string;
  findings: CaseFinding[];
}

/** Said about almost every case, so it is shown apart and not as a finding about this one. */
const STUDY_NOT_LISTED = "study_not_listed";

/** What the service says about the kind of study, when it is not on its list of supported ones. */
export function studyNote(check: CaseCheck): string {
  return (check.findings ?? []).find((finding) => finding.code === STUDY_NOT_LISTED)?.message ?? "";
}

export function groupsOf(check: CaseCheck): FindingGroup[] {
  const of = (...levels: CaseFinding["level"][]): CaseFinding[] =>
    (check.findings ?? []).filter((finding) => levels.includes(finding.level) && finding.code !== STUDY_NOT_LISTED);
  const groups: FindingGroup[] = [
    { id: "fix", title: "Must be fixed", findings: of("block") },
    { id: "decide", title: "Your decision", findings: of("ask") },
    { id: "know", title: "Good to know", findings: of("warn", "suggest") },
  ];
  return groups.filter((group) => group.findings.length > 0);
}

/** What the user should know about a case that runs all the same. */
export function notesOf(check: CaseCheck): string[] {
  return groupsOf(check)
    .flatMap((group) => group.findings)
    .filter((finding) => finding.level === "warn")
    .map((finding) => finding.message);
}
