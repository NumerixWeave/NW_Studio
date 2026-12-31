import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController } from "../../src/platform/run_client.ts";
import { _resetRunControllerForTest, getRunController } from "../../src/platform/run_store.ts";
import { ApiRequestError } from "../../src/tauri.ts";
import { mountRunPanel } from "../../src/widgets/builtin/run_panel.ts";
import { createRunTab } from "../../src/workflows/inspector/run_tab.ts";
import { fieldState, profile } from "../widgets/helpers.ts";
import { completed, manualStream, runEvent, runStatus, ScriptedTransport, sse, started, startInput, streamFrom } from "./helpers.ts";

const result = runEvent({
  kind: "artifact",
  sequence: 1,
  artifact: {
    name: "results",
    declared: true,
    handle: { handle: "artifact:run-1/results/out.vtu", kind: "file", label: "results", media_type: "", byte_length: 12 },
  },
});

afterEach(async () => {
  await getRunController()?.shutdown();
  _resetRunControllerForTest();
  document.body.replaceChildren();
});

describe("run feedback", () => {
  it("starts one run per click, also when the page has a run action", () => {
    const client = createRunController({ transport: new ScriptedTransport(), opener: null });
    const start = vi.fn();
    const onAction = vi.fn();
    client.setStartHandler(start);
    const host = document.createElement("div");
    mountRunPanel(host, {
      schema: true,
      profile: profile("Run"),
      value: {},
      field: fieldState("/run"),
      onPatch: () => undefined,
      onAction,
      lifecycle: {
        addListener: (target, type, handler, options) => target.addEventListener(type, handler, options),
        onDestroy: () => undefined,
      },
    });
    host.querySelector<HTMLButtonElement>("[data-run-action='run']")!.click();
    expect(start.mock.calls.length + onAction.mock.calls.length).toBe(1);
  });

  it("refuses a second start while the first is still being accepted", async () => {
    const transport = new ScriptedTransport();
    let accept: () => void = () => undefined;
    const pending = new Promise<void>((resolve) => {
      accept = resolve;
    });
    const request = transport.request.bind(transport);
    transport.request = async <T>(path: string, body?: unknown, init?: RequestInit): Promise<T> => {
      if (path === "/api/runs") await pending;
      return request<T>(path, body, init);
    };
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    const client = createRunController({ transport, opener: null, reconnectDelayMs: 0 });
    const first = client.start(startInput());
    expect(await client.start(startInput())).toMatchObject({ ok: false, reason: "busy" });
    accept();
    stream.push(sse(started));
    stream.push(sse(completed));
    stream.close();
    expect(await first).toEqual({ ok: true, runId: "run-1" });
  });

  it("shows the reason the service gives for a refused start", async () => {
    const transport = new ScriptedTransport();
    transport.startError = new ApiRequestError({
      status: 422,
      message: "API 422 at /api/runs",
      body: { message: "the run was refused", details: { reason: "mesh.file does not exist" } },
    });
    const client = createRunController({ transport, opener: null });
    expect(await client.start(startInput())).toMatchObject({
      reason: "start-failed",
      message: "the run was refused: mesh.file does not exist",
    });
  });

  it("opens results once the run has completed and says when that fails", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    transport.startStatus = runStatus();
    const client = createRunController({ transport, opener: null, reconnectDelayMs: 0 });
    const host = document.createElement("div");
    createRunTab({ onState: () => undefined }).tab.mount(host);
    const run = client.start(startInput());
    stream.push(sse(started));
    stream.push(sse(result));
    const open = (): HTMLButtonElement => host.querySelector<HTMLButtonElement>("[data-run-artifact-open]")!;
    await vi.waitFor(() => expect(open()).not.toBeNull());
    expect(open().disabled).toBe(true);
    stream.push(sse({ ...completed, sequence: 2 }));
    stream.close();
    await run;
    expect(open().disabled).toBe(false);
    open().click();
    await vi.waitFor(() => expect(host.textContent).toContain("stale or unavailable"));
  });

  it.each([
    ["error", "The results may be complete"],
    ["warning", "Failed"],
  ] as const)("says when only the reporting reached its limit (%s)", async (severity, text) => {
    const transport = new ScriptedTransport();
    transport.eventStreams = [
      streamFrom([
        sse(started),
        sse(runEvent({
          kind: "diagnostic",
          sequence: 1,
          diagnostic: { code: "run_event_limit_reached", severity, message: "limit", source: "service", pointer: "" },
        })),
        sse(runEvent({ 
          kind: "failed",
          sequence: 2,
          error: { code: "run_failed", message: "stopped", pointer: "", producer_version: { major: 1, minor: 0, patch: 0 }, recovery_hints: [] },
        })),
      ]),
    ];
    const client = createRunController({ transport, opener: null, reconnectDelayMs: 0 });
    const host = document.createElement("div");
    createRunTab({ onState: () => undefined }).tab.mount(host);
    await client.start(startInput());
    expect(client.store.getState()).toMatchObject({ phase: "failed" });
    expect(host.querySelector("[data-phase]")!.textContent).toContain(text);
  });

  it("follows a run again after the window was loaded again", async () => {
    const before = new ScriptedTransport();
    const first = manualStream();
    before.eventStreams = [first.body];
    const client = createRunController({ transport: before, opener: null, reconnectDelayMs: 0 });
    void client.start(startInput());
    first.push(sse(started));
    await vi.waitFor(() => expect(client.isActive()).toBe(true));
    _resetRunControllerForTest();

    const after = new ScriptedTransport();
    after.eventStreams = [streamFrom([sse(started), sse(completed)])];
    const next = createRunController({ transport: after, opener: null, reconnectDelayMs: 0 });
    await next.resume();
    expect(next.store.getState()).toMatchObject({ phase: "completed", runId: "run-1" });
    expect(after.calls.some((call) => call.path === "/api/runs")).toBe(false);
    const calls = after.calls.length;
    await next.resume();
    expect(after.calls).toHaveLength(calls);
  });

  it("ends a run that the restarted service does not know", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    const client = createRunController({ transport, opener: null, reconnectDelayMs: 0, maxReconnects: 0 });
    const run = client.start(startInput());
    stream.push(sse(started));
    await vi.waitFor(() => expect(client.isActive()).toBe(true));
    transport.request = () => Promise.reject(new ApiRequestError({ status: 404, message: "unknown run", body: null }));
    await client.resume();
    stream.close();
    await run;
    expect(client.isActive()).toBe(false);
    expect(client.store.getState()).toMatchObject({ phase: "failed" });
  });
});
