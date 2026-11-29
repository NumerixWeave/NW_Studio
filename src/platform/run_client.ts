/** Provider-independent run client over POST /api/runs and GET /api/runs/{id}/events. */

import { capabilityRequest, capabilityStream } from "./capability_client.ts";
import type {
  DocumentEnvelopeInput,
  ResolvedArtifactPath,
  RunStatus,
  StartRunRequest,
} from "./api.generated.ts";
import { isOpaqueResourceHandle, resolveContainedLocalPath } from "./run_artifacts.ts";
import {
  applyCancelError,
  applyCancelRequested,
  applyDisconnect,
  applyGate,
  applyProtocolError,
  applyRunEvent,
  applyRunStatus,
  applyStartFailed,
  applyStarting,
  createRunStore,
  decodeRunEvent,
  gateRun,
  getRunController,
  installRunController,
  isActiveSnapshot,
  isTerminalPhase,
  type AcceptedArtifact,
  type OpenArtifactResult,
  type RunControllerHandle,
  type RunStore,
  type StartRunInput,
  type StartRunResult,
} from "./run_store.ts";
import { openContainedPath, resolveContainedPath } from "../tauri.ts";

export interface SseFrame {
  event: string;
  data: string;
  id?: string;
}

export interface RunTransport {
  request<T>(path: string, body?: unknown, init?: RequestInit): Promise<T>;
  stream(path: string, init?: RequestInit): Promise<Response>;
}

export interface ArtifactOpener {
  resolveContainedPath(path: string, roots: readonly string[]): Promise<string>;
  openPath(path: string): Promise<void>;
}

export interface RunControllerOptions {
  transport?: RunTransport;
  opener?: ArtifactOpener;
  reconnectDelayMs?: number;
  maxReconnects?: number;
  store?: RunStore;
}

export function defaultRunTransport(): RunTransport {
  return {
    request<T>(path: string, body?: unknown, init?: RequestInit): Promise<T> {
      return capabilityRequest<T>(path, body, init);
    },
    stream(path: string, init?: RequestInit): Promise<Response> {
      return capabilityStream(path, init);
    },
  };
}

export function defaultArtifactOpener(): ArtifactOpener {
  return {
    async resolveContainedPath(path, roots) {
      const lexical = resolveContainedLocalPath(path, roots);
      if (lexical === null) {
        throw new Error("artifact path is outside the allowed roots");
      }
      try {
        return await resolveContainedPath(path, roots);
      } catch {
        return lexical;
      }
    },
    openPath(path) {
      return openContainedPath(path);
    },
  };
}

export function createRunController(options: RunControllerOptions = {}): RunControllerHandle {
  const previous = getRunController();
  if (previous) void previous.shutdown();
  const controller = new RunClient(options);
  return installRunController(controller);
}

export async function* parseSseFrames(
  reader: ReadableStreamDefaultReader<Uint8Array>
): AsyncGenerator<SseFrame> {
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { done, value } = await reader.read();
    if (value) buffer += decoder.decode(value, { stream: true });
    if (done) buffer += decoder.decode();
    buffer = buffer.replace(/\r\n/g, "\n");
    let sep: number;
    while ((sep = buffer.indexOf("\n\n")) !== -1) {
      const frame = buffer.slice(0, sep);
      buffer = buffer.slice(sep + 2);
      yield parseSseFrame(frame);
    }
    if (done) {
      const rest = buffer.trim();
      if (rest) yield parseSseFrame(rest);
      return;
    }
  }
}

function parseSseFrame(frame: string): SseFrame {
  let event = "message";
  let id: string | undefined;
  const dataLines: string[] = [];
  for (const line of frame.split("\n")) {
    if (!line || line.startsWith(":")) continue;
    if (line.startsWith("event:")) {
      event = line.slice("event:".length).replace(/^ /, "");
    } else if (line.startsWith("data:")) {
      dataLines.push(line.slice("data:".length).replace(/^ /, ""));
    } else if (line.startsWith("id:")) {
      id = line.slice("id:".length).replace(/^ /, "");
    }
  }
  return { event, data: dataLines.join("\n"), id };
}

class RunClient implements RunControllerHandle {
  readonly store: RunStore;
  private readonly transport: RunTransport;
  private readonly opener: ArtifactOpener | null;
  private readonly reconnectDelayMs: number;
  private readonly maxReconnects: number;
  private abort: AbortController | null = null;
  private startHandler: (() => Promise<void> | void) | null = null;
  private selectedCapability: string | undefined;

