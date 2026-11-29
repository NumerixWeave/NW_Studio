vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { interpretAuthoringProfile } from "../../src/authoring/authoring_runtime.ts";
import { createWidgetRegistry } from "../../src/authoring/widget_registry.ts";
import { mountStudioShell } from "../../src/shell/studio_shell.ts";
import { cloneJson, firstPages, loadMockAuthoringProfile, tinySpec } from "./helpers.ts";

function geometryField(profile: Record<string, unknown>): Record<string, unknown> {
  const pages = firstPages(profile);
  const blocks = pages[0]!["blocks"] as Record<string, unknown>[];
  const fields = blocks[0]!["fields"] as Record<string, unknown>[];
  return fields[0] as Record<string, unknown>;
}

describe("unknown optional and mandatory widgets/blocks", () => {
  it("notices and falls back for an unknown optional widget without mutating", () => {
    const profile = cloneJson(loadMockAuthoringProfile());
    geometryField(profile)["widget"] = { name: "fancy-mesh", major: 3, fallback: "optional" };
    const store = createDocumentStore();
    const before = store.getState().revision;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, {
      profile,
      documentStore: store,
      spec: tinySpec(),
    });
    expect(store.getState().revision).toBe(before);
    expect(shell.fatal()).toBeNull();
    const notice = shell.root.querySelector("[data-authoring-notice='unknown-optional-widget']");
    expect(notice).not.toBeNull();
    expect(notice?.getAttribute("data-widget-id")).toBe("fancy-mesh@3");
    expect(notice?.textContent).toMatch(/fancy-mesh@3/);
    expect(shell.root.querySelector("[data-authoring-field='/mesh/path']")).not.toBeNull();
    expect(shell.root.querySelector("[data-open-complete]")).not.toBeNull();
  });

  it("fails before mutation for an unknown mandatory widget and names id+version", () => {
    const profile = cloneJson(loadMockAuthoringProfile());
    geometryField(profile)["widget"] = { name: "mesh-picker", major: 2, fallback: "mandatory" };
    const store = createDocumentStore();
    const authored = store.getState().authored;
    const before = store.getState().revision;
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, {
      profile,
      documentStore: store,
      spec: tinySpec(),
    });
    expect(shell.fatal()?.code).toBe("incompatible_widget_major");
    expect(shell.fatal()?.widgetId).toBe("mesh-picker@2");
    expect(shell.fatal()?.message).toMatch(/mesh-picker@2/);
    expect(shell.fatal()?.message).toMatch(/major 2/);
    expect(store.getState().revision).toBe(before);
    expect(store.getState().authored).toEqual(authored);
    expect(shell.root.querySelector("[data-authoring-fatal]")).not.toBeNull();
    expect(shell.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(shell.root.querySelector("[data-authoring-page]")).toBeNull();
  });

  it("omits an unknown optional block with a visible notice", () => {
    const profile = cloneJson(loadMockAuthoringProfile());
    const pages = firstPages(profile);
    const blocks = pages[0]!["blocks"] as Record<string, unknown>[];
    blocks.push({
      id: "magic",
      title: "Magic",
      kind: "magic-canvas",
      fallback: "optional",
      fields: [{ pointer: "/magic", label: "Magic" }],
    });
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, { profile, spec: tinySpec() });
    expect(shell.root.querySelector("[data-authoring-notice='unknown-optional-block']")).not.toBeNull();
    expect(shell.root.querySelector("[data-block-id='magic']")).not.toBeNull();
    expect(shell.root.querySelector("[data-authoring-block='magic']")).toBeNull();
    expect(shell.root.querySelector("[data-authoring-block='mesh']")).not.toBeNull();
  });

  it("fails before mutation for an unknown mandatory block", () => {
    const profile = cloneJson(loadMockAuthoringProfile());
    const pages = firstPages(profile);
    const blocks = pages[0]!["blocks"] as Record<string, unknown>[];
    blocks[0]!["kind"] = "proprietary-gl";
    blocks[0]!["fallback"] = "mandatory";
    const result = interpretAuthoringProfile(profile, {
      knownWidgets: createWidgetRegistry(),
    });
    expect(result.ok).toBe(false);
    expect(result.fatal?.message).toMatch(/proprietary-gl/);
    expect(result.pages.every((page) => page.kind === "complete")).toBe(true);
  });
});
