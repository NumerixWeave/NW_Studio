import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController } from "../../src/platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
} from "../../src/platform/run_store.ts";
import {
  capability,
  completed,
  documentEnvelope,
  manualStream,
  runEvent,
  runStatus,
  ScriptedTransport,
  sse,
  startInput,
  started,
  streamFrom,
} from "./helpers.ts";

const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

afterEach(async () => {
  await getRunController()?.shutdown();
  _resetRunControllerForTest();
});

function controller(transport: ScriptedTransport) {
  return createRunController({
    transport,
    opener: null,
    reconnectDelayMs: 0,
    maxReconnects: 4,
  });
}

describe("mock run success, failure, and cancel", () => {
  it("starts through POST /api/runs and records structured success events", async () => {
    const transport = new ScriptedTransport();
    const log = runEvent({
      kind: "log",
      sequence: 1,
      log: { stream: "stdout", text: "error: this is just a log line" },
    });
    const progress = runEvent({
      kind: "progress",
      sequence: 2,
      progress: { fraction: 0.5, stage: "solve", message: "", step: 250, total_steps: 500 },
    });
    const artifact = runEvent({
      kind: "artifact",
      sequence: 3,
      artifact: {
        name: "results",
        declared: true,
        handle: {
          handle: "artifact:run-1/results/out.vtu",
          kind: "file",
          label: "results",
          media_type: "application/vnd.vtk",
          byte_length: 12,
        },
      },
    });
    const done = runEvent({ kind: "completed", sequence: 4, exit_code: 0 });
    transport.eventStreams = [streamFrom([sse(started), sse(log), sse(progress), sse(artifact), sse(done)])];
    const client = controller(transport);
    const result = await client.start(startInput());
    expect(result).toEqual({ ok: true, runId: "run-1" });
    expect(transport.calls[0]).toMatchObject({ method: "POST", path: "/api/runs" });
    expect(transport.calls[0]?.body).toMatchObject({
      app_id: "mockapp",
      document: documentEnvelope(),
    });
    expect(JSON.stringify(transport.calls)).not.toContain("/api/run\"");
    const snapshot = client.store.getState();
    expect(snapshot.phase).toBe("completed");
    expect(snapshot.logs[0]?.text).toContain("error: this is just a log line");
    expect(snapshot.artifacts[0]).toMatchObject({ name: "results", localPath: null });
    expect(snapshot.progress?.fraction).toBe(0.5);
  });

  it("records a failed terminal event without parsing stdout", async () => {
    const transport = new ScriptedTransport();
    const failed = runEvent({
      kind: "failed",
      sequence: 1,
      error: {
        code: "run_failed",
        message: "provider process exited 2",
        pointer: "",
        producer_version: { major: 1, minor: 0, patch: 0 },
        recovery_hints: [],
      },
      exit_code: 2,
    });
    transport.eventStreams = [streamFrom([sse(started), sse(failed)])];
    const client = controller(transport);
    await client.start(startInput());
    expect(client.store.getState().phase).toBe("failed");
    expect(client.store.getState().exitCode).toBe(2);
  });

  it("gates on evaluation and missing run capability", async () => {
    const transport = new ScriptedTransport();
    const client = controller(transport);
    const gated = await client.start(
      startInput({ evaluation: { valid: false }, capabilities: [capability("run.execute")] })
    );
    expect(gated.ok).toBe(false);
    if (!gated.ok) expect(gated.reason).toBe("gated");
    expect(transport.calls).toEqual([]);
    const missing = await client.start(startInput({ capabilities: [] }));
    expect(missing.ok).toBe(false);
    expect(client.store.getState().phase).toBe("gated");
  });

  it("does not label a still-running process as cancelled when DELETE fails", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    transport.cancelImpl = () => {
      throw new Error("cancel rejected");
    };
    const client = controller(transport);
    const running = client.start(startInput());
    stream.push(sse(started));
    await tick();
    await client.cancel();
    expect(client.store.getState().phase).toBe("running");
    expect(client.store.getState().cancelError).toContain("cancel rejected");
    stream.push(sse(completed));
    stream.close();
    await running;
    expect(client.store.getState().phase).toBe("completed");
  });

  it("cancels through DELETE /api/runs/{id} with the active run id", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    const client = controller(transport);
    const running = client.start(startInput());
    stream.push(sse(started));
    await tick();
    await client.cancel();
    const deletes = transport.calls.filter((call) => call.method === "DELETE");
    expect(deletes).toEqual([{ method: "DELETE", path: "/api/runs/run-1", body: undefined }]);
    stream.push(sse(runEvent({ kind: "cancelled", sequence: 1, reason: "user" })));
    stream.close();
    await running;
    expect(client.store.getState().phase).toBe("cancelled");
    await client.cancel();
    expect(transport.calls.filter((call) => call.method === "DELETE")).toHaveLength(1);
  });

  it("waits for the cancelled terminal event after DELETE succeeds", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    transport.cancelImpl = () => runStatus({ active: true, terminal_kind: "", state: "running" });
    const client = controller(transport);
    const running = client.start(startInput());
    stream.push(sse(started));
    await tick();
    await client.cancel();
    expect(client.store.getState().phase).toBe("running");
    expect(client.store.getState().cancelRequested).toBe(true);
    stream.push(
      sse(runEvent({ kind: "cancelled", sequence: 1, reason: "user" }))
    );
    stream.close();
    await running;
    expect(client.store.getState().phase).toBe("cancelled");
  });
});

