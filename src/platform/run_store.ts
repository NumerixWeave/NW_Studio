/**
 * Immutable run snapshot. Lifecycle comes from structured events and status,
 * never from parsing application stdout.
 */

import type {
  CapabilitySpec,
  Diagnostic,
  RunArtifact,
  RunEvent,
  RunLog,
  RunProgress,
  RunStatus,
  SemanticVersion,
} from "./api.generated.ts";
import { localPathFromArtifact } from "./run_artifacts.ts";

export const RUN_EVENT_VERSION: SemanticVersion = { major: 1, minor: 0, patch: 0 };
export const DEFAULT_RUN_CAPABILITY = "simulation.run.local";
export const PROTOCOL_RUN_CAPABILITY = "run.execute";

export const TERMINAL_RUN_KINDS = new Set(["completed", "failed", "cancelled"]);
export const KNOWN_RUN_KINDS = new Set([
  "started",
  "progress",
  "log",
  "artifact",
  "diagnostic",
  "completed",
  "failed",
  "cancelled",
]);

export type RunPhase =
  | "idle"
  | "gated"
  | "starting"
  | "running"
  | "disconnected"
  | "completed"
  | "failed"
  | "cancelled"
  | "protocol_error";

export type RunViewState = "idle" | "running" | "done" | "failed" | "cancelled";

/** Lifecycle of a started run as the UI reports it (every view state except idle). */
export type RunState = Exclude<RunViewState, "idle">;

/** Run-state transition listener shared by the inspector Run tab and the workflow shell. */
export type RunStateListener = (state: RunState, detail?: { exitCode?: number }) => void;

/** Cancel/isRunning adapter over the process-wide run controller; there is no second pipeline. */
export interface RunPane {
  start(config?: unknown, outputDir?: string): Promise<void>;
  cancel(): Promise<void>;
  isRunning(): boolean;
}

export interface RunGateSuccess {
  ok: true;
  capabilityId: string;
}

export interface RunGateFailure {
  ok: false;
  code: "not-evaluated" | "invalid" | "capability-unavailable";
  message: string;
  capabilityId?: string;
}

export type RunGateResult = RunGateSuccess | RunGateFailure;

export interface ConsoleEntry {
  sequence: number;
  kind: string;
  tone: "state" | "log" | "progress" | "diagnostic" | "artifact" | "unknown";
  text: string;
}

export interface AcceptedArtifact {
  name: string;
  handle: RunArtifact["handle"];
  declared: boolean;
  localPath: string | null;
}

export interface RunSnapshot {
  phase: RunPhase;
  runId: string | null;
  status: RunStatus | null;
  progress: RunProgress | null;
  logs: Array<{ sequence: number; stream: string; text: string }>;
  diagnostics: Diagnostic[];
  artifacts: AcceptedArtifact[];
  events: RunEvent[];
  console: ConsoleEntry[];
  lastSequence: number;
  exitCode: number | null;
  terminalKind: string;
  gate: RunGateResult | null;
  cancelRequested: boolean;
  cancelError: string | null;
  protocolError: string | null;
  artifactRoots: string[];
}

export interface RunStore {
  getState(): RunSnapshot;
  subscribe(listener: () => void): () => void;
  reset(): RunSnapshot;
  replace(next: RunSnapshot): RunSnapshot;
}

export interface RunControllerHandle {
  readonly store: RunStore;
  isActive(): boolean;
  requestStart(): Promise<void>;
  start(input: StartRunInput): Promise<StartRunResult>;
  /** Follow a run that was started before the window was loaded again. */
  resume(): Promise<void>;
  cancel(): Promise<void>;
  shutdown(): Promise<void>;
  openArtifact(artifact: AcceptedArtifact): Promise<OpenArtifactResult>;
  setStartHandler(handler: () => Promise<void> | void): void;
  setSelectedCapability(capabilityId: string | undefined): void;
}

export interface StartRunInput {
  documentAppId: string;
  document: unknown;
  evaluation: { valid?: boolean | null } | null;
  capabilities: readonly CapabilitySpec[];
  selectedCapability?: string;
  artifactRoots?: readonly string[];
  /** Run options; left out of the request when undefined. */
  options?: Record<string, unknown>;
}

export type StartRunResult =
  | { ok: true; runId: string }
  | {
      ok: false;
      reason: "gated" | "busy" | "no-app" | "start-failed";
      message: string;
    };

export type OpenArtifactResult =
  | { ok: true; path: string }
  | { ok: false; message: string };

let installed: RunControllerHandle | null = null;

export function getRunController(): RunControllerHandle | null {
  return installed;
}

export function installRunController(controller: RunControllerHandle): RunControllerHandle {
  installed = controller;
  return controller;
}

