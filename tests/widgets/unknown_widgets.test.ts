import { afterEach, describe, expect, it } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import {
  applyWidgetPatches,
  createAuthoringRuntime,
  interpretAuthoringProfile,
} from "../../src/authoring/authoring_runtime.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

function profileWithWidget(widget: unknown): Record<string, unknown> {
  return {
    app_id: "optics",
    profile_version: { major: 1, minor: 0, patch: 0 },
    widget_vocabulary_version: { major: 1, minor: 0, patch: 0 },
    document_schema: {
      schema_id: "https://numerixweave.invalid/schemas/optics/case",
      version: { major: 1, minor: 0, patch: 0 },
      revision: "r1",
    },
    views: [
      {
        id: "setup",
        title: "Setup",
        pages: [
          {
            id: "beam",
            title: "Beam",
            blocks: [
              {
                id: "source",
                title: "Source",
                fields: [
                  {
                    pointer: "/beam/wavelength",
                    label: "Wavelength",
                    widget,
                  },
                ],
              },
            ],
          },
        ],
      },
    ],
  };
}

describe("unknown optional and mandatory widgets", () => {
  it("falls back to the complete schema editor for an unknown optional widget", () => {
    const store = createDocumentStore();
    const before = store.getState().revision;
    const authored = store.getState().authored;
    const registry = createWidgetRegistry();
    const host = mountHost();
    const handle = registry.mount(
      host,
      widgetArgs({
        ref: ref("fancy-mesh", 3, "optional"),
        schema: { type: "string", title: "Wavelength" },
        value: "532nm",
        pointer: "/beam/wavelength",
        onPatch: (ops) => applyWidgetPatches(store, ops),
      })
    );
    expect(store.getState().revision).toBe(before);
    expect(store.getState().authored).toEqual(authored);
    expect(host.querySelector("[data-widget-fallback='schema-editor']")).not.toBeNull();
    expect(host.querySelector("[data-widget-diagnostic]")?.textContent).toMatch(/fancy-mesh@3/);
    expect(host.querySelector("[data-widget-id='fancy-mesh@3']")).not.toBeNull();
    const input = host.querySelector<HTMLInputElement>("input");
    expect(input).not.toBeNull();
    input!.value = "1064nm";
    input!.dispatchEvent(new Event("input"));
    expect(store.getState().revision).toBeGreaterThan(before);
    handle.destroy();
  });

  it("fails before mutation for an unknown mandatory widget and names id+version", () => {
    const store = createDocumentStore();
    const before = store.getState().revision;
    const authored = store.getState().authored;
    const result = interpretAuthoringProfile(profileWithWidget({ name: "mesh-picker", major: 2, fallback: "mandatory" }), {
      knownWidgets: createWidgetRegistry(),
      document: store.getState().authored,
    });
    expect(result.ok).toBe(false);
    expect(result.fatal?.code).toBe("incompatible_widget_major");
    expect(result.fatal?.widgetId).toBe("mesh-picker@2");
    expect(result.fatal?.message).toMatch(/mesh-picker@2/);
    expect(result.fatal?.message).toMatch(/major 2/);
    expect(result.pages.every((page) => page.kind === "complete")).toBe(true);

    const host = mountHost();
    const runtime = createAuthoringRuntime({
      store,
      profile: profileWithWidget({ name: "mesh-picker", major: 2, fallback: "mandatory" }),
      knownWidgets: createWidgetRegistry(),
    });
    runtime.render(host);
    expect(store.getState().revision).toBe(before);
    expect(store.getState().authored).toEqual(authored);
    expect(host.querySelector("[data-authoring-page]")).toBeNull();
  });

  it("keeps document revision unchanged until the fallback editor is edited", () => {
    const store = createDocumentStore();
    const host = mountHost();
    const runtime = createAuthoringRuntime({
      store,
      profile: profileWithWidget({ name: "mystery-gl", major: 1, fallback: "optional" }),
      knownWidgets: createWidgetRegistry(),
    });
    const before = store.getState().revision;
    runtime.render(host);
    expect(runtime.result.ok).toBe(true);
    expect(runtime.result.notices.some((notice) => notice.widgetId === "mystery-gl@1")).toBe(true);
    expect(host.querySelector("[data-widget-fallback='schema-editor']")).not.toBeNull();
    expect(store.getState().revision).toBe(before);
  });
});
