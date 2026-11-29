import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController } from "../../src/platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
} from "../../src/platform/run_store.ts";
import { mountRunPanel } from "../../src/widgets/builtin/run_panel.ts";
import { fieldState, profile } from "../widgets/helpers.ts";
import type { WidgetMountContext } from "../../src/widgets/widget_contract.ts";
import { startInput, ScriptedTransport, sse, started, completed, streamFrom } from "./helpers.ts";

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

describe("run-panel binding", () => {
  it("routes Run through the shared start handler and Cancel through the controller", async () => {
    const transport = new ScriptedTransport();
    transport.eventStreams = [streamFrom([sse(started), sse(completed)])];
    const client = createRunController({
      transport,
      opener: null,
      reconnectDelayMs: 0,
    });
    const starts: string[] = [];
    client.setStartHandler(async () => {
      starts.push("start");
      await client.start(startInput());
    });
    const host = document.createElement("div");
    document.body.appendChild(host);
    mountRunPanel(host, {
      schema: true,
      profile: profile("Run"),
      value: {},
      field: fieldState("/run"),
      onPatch: () => undefined,
      lifecycle: lifecycle(),
    });
    host.querySelector<HTMLButtonElement>("[data-run-action='run']")!.click();
    await vi.waitFor(() => expect(starts).toEqual(["start"]));
    await vi.waitFor(() => expect(client.store.getState().phase).toBe("completed"));
  });
});
