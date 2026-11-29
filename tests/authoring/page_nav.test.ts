vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { describe, expect, it, vi } from "vitest";
import { pagesFromProfile, renderPageNav } from "../../src/authoring/page_nav.ts";
import { parseAuthoringProfile } from "../../src/authoring/validate.ts";
import { mountStudioShell } from "../../src/shell/studio_shell.ts";
import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import { cloneJson, firstPages, loadMockAuthoringProfile, tinySpec } from "./helpers.ts";

describe("dynamic page navigation", () => {
  it("treats add/reorder as a provider-data change", () => {
    const original = loadMockAuthoringProfile();
    const reordered = cloneJson(original);
    const pages = firstPages(reordered);
    const extra = cloneJson(pages[0]!);
    extra["id"] = "run";
    extra["title"] = "Run";
    (extra["blocks"] as Record<string, unknown>[])[0]!["id"] = "run-block";
    pages.reverse();
    pages.push(extra);

    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountStudioShell(host, { profile: reordered, spec: tinySpec() });
    const ids = [...shell.root.querySelectorAll("[data-page]")].map((el) => el.getAttribute("data-page"));
    expect(ids.slice(0, 3)).toEqual(["solution", "geometry", "run"]);
    expect(ids.at(-1)).toBe("complete");
    expect(shell.root.querySelector("[data-page='geometry']")?.textContent).toContain("Geometry");
    expect(shell.root.querySelector("[data-page='solution']")?.textContent).toContain("Solution");
  });

  it("derives nav from the profile without a WorkflowStepId union", () => {
    const profile = parseAuthoringProfile(loadMockAuthoringProfile());
    const pages = pagesFromProfile(profile);
    expect(pages.map((page) => page.id)).toEqual(["geometry", "solution", "complete"]);
    const host = document.createElement("nav");
    renderPageNav(pages, "geometry", host, () => undefined);
    expect(host.querySelector("[data-page-nav]")).not.toBeNull();
    expect(host.querySelector("[data-page='solution']")).not.toBeNull();
  });

  it("mounts mockapp geometry/solution on the workflow shell", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const ctrl = mountWorkflowShell(
      host,
      {
        engines: [{ app: "mockapp", status: "live", label: "Mock" }],
        engineData: {
          mockapp: {
            catalog: null,
            manifest: null,
            spec: tinySpec(),
            authoringProfile: loadMockAuthoringProfile(),
          },
        },
      },
      { knownWidgetIds: ["file-picker@1"] }
    );
    expect(ctrl.getState().currentStep).toBe("geometry");
    expect(ctrl.root.querySelector("[data-page='geometry']")).not.toBeNull();
    expect(ctrl.root.querySelector("[data-page='solution']")).not.toBeNull();
    ctrl.selectStep("solution");
    expect(ctrl.getState().currentStep).toBe("solution");
    expect(ctrl.root.querySelector("[data-authoring-page='solution']")).not.toBeNull();
  });

  it("renders a provider page named mesh without entering the fixed-step switch", () => {
    const profile = cloneJson(loadMockAuthoringProfile());
    const meshPage = firstPages(profile)[0]!;
    meshPage.id = "mesh";
    meshPage.title = "Provider mesh";
    (meshPage.blocks as Record<string, unknown>[])[0]!.id = "provider-mesh-block";
    const host = document.createElement("div");
    document.body.appendChild(host);
    const ctrl = mountWorkflowShell(host, {
      engines: [{ app: "mockapp", status: "live", label: "Mock" }],
      engineData: {
        mockapp: {
          catalog: null,
          manifest: null,
          spec: tinySpec(),
          authoringProfile: profile,
        },
      },
    }, { knownWidgetIds: ["file-picker@1"] });
    expect(ctrl.getState().currentStep).toBe("mesh");
    expect(ctrl.root.querySelector("[data-authoring-page='mesh']")).not.toBeNull();
    expect(ctrl.root.querySelector("[data-mesh-step]")).toBeNull();
  });
});
