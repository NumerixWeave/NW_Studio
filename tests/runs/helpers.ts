import type {
  CapabilitySpec,
  RunEvent,
  RunStatus,
  SemanticVersion,
} from "../../src/platform/api.generated.ts";
import type { RunTransport } from "../../src/platform/run_client.ts";
import type { StartRunInput } from "../../src/platform/run_store.ts";

export const enc = new TextEncoder();

export function version(over: Partial<SemanticVersion> = {}): SemanticVersion {
  return { major: 1, minor: 0, patch: 0, ...over };
}

export function capability(
  id: string,
  available = true,
  unavailable_reason = ""
): CapabilitySpec {
  return {
    id,
    title: id,
    contract_version: version(),
    available,
    unavailable_reason,
    maturity: "stable",
    input_schema: null,
    output_schema: null,
  };
}

export function documentEnvelope(appId = "mockapp"): StartRunInput["document"] {
  return {
    app_id: appId,
    authored: { name: "case" },
    schema_id: "mock.schema",
    schema_version: version(),
    provider_revision: "rev-1",
  };
}

export function startInput(over: Partial<StartRunInput> = {}): StartRunInput {
  return {
    documentAppId: "mockapp",
    document: documentEnvelope(),
    evaluation: { valid: true },
    capabilities: [capability("run.execute")],
    artifactRoots: ["/tmp/run"],
    ...over,
  };
}

export function runEvent(over: Partial<RunEvent> = {}): RunEvent {
  return {
    run_id: "run-1",
    sequence: 0,
    kind: "started",
    version: version(),
    artifact: null,
    diagnostic: null,
    error: null,
    exit_code: null,
    log: null,
    progress: null,
    reason: "",
    timestamp: "2026-08-17T18:30:00Z",
    ...over,
  };
}

export function runStatus(over: Partial<RunStatus> = {}): RunStatus {
  return {
    run_id: "run-1",
    state: "running",
    active: true,
    terminal_kind: "",
    event_count: 0,
    created_at: "2026-08-17T18:30:00Z",
    ...over,
  };
}

export function sse(event: RunEvent): string {
  return `id: ${event.sequence}\nevent: ${event.kind}\ndata: ${JSON.stringify(event)}\n\n`;
}

export function streamFrom(chunks: string[]): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(enc.encode(chunk));
      controller.close();
    },
  });
}

export function bytesFrom(chunks: Uint8Array[]): ReadableStream<Uint8Array> {
  return new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk);
      controller.close();
    },
  });
}

export function manualStream(): {
  body: ReadableStream<Uint8Array>;
  push: (chunk: string) => void;
  close: () => void;
  error: (err: Error) => void;
} {
  let controller!: ReadableStreamDefaultController<Uint8Array>;
  const body = new ReadableStream<Uint8Array>({
    start(c) {
      controller = c;
    },
  });
  return {
    body,
    push: (chunk) => controller.enqueue(enc.encode(chunk)),
    close: () => controller.close(),
    error: (err) => controller.error(err),
  };
}

export function responseFrom(body: ReadableStream<Uint8Array>): Response {
  return new Response(body, {
    status: 200,
    headers: { "Content-Type": "text/event-stream" },
  });
}

export class ScriptedTransport implements RunTransport {
  readonly calls: Array<{ method: string; path: string; body?: unknown }> = [];
  startStatus: RunStatus = runStatus();
  eventStreams: ReadableStream<Uint8Array>[] = [];
  statuses: RunStatus[] = [];
  cancelImpl: () => RunStatus | Promise<RunStatus> = () =>
    runStatus({ active: false, terminal_kind: "cancelled", state: "cancelled" });
  startError: Error | null = null;

  async request<T>(path: string, body?: unknown, init?: RequestInit): Promise<T> {
    const method = init?.method ?? (body !== undefined ? "POST" : "GET");
    this.calls.push({ method, path, body });
    if (path === "/api/runs" && method !== "DELETE") {
      if (this.startError) throw this.startError;
      return this.startStatus as T;
    }
    if (method === "DELETE") return (await this.cancelImpl()) as T;
    if (/^\/api\/runs\/[^/]+$/.test(path) && method === "GET") {
      const status = this.statuses.shift() ?? this.startStatus;
      return status as T;
    }
    throw new Error(`unexpected ${method} ${path}`);
  }

  async stream(path: string, init?: RequestInit): Promise<Response> {
    this.calls.push({ method: "GET", path, body: init?.method });
    if (init?.signal?.aborted) {
      throw new DOMException("Aborted", "AbortError");
    }
    const body = this.eventStreams.shift();
    if (!body) throw new Error(`no event stream for ${path}`);
    return responseFrom(body);
  }
}

export const started = runEvent({ kind: "started", sequence: 0 });
export const completed = runEvent({
  kind: "completed",
  sequence: 1,
  exit_code: 0,
});