  constructor(options: RunControllerOptions) {
    this.store = options.store ?? createRunStore();
    this.transport = options.transport ?? defaultRunTransport();
    this.opener = options.opener === undefined ? defaultArtifactOpener() : options.opener;
    this.reconnectDelayMs = options.reconnectDelayMs ?? 250;
    this.maxReconnects = options.maxReconnects ?? 8;
  }

  isActive(): boolean {
    return isActiveSnapshot(this.store.getState());
  }

  setStartHandler(handler: () => Promise<void> | void): void {
    this.startHandler = handler;
  }

  setSelectedCapability(capabilityId: string | undefined): void {
    this.selectedCapability = capabilityId;
  }

  async requestStart(): Promise<void> {
    if (this.startHandler) {
      await this.startHandler();
      return;
    }
  }

  async start(input: StartRunInput): Promise<StartRunResult> {
    if (this.isActive()) {
      return { ok: false, reason: "busy", message: "a run is already active" };
    }
    if (!input.documentAppId) {
      return { ok: false, reason: "no-app", message: "no application is associated with this document" };
    }
    this.abort?.abort();
    this.abort = new AbortController();
    const roots = input.artifactRoots ?? [];
    this.store.replace(applyStarting(roots));
    const gate = gateRun({
      evaluation: input.evaluation,
      capabilities: input.capabilities,
      selectedCapability: input.selectedCapability ?? this.selectedCapability,
    });
    if (!gate.ok) {
      this.store.replace(applyGate(this.store.getState(), gate));
      return { ok: false, reason: "gated", message: gate.message };
    }
    this.store.replace(applyGate(this.store.getState(), gate));

    const body: StartRunRequest = {
      app_id: input.documentAppId,
      document: input.document as DocumentEnvelopeInput,
    };
    let status: RunStatus;
    try {
      status = await this.transport.request<RunStatus>("/api/runs", body);
    } catch (err) {
      const message = errorMessage(err);
      this.store.replace(applyStartFailed(this.store.getState(), message));
      return { ok: false, reason: "start-failed", message };
    }
    this.store.replace(applyRunStatus(this.store.getState(), status));
    const runId = status.run_id;
    if (!runId) {
      const message = "start run omitted run_id";
      this.store.replace(applyStartFailed(this.store.getState(), message));
      return { ok: false, reason: "start-failed", message };
    }
    await this.consume(runId, this.abort.signal);
    return { ok: true, runId };
  }

  async cancel(): Promise<void> {
    const snapshot = this.store.getState();
    const runId = snapshot.runId;
    if (!runId || isTerminalPhase(snapshot.phase)) return;
    this.store.replace(applyCancelRequested(snapshot));
    try {
      const status = await this.transport.request<RunStatus>(
        `/api/runs/${encodeURIComponent(runId)}`,
        undefined,
        { method: "DELETE" }
      );
      this.store.replace(applyRunStatus(this.store.getState(), status));
    } catch (err) {
      this.store.replace(applyCancelError(this.store.getState(), errorMessage(err)));
    }
  }

  async shutdown(): Promise<void> {
    this.abort?.abort();
    const snapshot = this.store.getState();
    const runId = snapshot.runId;
    if (!runId || isTerminalPhase(snapshot.phase)) return;
    try {
      const status = await this.transport.request<RunStatus>(
        `/api/runs/${encodeURIComponent(runId)}`
      );
      this.store.replace(applyRunStatus(this.store.getState(), status));
      const next = this.store.getState();
      if (!isTerminalPhase(next.phase) && next.status?.active) {
        this.store.replace(applyDisconnect(next));
      } else if (!isTerminalPhase(next.phase) && !next.status?.active && !next.terminalKind) {
        this.store.replace(applyDisconnect(next));
      }
    } catch {
      this.store.replace(applyDisconnect(this.store.getState()));
    }
  }