describe("disconnect and restart", () => {
  it("reconnects with after=lastSequence and does not mark keep-alive runs cancelled", async () => {
    const transport = new ScriptedTransport();
    const first = [sse(started), sse(runEvent({ kind: "log", sequence: 1, log: { stream: "stdout", text: "a" } }))];
    const rest = [
      sse(
        runEvent({
          kind: "progress",
          sequence: 2,
          progress: { fraction: 1, stage: "done", message: "", step: 1, total_steps: 1 },
        })
      ),
      sse(runEvent({ kind: "completed", sequence: 3, exit_code: 0 })),
    ];
    transport.eventStreams = [streamFrom(first), streamFrom(rest)];
    transport.statuses = [runStatus({ active: true, event_count: 2 })];
    const client = controller(transport);
    await client.start(startInput());
    const snapshot = client.store.getState();
    expect(snapshot.phase).toBe("completed");
    const eventCalls = transport.calls.filter((call) => call.path.includes("/events"));
    expect(eventCalls[0]?.path).toContain("after=-1");
    expect(eventCalls[1]?.path).toContain("after=1");
    expect(snapshot.phase).not.toBe("cancelled");
  });

  it("surfaces service cancel-on-disconnect from status, not client guesswork", async () => {
    const transport = new ScriptedTransport();
    transport.eventStreams = [streamFrom([sse(started)])];
    transport.statuses = [
      runStatus({
        active: false,
        terminal_kind: "cancelled",
        state: "cancelled",
      }),
    ];
    const client = controller(transport);
    await client.start(startInput());
    expect(client.store.getState().phase).toBe("cancelled");
  });

  it("marks disconnect without cancelling when the run is still active and reconnects are exhausted", async () => {
    const transport = new ScriptedTransport();
    transport.eventStreams = [];
    transport.startStatus = runStatus({ active: true });
    transport.statuses = Array.from({ length: 8 }, () => runStatus({ active: true }));
    const client = createRunController({
      transport,
      opener: null,
      reconnectDelayMs: 0,
      maxReconnects: 0,
    });
    transport.eventStreams = [streamFrom([sse(started)])];
    await client.start(startInput());
    expect(client.store.getState().phase).toBe("disconnected");
    expect(client.store.getState().phase).not.toBe("cancelled");
  });
});
