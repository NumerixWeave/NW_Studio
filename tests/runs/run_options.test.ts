import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController } from "../../src/platform/run_client.ts";
import {
  createRunOptionsController,
  installRunOptions,
  type RunOptionsDescriptor,
} from "../../src/platform/run_options.ts";
import { _resetRunControllerForTest, getRunController } from "../../src/platform/run_store.ts";
import { ApiRequestError } from "../../src/tauri.ts";
import { mountRunOptionsForm } from "../../src/workflows/run_options_form.ts";
import { completed, ScriptedTransport, sse, started, startInput, streamFrom, version } from "./helpers.ts";

const DESCRIPTOR: RunOptionsDescriptor = {
  app_id: "mockapp",
  supported: true,
  options_schema: {
    type: "object",
    title: "RunOptions",
    additionalProperties: false,
    properties: {
      backend: { anyOf: [{ enum: ["cpu", "cuda"], type: "string" }, { type: "null" }], default: null },
      processes: { type: "integer", minimum: 1, maximum: 64, default: 1 },
      launcher: { anyOf: [{ enum: ["none", "loopback", "torchrun"], type: "string" }, { type: "null" }], default: null },
      devices: { anyOf: [{ type: "array", items: { type: "integer" } }, { type: "null" }], default: null },
    },
  },
  defaults: { backend: null, processes: 1, launcher: null, devices: null },
  backends: [{ value: "cpu" }, { value: "cuda", maturity: "experimental" }],
  launchers: [
    { value: "none", max_processes: 1 },
    { value: "loopback", max_processes: 8 },
    { value: "torchrun", available: false, unavailable_reason: "PyTorch is not installed" },
  ],
  machine: { cpu_count: 8, gpu_count: 1 },
};

async function ready(descriptor: RunOptionsDescriptor = DESCRIPTOR) {
  const request = vi.fn(async () => descriptor);
  const controller = createRunOptionsController({
    request: request as unknown as <T>(path: string) => Promise<T>,
    protocol: () => version({ minor: 1 }),
  });
  await controller.load("mockapp");
  const host = document.createElement("div");
  document.body.appendChild(host);
  mountRunOptionsForm(host, controller, "test-");
  const field = <T extends HTMLElement>(pointer: string): T => host.querySelector<T>(`[data-pointer='${pointer}']`)!;
  const select = (pointer: string, value: string): void => {
    const control = field<HTMLSelectElement>(pointer);
    control.value = JSON.stringify(value);
    control.dispatchEvent(new Event("change"));
  };
  return { controller, request, host, field, select };
}

afterEach(async () => {
  await getRunController()?.shutdown();
  _resetRunControllerForTest();
  installRunOptions(null);
  document.body.replaceChildren();
});