  async openArtifact(artifact: AcceptedArtifact): Promise<OpenArtifactResult> {
    const roots = this.store.getState().artifactRoots;
    if (!artifact.localPath) {
      const handle = artifact.handle.handle;
      if (typeof handle !== "string" || !handle.startsWith("artifact:")) {
        return { ok: false, message: "artifact is not a service-issued run handle" };
      }
      try {
        const projection = await this.transport.request<ResolvedArtifactPath>(
          "/api/runs/artifacts/resolve",
          { handle }
        );
        if (!isAbsoluteLocalPath(projection.path)) {
          return { ok: false, message: "artifact service returned an invalid local path" };
        }
        if (this.opener) await this.opener.openPath(projection.path);
        return { ok: true, path: projection.path };
      } catch {
        return { ok: false, message: "artifact is stale, unavailable, or could not be opened" };
      }
    }
    const contained = resolveContainedLocalPath(artifact.localPath, roots);
    if (contained === null) {
      return { ok: false, message: "artifact path is outside the allowed roots" };
    }
    if (!this.opener) return { ok: true, path: contained };
    try {
      const resolved = await this.opener.resolveContainedPath(contained, roots);
      await this.opener.openPath(resolved);
      return { ok: true, path: resolved };
    } catch (err) {
      return { ok: false, message: errorMessage(err) };
    }
  }

  private async consume(runId: string, signal: AbortSignal): Promise<void> {
    let after = this.store.getState().lastSequence;
    let attempts = 0;
    while (!signal.aborted) {
      try {
        const response = await this.transport.stream(eventsPath(runId, after), { signal });
        const reader = response.body?.getReader();
        if (!reader) throw new Error("run event stream has no body");
        for await (const frame of parseSseFrames(reader)) {
          if (signal.aborted) return;
          this.handleFrame(frame);
          after = this.store.getState().lastSequence;
          const phase = this.store.getState().phase;
          if (isTerminalPhase(phase) || phase === "protocol_error") return;
        }
      } catch (err) {
        if (signal.aborted || isAbortError(err)) return;
        attempts += 1;
        if (await this.finishOrReconnect(runId, signal, attempts)) return;
        after = this.store.getState().lastSequence;
        continue;
      }
      if (
        isTerminalPhase(this.store.getState().phase) ||
        this.store.getState().phase === "protocol_error"
      ) {
        return;
      }
      attempts += 1;
      if (await this.finishOrReconnect(runId, signal, attempts)) return;
      after = this.store.getState().lastSequence;
    }
  }

  private async finishOrReconnect(
    runId: string,
    signal: AbortSignal,
    attempts: number
  ): Promise<boolean> {
    if (signal.aborted) return true;
    try {
      const status = await this.transport.request<RunStatus>(
        `/api/runs/${encodeURIComponent(runId)}`
      );
      this.store.replace(applyRunStatus(this.store.getState(), status));
      const snapshot = this.store.getState();
      if (isTerminalPhase(snapshot.phase) || snapshot.phase === "protocol_error") return true;
      if (!status.active) {
        if (!snapshot.terminalKind) this.store.replace(applyDisconnect(snapshot));
        return true;
      }
    } catch (err) {
      if (signal.aborted || isAbortError(err)) return true;
    }
    if (attempts > this.maxReconnects) {
      this.store.replace(applyDisconnect(this.store.getState()));
      return true;
    }
    try {
      await delay(this.reconnectDelayMs, signal);
    } catch {
      return true;
    }
    return false;
  }

  private handleFrame(frame: SseFrame): void {
    const decoded = decodeRunEvent(frame.data);
    if (!decoded.ok) {
      this.store.replace(applyProtocolError(this.store.getState(), decoded.message));
      return;
    }
    this.store.replace(applyRunEvent(this.store.getState(), decoded.event));
  }
}

function isAbsoluteLocalPath(path: unknown): path is string {
  if (typeof path !== "string" || !path.trim() || path.includes("\0")) return false;
  if (isOpaqueResourceHandle(path)) return false;
  return path.startsWith("/") || path.startsWith("\\\\") || /^[a-zA-Z]:[\\/]/.test(path);
}

function eventsPath(runId: string, after: number): string {
  return `/api/runs/${encodeURIComponent(runId)}/events?after=${after}`;
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function isAbortError(err: unknown): boolean {
  if (!err || typeof err !== "object") return false;
  const name = (err as { name?: string }).name;
  const message = err instanceof Error ? err.message : String(err);
  return name === "AbortError" || /abort/i.test(message);
}

function delay(ms: number, signal: AbortSignal): Promise<void> {
  if (ms <= 0) {
    if (signal.aborted) return Promise.reject(new DOMException("Aborted", "AbortError"));
    return Promise.resolve();
  }
  return new Promise((resolve, reject) => {
    const timer = setTimeout(resolve, ms);
    const onAbort = (): void => {
      clearTimeout(timer);
      reject(new DOMException("Aborted", "AbortError"));
    };
    if (signal.aborted) {
      onAbort();
      return;
    }
    signal.addEventListener("abort", onAbort, { once: true });
  });
}
