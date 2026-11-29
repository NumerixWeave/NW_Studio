vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { createWorkflowState } from "../../src/authoring/workflow_state.ts";
import { renderWorkflowPicker } from "../../src/authoring/workflow_picker.ts";
import { mountStudioShell } from "../../src/shell/studio_shell.ts";
import { tinySpec } from "../authoring/helpers.ts";
import { tinyProfile } from "./helpers.ts";

describe("no-workflow provider", () => {
  it("still mounts the complete editor when the provider omits workflows", () => {
    const workflows = createWorkflowState([]);
    expect(workflows.list()).toEqual([]);
    expect(workflows.selected()).toBeNull();
    expect(workflows.ownedFields(tinyProfile()).some((field) => field.pointer === "/mode")).toBe(
      true
    );

    const host = document.createElement("div");
    document.body.appendChild(host);
    let opened = false;
    renderWorkflowPicker([], host, {
      workflows,
      onOpenComplete: () => {
        opened = true;
      },
    });
    expect(host.querySelector("[data-no-workflow-provider]")).not.toBeNull();
    expect(host.querySelector("[data-workflow-card]")).toBeNull();
    host.querySelector<HTMLButtonElement>("[data-open-complete]")?.click();
    expect(opened).toBe(true);

    const shellHost = document.createElement("div");
    document.body.appendChild(shellHost);
    const store = createDocumentStore();
    const shell = mountStudioShell(shellHost, {
      profile: tinyProfile(),
      documentStore: store,
      spec: tinySpec(),
    });
    expect(shell.pages().some((page) => page.kind === "complete" && page.reachable)).toBe(true);
    shell.openComplete();
    expect(shell.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(shell.getDocument()).toBe(store.getState());
  });
});
