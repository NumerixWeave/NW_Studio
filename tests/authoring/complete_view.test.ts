vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { mountStudioShell } from "../../src/shell/studio_shell.ts";
import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import { loadMockAuthoringProfile, tinySpec } from "./helpers.ts";

describe("complete configuration reachability", () => {
  it("always exposes Complete configuration beside provider pages", () => {
    const store = createDocumentStore();
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, {
      profile: loadMockAuthoringProfile(),
      documentStore: store,
      spec: tinySpec(),
      knownWidgetIds: ["file-picker@1"],
    });
    const complete = shell.root.querySelector("[data-page='complete']");
    expect(complete).not.toBeNull();
    expect(complete?.textContent).toMatch(/Complete configuration/);
    shell.openComplete();
    expect(shell.currentPageId()).toBe("complete");
    expect(shell.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(shell.root.querySelector("[data-expert-editor]")).not.toBeNull();
    expect(shell.getDocument()).toBe(store.getState());
  });

  it("shares DocumentStore between guided pages and the complete editor", () => {
    const store = createDocumentStore();
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, {
      profile: loadMockAuthoringProfile(),
      documentStore: store,
      spec: tinySpec(),
      knownWidgetIds: ["file-picker@1"],
    });
    const input = shell.root.querySelector<HTMLInputElement>("[data-pointer='/mesh/path']");
    expect(input).not.toBeNull();
    input!.value = "mesh.msh";
    input!.dispatchEvent(new Event("input"));
    expect((store.getState().authored as { mesh?: { path?: string } }).mesh?.path).toBe("mesh.msh");
    shell.openComplete();
    expect(shell.getDocument().authored).toEqual(store.getState().authored);
    expect(shell.root.querySelector("[data-complete-editor]")).not.toBeNull();
  });

  it("keeps complete configuration reachable when no guided profile can mount", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, {
      profile: { app_id: "x" },
      spec: tinySpec(),
    });
    expect(shell.fatal()).not.toBeNull();
    expect(shell.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(shell.pages().some((page) => page.kind === "complete" && page.reachable)).toBe(true);
  });

  it("keeps the workflow-shell expert/complete editor reachable without a profile", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const ctrl = mountWorkflowShell(host, {
      engines: [{ app: "mockapp", status: "live", label: "Mock" }],
      engineData: { mockapp: { catalog: null, manifest: null, spec: tinySpec() } },
    });
    expect(ctrl.root.querySelector("[data-expert-toggle]")).not.toBeNull();
    ctrl.setExpertMode(true);
    expect(ctrl.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(ctrl.root.querySelector("[data-expert-editor]")).not.toBeNull();
  });
});