describe("run options and the service version", () => {
  it("asks an older service for nothing and sends it nothing", async () => {
    const request = vi.fn();
    const controller = createRunOptionsController({ request, protocol: () => version() });
    await controller.load("mockapp");
    controller.setValues({ processes: 2 });
    expect(request).not.toHaveBeenCalled();
    expect(controller.getState().status).toBe("unsupported");
    expect(controller.getState().message).toContain("TI_BACKEND");
    expect(await controller.forRequest("mockapp")).toBeUndefined();
  });

  it.each([404, 405])("treats a missing route (%i) as no options", async (status) => {
    const controller = createRunOptionsController({
      request: () => Promise.reject(new ApiRequestError({ status, message: "missing", body: null })),
      protocol: () => version({ minor: 1 }),
    });
    await controller.load("mockapp");
    expect(controller.getState().status).toBe("unsupported");
  });

  it("shows why an application has no options, and lets a failed read be repeated", async () => {
    const none = await ready({ app_id: "mockapp", supported: false, unsupported_reason: "One process only." });
    expect(none.host.textContent).toContain("One process only.");
    let fail = true;
    const controller = createRunOptionsController({
      request: (async () => {
        if (fail) throw new Error("probe timed out");
        return DESCRIPTOR;
      }) as <T>() => Promise<T>,
      protocol: () => version({ minor: 1 }),
    });
    await controller.load("mockapp");
    const host = document.createElement("div");
    mountRunOptionsForm(host, controller, "test-");
    expect(host.textContent).toContain("probe timed out");
    fail = false;
    host.querySelector<HTMLButtonElement>("[data-run-options-refresh]")!.click();
    await vi.waitFor(() => expect(controller.getState().status).toBe("ready"));
  });

  it("ignores the answer for an application the user has left", async () => {
    const answers: Array<(value: RunOptionsDescriptor) => void> = [];
    const controller = createRunOptionsController({
      request: (() => new Promise((resolve) => answers.push(resolve as never))) as <T>() => Promise<T>,
      protocol: () => version({ minor: 1 }),
    });
    const first = controller.load("a");
    const second = controller.load("b");
    answers[1]!({ ...DESCRIPTOR, app_id: "b" });
    answers[0]!({ ...DESCRIPTOR, app_id: "a" });
    await Promise.all([first, second]);
    expect(controller.getState().descriptor?.app_id).toBe("b");
  });
});

describe("run options form", () => {
  it("offers what the machine has and explains the rest", async () => {
    const view = await ready();
    expect(view.host.textContent).toContain("1 GPU, 8 CPU cores");
    const launcher = Array.from(view.field<HTMLSelectElement>("/launcher").options);
    const torchrun = launcher.find((option) => option.value === '"torchrun"')!;
    expect(torchrun.disabled).toBe(true);
    expect(torchrun.textContent).toContain("PyTorch is not installed");
    const backend = Array.from(view.field<HTMLSelectElement>("/backend").options).map((option) => option.textContent);
    expect(backend).toContain("cuda (experimental)");
    expect(view.field<HTMLInputElement>("/processes").max).toBe("8");
    expect(view.field("/devices")).toBeNull();
    view.select("/backend", "cuda");
    expect(view.field("/devices")).not.toBeNull();
  });

  it("keeps the control while a number is typed", async () => {
    const view = await ready();
    const processes = view.field<HTMLInputElement>("/processes");
    processes.value = "4";
    processes.dispatchEvent(new Event("input"));
    expect(view.field("/processes")).toBe(processes);
    expect(await view.controller.forRequest("mockapp")).toEqual({ processes: 4 });
  });

  it("sends only what differs from the defaults, and only to its application", async () => {
    const view = await ready();
    expect(await view.controller.forRequest("mockapp")).toBeUndefined();
    view.controller.setValues({ processes: 1, backend: null });
    expect(await view.controller.forRequest("mockapp")).toBeUndefined();
    view.controller.setValues({ processes: 2, launcher: "loopback" });
    expect(await view.controller.forRequest("mockapp")).toEqual({ processes: 2, launcher: "loopback" });
    expect(await view.controller.forRequest("other")).toBeUndefined();
    await view.controller.load("mockapp", true);
    expect(view.request).toHaveBeenLastCalledWith("/api/apps/mockapp/run-options?refresh=true");
    expect(await view.controller.forRequest("mockapp")).toEqual({ processes: 2, launcher: "loopback" });
  });
});