/** @internal — tests reset the process-wide controller between cases. */
export function _resetRunControllerForTest(): void {
  installed = null;
}

export function idleRunSnapshot(artifactRoots: readonly string[] = []): RunSnapshot {
  return {
    phase: "idle",
    runId: null,
    status: null,
    progress: null,
    logs: [],
    diagnostics: [],
    artifacts: [],
    events: [],
    console: [],
    lastSequence: -1,
    exitCode: null,
    terminalKind: "",
    gate: null,
    cancelRequested: false,
    cancelError: null,
    protocolError: null,
    artifactRoots: [...artifactRoots],
  };
}

export function createRunStore(initial?: Partial<RunSnapshot>): RunStore {
  let state: RunSnapshot = { ...idleRunSnapshot(), ...initial };
  const listeners = new Set<() => void>();
  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    reset() {
      return replace({ ...idleRunSnapshot(state.artifactRoots) });
    },
    replace,
  };

  function replace(next: RunSnapshot): RunSnapshot {
    state = next;
    for (const listener of listeners) listener();
    return state;
  }
}

export function isTerminalPhase(phase: RunPhase): boolean {
  return phase === "completed" || phase === "failed" || phase === "cancelled";
}

export function isActiveSnapshot(snapshot: RunSnapshot): boolean {
  return snapshot.runId !== null && !isTerminalPhase(snapshot.phase);
}

export function viewStateOf(phase: RunPhase): RunViewState {
  if (phase === "starting" || phase === "running" || phase === "disconnected") return "running";
  if (phase === "completed") return "done";
  if (phase === "failed" || phase === "protocol_error") return "failed";
  if (phase === "cancelled") return "cancelled";
  return "idle";
}

export function gateRun(input: {
  evaluation?: { valid?: boolean | null } | null;
  capabilities?: readonly CapabilitySpec[] | null;
  selectedCapability?: string;
}): RunGateResult {
  const valid = input.evaluation?.valid;
  if (valid !== true) {
    if (valid === false) {
      return {
        ok: false,
        code: "invalid",
        message: "Evaluation reported blocking issues.",
      };
    }
    return {
      ok: false,
      code: "not-evaluated",
      message: "Run requires a successful provider evaluation.",
    };
  }
  const capabilities = input.capabilities ?? [];
  const resolved = resolveRunCapability(capabilities, input.selectedCapability);
  if (!resolved) {
    const wanted = input.selectedCapability?.trim() || DEFAULT_RUN_CAPABILITY;
    return {
      ok: false,
      code: "capability-unavailable",
      message: `Run capability ${wanted} is not available.`,
      capabilityId: wanted,
    };
  }
  if (resolved.available === false) {
    return {
      ok: false,
      code: "capability-unavailable",
      message:
        resolved.unavailable_reason.trim() ||
        `Run capability ${resolved.id} is not available.`,
      capabilityId: resolved.id,
    };
  }
  return { ok: true, capabilityId: resolved.id };
}

export function resolveRunCapability(
  capabilities: readonly CapabilitySpec[],
  selected?: string
): CapabilitySpec | undefined {
  const selectedId = selected?.trim() ?? "";
  const aliases = new Set([DEFAULT_RUN_CAPABILITY, PROTOCOL_RUN_CAPABILITY]);
  const search = selectedId && !aliases.has(selectedId)
    ? [selectedId]
    : [selectedId || DEFAULT_RUN_CAPABILITY, PROTOCOL_RUN_CAPABILITY, DEFAULT_RUN_CAPABILITY];
  const seen = new Set<string>();
  for (const id of search) {
    if (!id || seen.has(id)) continue;
    seen.add(id);
    const found = capabilities.find((capability) => capability.id === id);
    if (found) return found;
  }
  return undefined;
}

export function isCompatibleRunEventVersion(
  version: SemanticVersion | null | undefined,
  required: SemanticVersion = RUN_EVENT_VERSION
): boolean {
  return typeof version?.major === "number" && version.major === required.major;
}

export type DecodedRunEvent =
  | { ok: true; event: RunEvent }
  | { ok: false; code: "malformed" | "incompatible-version"; message: string };

