// The right pane shows one inspector tab at a time; every tab is mounted
// eagerly, so `nw:validated` reaches panes whose tab is hidden.

import { describe, it, expect, vi, afterEach } from "vitest";

// flowtrace_pane imports tauri.ts; mock it.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

// Keep the flowtrace tab's dynamic mermaid import hermetic.
vi.mock("mermaid", () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn().mockResolvedValue({ svg: "<svg></svg>" }),
  },
}));

import { renderInspectorTabs } from "../src/workflows/inspector_tabs.ts";
import { createIssuesTab } from "../src/workflows/inspector/issues_tab.ts";
import { createYamlTab } from "../src/workflows/inspector/yaml_tab.ts";
import { createFlowtraceTab } from "../src/workflows/inspector/flowtrace_tab.ts";
import { createRunTab } from "../src/workflows/inspector/run_tab.ts";
import { _resetMermaidForTest } from "../src/flowtrace_pane.ts";
import type { ErrorEntry, ValidateResponse } from "../src/types.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

afterEach(() => {
  document.body.replaceChildren();
  _resetMermaidForTest();
  vi.clearAllMocks();
});

function buildTabs() {
  const runHandle = createRunTab({ onState: vi.fn() });
  return {
    tabs: [
      createIssuesTab(),
      createYamlTab(),
      createFlowtraceTab(() => ({})),
      runHandle.tab,
    ],
    runHandle,
  };
}

