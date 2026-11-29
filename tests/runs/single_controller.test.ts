import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController } from "../../src/platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
} from "../../src/platform/run_store.ts";
import { createRunTab } from "../../src/workflows/inspector/run_tab.ts";
import { mountRunPanel } from "../../src/widgets/builtin/run_panel.ts";
import { fieldState, profile } from "../widgets/helpers.ts";
import { manualStream, sse, started, ScriptedTransport, startInput } from "./helpers.ts";
import type { WidgetMountContext } from "../../src/widgets/widget_contract.ts";

function lifecycle(): WidgetMountContext["lifecycle"] {
  return {
    addListener(target, type, handler, options) {
      target.addEventListener(type, handler, options);
    },
    onDestroy() {},
  };
}

afterEach(async () => {
  await getRunController()?.shutdown();
  _resetRunControllerForTest();
  document.body.replaceChildren();
});

describe("single run controller", () => {
  it("binds the inspector and run-panel widgets to one store", () => {
    const controller = createRunController({
      opener: null,
      transport: {
        request: async () => {
          throw new Error("unused");
        },
        stream: async () => {
          throw new Error("unused");
        },
      },
    });
    const host = document.createElement("div");
    document.body.appendChild(host);
    const inspectorHost = document.createElement("div");
    host.appendChild(inspectorHost);
    const widgetHost = document.createElement("div");
    host.appendChild(widgetHost);
    const tab = createRunTab({ onState: () => undefined });
    tab.tab.mount(inspectorHost);
    const context: WidgetMountContext = {
      schema: true,
      profile: profile("Run"),
      value: {},
      field: fieldState("/run"),
      onPatch: () => undefined,
      lifecycle: lifecycle(),
    };
    mountRunPanel(widgetHost, context);
    expect(inspectorHost.querySelectorAll("[data-run-output]")).toHaveLength(1);
    expect(widgetHost.querySelectorAll("[data-run-action='run']")).toHaveLength(1);
    expect(getRunController()?.store).toBe(controller.store);
    controller.store.replace({
      ...controller.store.getState(),
      phase: "running",
      runId: "run-1",
    });
    expect(inspectorHost.querySelector("[data-run-phase]")?.getAttribute("data-phase")).toBe(
      "running"
    );
    expect(widgetHost.querySelector("[data-run-status]")?.textContent).toBe("Running");
    expect(inspectorHost.querySelector<HTMLButtonElement>("[data-run-cancel]")?.disabled).toBe(
      false
    );
  });

  it("routes the workflow shell's RunPane cancel through the same controller", async () => {
    const transport = new ScriptedTransport();
    const stream = manualStream();
    transport.eventStreams = [stream.body];
    const controller = createRunController({ transport, opener: null, reconnectDelayMs: 0 });
    const states: string[] = [];
    const tab = createRunTab({ onState: (state) => states.push(state) });
    tab.tab.mount(document.createElement("div"));
    const pane = tab.getPane()!;
    const running = controller.start(startInput());
    stream.push(sse(started));
    await vi.waitFor(() => expect(pane.isRunning()).toBe(true));
    await pane.cancel();
    expect(transport.calls.filter((call) => call.method === "DELETE")).toEqual([
      { method: "DELETE", path: "/api/runs/run-1", body: undefined },
    ]);
    stream.close();
    await running;
    expect(pane.isRunning()).toBe(false);
    expect(states.at(-1)).toBe("cancelled");
  });
});