export function decodeRunEvent(data: string): DecodedRunEvent {
  let raw: unknown;
  try {
    raw = JSON.parse(data) as unknown;
  } catch {
    return { ok: false, code: "malformed", message: "run event is not valid JSON" };
  }
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    return { ok: false, code: "malformed", message: "run event is not an object" };
  }
  const record = raw as Record<string, unknown>;
  const runId = record.run_id;
  const sequence = record.sequence;
  const kind = record.kind;
  const version = record.version;
  if (typeof runId !== "string" || !runId.trim()) {
    return { ok: false, code: "malformed", message: "run event omitted run_id" };
  }
  if (typeof sequence !== "number" || !Number.isFinite(sequence) || sequence < 0) {
    return { ok: false, code: "malformed", message: "run event omitted sequence" };
  }
  if (typeof kind !== "string" || !kind.trim()) {
    return { ok: false, code: "malformed", message: "run event omitted kind" };
  }
  if (
    version === null ||
    typeof version !== "object" ||
    Array.isArray(version) ||
    typeof (version as SemanticVersion).major !== "number"
  ) {
    return { ok: false, code: "malformed", message: "run event omitted version" };
  }
  const semantic = {
    major: (version as SemanticVersion).major,
    minor: typeof (version as SemanticVersion).minor === "number" ? (version as SemanticVersion).minor : 0,
    patch: typeof (version as SemanticVersion).patch === "number" ? (version as SemanticVersion).patch : 0,
  };
  if (!isCompatibleRunEventVersion(semantic)) {
    return {
      ok: false,
      code: "incompatible-version",
      message: `run event version ${semantic.major}.${semantic.minor}.${semantic.patch} is incompatible`,
    };
  }
  const event = { ...(record as RunEvent), run_id: runId, sequence, kind, version: semantic };
  const missing = missingKnownPayload(event);
  if (missing) {
    return { ok: false, code: "malformed", message: missing };
  }
  return { ok: true, event };
}

export function applyRunEvent(state: RunSnapshot, event: RunEvent): RunSnapshot {
  if (isTerminalPhase(state.phase) || state.phase === "protocol_error") return state;
  if (state.runId && event.run_id !== state.runId) return state;
  if (event.sequence <= state.lastSequence) return state;
  const next: RunSnapshot = {
    ...state,
    runId: event.run_id,
    lastSequence: event.sequence,
    events: [...state.events, event],
    console: [...state.console, consoleEntry(event)],
  };
  if (event.kind === "started") {
    next.phase = "running";
    return next;
  }
  if (event.kind === "progress" && event.progress) {
    next.progress = event.progress;
    if (next.phase === "starting") next.phase = "running";
    return next;
  }
  if (event.kind === "log" && event.log) {
    next.logs = [...next.logs, { sequence: event.sequence, stream: event.log.stream, text: event.log.text }];
    return next;
  }
  if (event.kind === "diagnostic" && event.diagnostic) {
    next.diagnostics = [...next.diagnostics, event.diagnostic];
    return next;
  }
  if (event.kind === "artifact" && event.artifact) {
    next.artifacts = [...next.artifacts, acceptArtifact(event.artifact, next.artifactRoots)];
    return next;
  }
  if (event.kind === "completed") {
    next.phase = "completed";
    next.terminalKind = "completed";
    next.exitCode = event.exit_code ?? 0;
    return next;
  }
  if (event.kind === "failed") {
    next.phase = "failed";
    next.terminalKind = "failed";
    next.exitCode = event.exit_code ?? null;
    return next;
  }
  if (event.kind === "cancelled") {
    next.phase = "cancelled";
    next.terminalKind = "cancelled";
    next.exitCode = event.exit_code ?? null;
    return next;
  }
  if (next.phase === "starting") next.phase = "running";
  return next;
}

export function applyRunStatus(state: RunSnapshot, status: RunStatus): RunSnapshot {
  const next: RunSnapshot = {
    ...state,
    runId: status.run_id || state.runId,
    status,
  };
  const terminal = status.terminal_kind || "";
  if (isTerminalPhase(state.phase)) {
    return next;
  }
  if (state.phase === "protocol_error" && !terminal) {
    return next;
  }
  if (terminal === "completed") {
    next.phase = "completed";
    next.terminalKind = "completed";
    next.exitCode = status.exit_code ?? next.exitCode;
    return next;
  }
  if (terminal === "failed") {
    next.phase = "failed";
    next.terminalKind = "failed";
    next.exitCode = status.exit_code ?? next.exitCode;
    return next;
  }
  if (terminal === "cancelled") {
    next.phase = "cancelled";
    next.terminalKind = "cancelled";
    next.exitCode = status.exit_code ?? next.exitCode;
    return next;
  }
  if (status.active) {
    if (state.phase === "disconnected" || state.phase === "starting" || state.phase === "idle") {
      next.phase = "running";
    }
    return next;
  }
  return next;
}

export function applyProtocolError(state: RunSnapshot, message: string): RunSnapshot {
  if (isTerminalPhase(state.phase)) {
    return { ...state, protocolError: message };
  }
  return {
    ...state,
    phase: "protocol_error",
    protocolError: message,
    console: [
      ...state.console,
      {
        sequence: state.lastSequence + 1,
        kind: "protocol_error",
        tone: "state",
        text: message,
      },
    ],
  };
}