describe("inspector tabs", () => {
  it("right pane is tabbed (issues/yaml/flowtrace/run), not four permanent stacked panels", async () => {
    const container = mount();
    const { tabs } = buildTabs();

    const controller = renderInspectorTabs(tabs, container);

    const tabButtons = container.querySelectorAll("[role='tab']");
    expect(tabButtons).toHaveLength(4);
    expect(container.querySelector("[data-inspector-tabs-nav]")?.classList.contains("nw-tabs")).toBe(true);
    expect(Array.from(tabButtons).every((button) => button.classList.contains("nw-tab"))).toBe(true);
    const tabIds = Array.from(tabButtons).map((b) => b.getAttribute("data-inspector-tab"));
    expect(tabIds).toEqual(["issues", "yaml", "flowtrace", "run"]);

    const panels = container.querySelectorAll<HTMLElement>("[role='tabpanel']");
    expect(panels).toHaveLength(4);

    // Exactly one panel is visible; "issues" by default.
    function visiblePanelIds(): string[] {
      return Array.from(panels)
        .filter((p) => !p.hidden)
        .map((p) => p.getAttribute("data-inspector-panel") as string);
    }
    expect(visiblePanelIds()).toEqual(["issues"]);
    expect(controller.activeId()).toBe("issues");

    controller.select("yaml");
    expect(visiblePanelIds()).toEqual(["yaml"]);
    expect(controller.activeId()).toBe("yaml");

    container.querySelector<HTMLElement>("[data-inspector-tab='flowtrace']")!.click();
    expect(visiblePanelIds()).toEqual(["flowtrace"]);
    expect(controller.activeId()).toBe("flowtrace");

    container.querySelector<HTMLElement>("[data-inspector-tab='run']")!.click();
    expect(visiblePanelIds()).toEqual(["run"]);

    // issues_pane and yaml_pane render only once `nw:validated` arrives; fire one
    // and check both the hidden yaml panel and the visible issues panel.
    document.dispatchEvent(
      new CustomEvent("nw:validated", {
        detail: { yaml: "name: demo\n", errors: [], lessons_hits: [], flowtrace: null },
      })
    );
    // "run" is still the visible tab, so both assertions read hidden panels.
    const yamlPanel = container.querySelector("[data-inspector-panel='yaml']")!;
    expect(yamlPanel.querySelector("[data-yaml-pre]")!.textContent).toBe("name: demo\n");

    const issuesPanel = container.querySelector("[data-inspector-panel='issues']")!;
    expect(issuesPanel.querySelector("[data-issues-empty]")).not.toBeNull();

    const flowtracePanel = container.querySelector("[data-inspector-panel='flowtrace']")!;
    expect(flowtracePanel.querySelector("[data-flowtrace-trigger]")).not.toBeNull();
    // The placeholder renders synchronously, so flowtrace_pane is wired.
    expect(flowtracePanel.querySelector("[data-flowtrace-placeholder]")).not.toBeNull();

    const runPanel = container.querySelector("[data-inspector-panel='run']")!;
    expect(runPanel.querySelector("[data-run-cancel]")).not.toBeNull();
    expect(runPanel.querySelector<HTMLButtonElement>("[data-run-cancel]")!.disabled).toBe(true);
  });

  it("all four tabs are mounted eagerly: a validate event reaches hidden panes too", () => {
    const container = mount();
    const { tabs } = buildTabs();
    const controller = renderInspectorTabs(tabs, container);

    expect(controller.activeId()).toBe("issues");

    const errors: ErrorEntry[] = [
      { loc: ["materials", 0, "Elastic", "E"], type: "greater_than", msg: "must be > 0", input: -1 },
    ];
    const response: ValidateResponse = {
      yaml: "name: demo\n",
      errors,
      lessons_hits: [],
      flowtrace: null,
    };
    document.dispatchEvent(new CustomEvent<ValidateResponse>("nw:validated", { detail: response }));

    // The YAML panel is hidden but its pane was mounted up front, so it updated.
    const yamlPre = container.querySelector<HTMLElement>(
      "[data-inspector-panel='yaml'] [data-yaml-pre]"
    );
    expect(yamlPre).not.toBeNull();
    expect(yamlPre!.textContent).toBe("name: demo\n");

    const issuesEntry = container.querySelector(
      "[data-inspector-panel='issues'] [data-issues-entry='error']"
    );
    expect(issuesEntry).not.toBeNull();
    expect(issuesEntry!.textContent).toContain("materials/0/Elastic/E");
  });

  it("updates status badges without changing the active tab or remounting panes", () => {
    const container = mount();
    const { tabs } = buildTabs();
    const controller = renderInspectorTabs(tabs, container);
    const runOutput = container.querySelector<HTMLElement>("[data-run-output]")!;
    runOutput.textContent = "preserve me";

    controller.select("run");
    controller.setBadge("issues", {
      text: "3",
      label: "3 blocking errors",
      tone: "danger",
    });
    controller.setBadge("run", {
      text: "●",
      label: "run in progress",
      tone: "info",
    });

    const issuesBadge = container.querySelector<HTMLElement>(
      "[data-inspector-badge='issues']"
    )!;
    const runBadge = container.querySelector<HTMLElement>(
      "[data-inspector-badge='run']"
    )!;
    expect(issuesBadge.hidden).toBe(false);
    expect(issuesBadge.textContent).toBe("3");
    expect(issuesBadge.dataset["tone"]).toBe("danger");
    expect(runBadge.textContent).toBe("●");
    expect(controller.activeId()).toBe("run");
    expect(container.querySelector<HTMLElement>("[data-run-output]")).toBe(runOutput);
    expect(runOutput.textContent).toBe("preserve me");

    controller.setBadge("run", null);
    expect(runBadge.hidden).toBe(true);
    expect(controller.activeId()).toBe("run");
  });

  it("links tabs to panels and supports the expected arrow, Home, and End keys", () => {
    const container = mount();
    const { tabs } = buildTabs();
    const controller = renderInspectorTabs(tabs, container);
    const issues = container.querySelector<HTMLButtonElement>("[data-inspector-tab='issues']")!;
    const yaml = container.querySelector<HTMLButtonElement>("[data-inspector-tab='yaml']")!;
    const run = container.querySelector<HTMLButtonElement>("[data-inspector-tab='run']")!;

    expect(issues.tabIndex).toBe(0);
    expect(yaml.tabIndex).toBe(-1);
    expect(issues.getAttribute("aria-controls")).toBe(
      container.querySelector<HTMLElement>("[data-inspector-panel='issues']")!.id
    );
    expect(
      container.querySelector<HTMLElement>("[data-inspector-panel='issues']")!.getAttribute(
        "aria-labelledby"
      )
    ).toBe(issues.id);

    issues.focus();
    issues.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expect(controller.activeId()).toBe("yaml");
    expect(document.activeElement).toBe(yaml);
    expect(yaml.tabIndex).toBe(0);

    yaml.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
    expect(controller.activeId()).toBe("run");
    expect(document.activeElement).toBe(run);

    run.dispatchEvent(new KeyboardEvent("keydown", { key: "Home", bubbles: true }));
    expect(controller.activeId()).toBe("issues");
    expect(document.activeElement).toBe(issues);
  });
});
