import { describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { mountWorkflowShell, type WorkflowShellData } from "../src/workflows/workflow_shell.ts";

const DATA: WorkflowShellData = {
  engines: [{ app: "tifem", status: "live", label: "TiFEM" }],
  engineData: { tifem: { catalog: null, manifest: null, spec: null } },
};

describe("workflow shell geometry", () => {
  it("exposes stable rail, work area, inspector, and collapse semantics", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountWorkflowShell(host, DATA);

    expect(shell.root.getAttribute("data-inspector-collapsed")).toBe("false");
    expect(shell.root.querySelector("[data-shell-stepper]")).not.toBeNull();
    expect(shell.root.querySelector("[data-shell-step]")).not.toBeNull();
    expect(shell.root.querySelector("[data-shell-inspector]")).not.toBeNull();
    expect(shell.root.querySelector(".nw-skip-link")?.getAttribute("href")).toBe(
      "#workflow-main"
    );
    expect(shell.root.querySelector("main")?.getAttribute("aria-label")).toBe(
      "Workflow configuration"
    );
    expect(shell.root.querySelector("aside")?.getAttribute("aria-label")).toBe(
      "Configuration inspector"
    );
    shell.root.querySelector<HTMLAnchorElement>(".nw-skip-link")!.click();
    expect(document.activeElement).toBe(shell.root.querySelector("#workflow-main"));

    const toggle = shell.root.querySelector<HTMLButtonElement>("[data-inspector-toggle]")!;
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(toggle.getAttribute("aria-controls")).toBe("workflow-inspector");
    toggle.click();
    expect(shell.root.getAttribute("data-inspector-collapsed")).toBe("true");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    toggle.click();
    expect(shell.root.getAttribute("data-inspector-collapsed")).toBe("false");
  });

  it("keeps unavailable steps visibly explained instead of relying on colour", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const shell = mountWorkflowShell(host, DATA);
    const locked = shell.root.querySelector<HTMLButtonElement>("[data-step='mesh'] button")!;

    expect(locked.disabled).toBe(true);
    expect(locked.getAttribute("aria-label")).toContain("unavailable");
    expect(locked.querySelector(".workflow-stepper-reason")?.textContent).toBe(
      "choose a workflow first"
    );
  });

  it("declares the production body contract and all target responsive placements", () => {
    const here = dirname(fileURLToPath(import.meta.url));
    const entryCss = readFileSync(resolve(here, "../src/styles.css"), "utf8");
    const css = readFileSync(resolve(here, "../src/layout.css"), "utf8");

    expect(entryCss).toContain("#app-body");
    expect(css).toContain("min-width: 0");
    expect(css).toContain("min-height: 0");
    expect(css).toContain("@media (max-width: 1119px)");
    expect(css).toContain("@media (max-width: 959px)");
    expect(css).toContain("@media (min-width: 1680px)");
    expect(css).toContain("grid-row: 2");
    expect(css).toContain("data-inspector-collapsed");
    expect(css).toContain("prefers-reduced-motion: reduce");
  });
});