describe("options that the user chose", () => {
  const start = async (answers: Array<() => Promise<RunOptionsDescriptor>>) => {
    const controller = createRunOptionsController({
      request: (() => answers.shift()!()) as <T>() => Promise<T>,
      protocol: () => version({ minor: 1 }),
    });
    await controller.load("mockapp");
    controller.setValues({ backend: "cuda" });
    return controller;
  };

  it("are sent while the machine is checked again, and after that check failed", async () => {
    const controller = await start([async () => DESCRIPTOR, () => Promise.reject(new Error("timed out"))]);
    const refresh = controller.load("mockapp", true);
    expect(controller.getState().status).toBe("loading");
    expect(await controller.forRequest("mockapp")).toEqual({ backend: "cuda" });
    await refresh;
    expect(controller.getState().status).toBe("failed");
    expect(await controller.forRequest("mockapp")).toEqual({ backend: "cuda" });
  });

  it("wait for the first answer, and stop the start when there is none", async () => {
    let answer: (value: RunOptionsDescriptor) => void = () => undefined;
    const controller = await start([
      async () => DESCRIPTOR,
      () => new Promise((resolve) => (answer = resolve)),
      () => Promise.reject(new Error("timed out")),
    ]);
    void controller.load("mockapp");
    const options = controller.forRequest("mockapp");
    answer(DESCRIPTOR);
    expect(await options).toEqual({ backend: "cuda" });
    await controller.load("mockapp");
    await expect(controller.forRequest("mockapp")).rejects.toThrow("timed out");
  });

  it("lose the GPUs when the backend is no longer cuda", async () => {
    const view = await ready();
    view.controller.setValues({ backend: "cuda", devices: [0] });
    view.select("/backend", "cpu");
    expect(await view.controller.forRequest("mockapp")).toEqual({ backend: "cpu" });
  });

  it("show a refusal only for their application and only until they are changed", async () => {
    const view = await ready();
    const finding = { code: "x", message: "too many", pointer: "/processes", severity: "error", source: "provider" } as never;
    view.controller.setDiagnostics("other", [finding]);
    expect(view.controller.getState().diagnostics).toEqual([]);
    view.controller.setDiagnostics("mockapp", [finding]);
    const processes = view.field<HTMLInputElement>("/processes");
    expect(processes.getAttribute("aria-invalid")).toBe("true");
    processes.value = "1";
    processes.dispatchEvent(new Event("input"));
    expect(view.field("/processes")).toBe(processes);
    expect(processes.getAttribute("aria-invalid")).not.toBe("true");
    expect(view.host.textContent).not.toContain("too many");
  });
});

describe("starting with run options", () => {
  it("adds the options to the request and leaves the key out without them", async () => {
    const transport = new ScriptedTransport();
    transport.eventStreams = [streamFrom([sse(started), sse(completed)]), streamFrom([sse(started), sse(completed)])];
    const client = createRunController({ transport, opener: null, reconnectDelayMs: 0 });
    await client.start(startInput({ options: { processes: 2 } }));
    await client.start(startInput());
    const bodies = transport.calls.filter((call) => call.path === "/api/runs").map((call) => call.body as object);
    expect(bodies[0]).toMatchObject({ options: { processes: 2 } });
    expect(bodies[1]).not.toHaveProperty("options");
  });

  it("puts a refusal at the option it is about and lists the document's part", async () => {
    const view = await ready();
    installRunOptions(view.controller);
    const transport = new ScriptedTransport();
    transport.startError = new ApiRequestError({
      status: 422,
      message: "API 422 at /api/runs",
      body: {
        message: "2 processes need a decomposition",
        details: {
          diagnostics: [
            { code: "run_refused", message: "needs a decomposition", pointer: "/processes", severity: "error", source: "provider", scope: "run_options" },
            { code: "run_refused", message: "is none", pointer: "/parallel/decomposition", severity: "error", source: "provider", scope: "document" },
          ],
        },
      },
    });
    const client = createRunController({ transport, opener: null });
    const result = await client.start(startInput({ options: { processes: 2 } }));
    expect(result).toMatchObject({ message: "2 processes need a decomposition" });
    const processes = view.field<HTMLInputElement>("/processes");
    expect(processes.getAttribute("aria-invalid")).toBe("true");
    expect(processes.closest(".nw-field")!.textContent).toContain("needs a decomposition");
    expect(client.store.getState().diagnostics.map((item) => item.pointer)).toEqual(["/processes", "/parallel/decomposition"]);
  });
});