export function applyDisconnect(state: RunSnapshot): RunSnapshot {
  if (isTerminalPhase(state.phase) || state.phase === "protocol_error") return state;
  if (state.phase === "idle" || state.phase === "gated") return state;
  return { ...state, phase: "disconnected" };
}

export function applyGate(state: RunSnapshot, gate: RunGateResult): RunSnapshot {
  if (gate.ok) return { ...state, gate };
  return {
    ...state,
    phase: "gated",
    gate,
    protocolError: null,
    console: [
      {
        sequence: 0,
        kind: "gated",
        tone: "state",
        text: gate.message,
      },
    ],
  };
}

export function applyStarting(artifactRoots: readonly string[] = []): RunSnapshot {
  return {
    ...idleRunSnapshot(artifactRoots),
    phase: "starting",
  };
}

export function applyStartFailed(
  state: RunSnapshot,
  message: string,
  diagnostics: Diagnostic[] = []
): RunSnapshot {
  return {
    ...state,
    diagnostics,
    phase: "failed",
    protocolError: null,
    console: [
      ...state.console,
      { sequence: state.lastSequence + 1, kind: "failed", tone: "state", text: message },
    ],
  };
}

export function applyCancelRequested(state: RunSnapshot): RunSnapshot {
  return { ...state, cancelRequested: true, cancelError: null };
}

export function applyCancelError(state: RunSnapshot, message: string): RunSnapshot {
  return {
    ...state,
    cancelError: message,
    cancelRequested: true,
    console: [
      ...state.console,
      {
        sequence: state.lastSequence + 1,
        kind: "cancel_failed",
        tone: "state",
        text: `cancel failed: ${message}`,
      },
    ],
  };
}

function missingKnownPayload(event: RunEvent): string | null {
  if (event.kind === "progress" && event.progress == null) {
    return "a 'progress' event must carry 'progress'";
  }
  if (event.kind === "log" && event.log == null) {
    return "a 'log' event must carry 'log'";
  }
  if (event.kind === "artifact" && event.artifact == null) {
    return "an 'artifact' event must carry 'artifact'";
  }
  if (event.kind === "diagnostic" && event.diagnostic == null) {
    return "a 'diagnostic' event must carry 'diagnostic'";
  }
  if (event.kind === "failed" && event.error == null) {
    return "a 'failed' event must carry 'error'";
  }
  if (event.kind === "completed" && event.exit_code == null) {
    return "a 'completed' event must carry an exit code";
  }
  return null;
}

function acceptArtifact(artifact: RunArtifact, roots: readonly string[]): AcceptedArtifact {
  return {
    name: artifact.name,
    handle: artifact.handle,
    declared: artifact.declared !== false,
    localPath: localPathFromArtifact(artifact, roots),
  };
}

function consoleEntry(event: RunEvent): ConsoleEntry {
  const sequence = event.sequence;
  const kind = event.kind;
  if (kind === "started") {
    return { sequence, kind, tone: "state", text: `started ${event.run_id}` };
  }
  if (kind === "progress") {
    return { sequence, kind, tone: "progress", text: formatProgress(event.progress) };
  }
  if (kind === "log") {
    return { sequence, kind, tone: "log", text: formatLog(event.log) };
  }
  if (kind === "diagnostic") {
    return { sequence, kind, tone: "diagnostic", text: formatDiagnostic(event.diagnostic) };
  }
  if (kind === "artifact") {
    return { sequence, kind, tone: "artifact", text: event.artifact?.name || "artifact" };
  }
  if (kind === "completed") {
    return { sequence, kind, tone: "state", text: `completed exit ${event.exit_code}` };
  }
  if (kind === "failed") {
    return {
      sequence,
      kind,
      tone: "state",
      text: event.error?.message || event.reason || "failed",
    };
  }
  if (kind === "cancelled") {
    return { sequence, kind, tone: "state", text: event.reason || "cancelled" };
  }
  return { sequence, kind, tone: "unknown", text: kind };
}

function formatProgress(progress: RunProgress | null | undefined): string {
  if (!progress) return "progress";
  const parts: string[] = [];
  if (progress.stage) parts.push(progress.stage);
  if (progress.message) parts.push(progress.message);
  if (progress.fraction !== null && progress.fraction !== undefined) {
    parts.push(`${Math.round(progress.fraction * 100)}%`);
  }
  if (progress.step !== null && progress.total_steps !== null && progress.step !== undefined) {
    parts.push(`${progress.step}/${progress.total_steps}`);
  }
  return parts.join(" ") || "progress";
}

function formatLog(log: RunLog | null | undefined): string {
  if (!log) return "";
  return log.text;
}

function formatDiagnostic(diagnostic: Diagnostic | null | undefined): string {
  if (!diagnostic) return "diagnostic";
  return `${diagnostic.severity}: ${diagnostic.message}`;
}
