import { afterEach, describe, expect, it } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { applyWidgetPatches } from "../../src/authoring/authoring_runtime.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "../widgets/helpers.ts";
import {
  _resetResourceControllerForTest,
  bindResourceController,
  createResourceController,
  providerHasResourceCapabilities,
} from "../../src/platform/resource_controller.ts";
import { capability, operation } from "./helpers.ts";

afterEach(() => {
  _resetResourceControllerForTest();
  document.body.replaceChildren();
});

describe("providers without resource capabilities", () => {
  it("remain usable for document authoring when no inspect operations exist", async () => {
    const dialogOpens: number[] = [];
    const controller = createResourceController({
      transport: {
        async request() {
          throw new Error("operations must not be invoked");
        },
      },
      dialog: {
        async open() {
          dialogOpens.push(1);
          return "/tmp/should-not-open.inp";
        },
      },
    });
    bindResourceController(controller);
    controller.bindProvider({
      appId: "notesapp",
      operations: [
        operation("analysis.flowtrace.preview", { title: "Preview flow", slow: true }),
      ],
      capabilities: [
        capability("document.parse"),
        capability("document.evaluate"),
        capability("document.render"),
      ],
    });

    expect(providerHasResourceCapabilities(controller.store.getState().operations, controller.store.getState().capabilities)).toBe(false);
    const picked = await controller.pickAndInspect();
    expect(picked.ok).toBe(false);
    if (!picked.ok) expect(picked.reason).toBe("no-resource-capability");
    expect(dialogOpens).toEqual([]);

    const store = createDocumentStore();
    store.dispatch({
      type: "replace",
      document: { ...store.getState(), authored: { title: "note", source: "" } },
    });
    const host = mountHost();
    const handle = createWidgetRegistry().mount(
      host,
      widgetArgs({
        ref: ref("resource-picker", 1),
        value: "",
        pointer: "/source",
        onPatch: (ops) => applyWidgetPatches(store, ops),
      })
    );
    const input = host.querySelector<HTMLInputElement>("input")!;
    const browse = host.querySelector<HTMLButtonElement>("[data-action='browse-resource']")!;
    expect(browse.disabled).toBe(true);
    expect(host.querySelector("[data-resource-unavailable]")).not.toBeNull();
    input.value = "manual-handle";
    input.dispatchEvent(new Event("change"));
    expect((store.getState().authored as { source: string }).source).toBe("manual-handle");
    handle.destroy();
  });
});
