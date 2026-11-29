/**
 * Unit tests for issues_pane and flowtrace_pane: error and lesson rendering,
 * click-to-focus, and a hermetic mermaid render.
 */

import { describe, it, expect, vi, afterEach } from "vitest";

// flowtrace_pane imports tauri.ts, which needs @tauri-apps/api/core.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

// Mock the dynamic `import('mermaid')` to keep the suite hermetic and fast.
vi.mock("mermaid", () => ({
  default: {
    initialize: vi.fn(),
    render: vi.fn().mockResolvedValue({
      svg: '<svg data-testid="mermaid-svg" viewBox="0 0 1600 500"><g>test</g></svg>',
    }),
  },
}));

import { renderIssues, focusFieldByPath } from "../src/issues_pane.ts";
import { _renderFlowtraceNow, _resetMermaidForTest } from "../src/flowtrace_pane.ts";
import type { ErrorEntry, Lesson, Flowtrace } from "../src/types.ts";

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

describe("issues_render_errors_and_hits", () => {
  it("renders one error entry and one lessons hit in their respective groups", () => {
    const errors: ErrorEntry[] = [
      {
        loc: ["materials", 0, "Elastic", "E"],
        type: "greater_than",
        msg: "Input should be greater than 0",
        input: -1,
      },
    ];
    const lessons: Lesson[] = [
      {
        id: 1,
        title: "Use coupled PF for dynamic problems",
        severity: "warning",
        message: "pf_type: coupled is recommended for high-rate dynamic simulations.",
        affected_demos: ["12_expdyn"],
        trigger: { field_path: "pf_type" },
      },
    ];

    const container = mount();
    renderIssues(errors, lessons, container);

    const errSection = container.querySelector("[data-issues-section='errors']");
    expect(errSection).not.toBeNull();

    const errEntries = container.querySelectorAll("[data-issues-entry='error']");
    expect(errEntries).toHaveLength(1);

    expect(errEntries[0].textContent).toContain("materials/0/Elastic/E");
    expect(errEntries[0].textContent).toContain("Input should be greater than 0");

    const hintSection = container.querySelector("[data-issues-section='hints']");
    expect(hintSection).not.toBeNull();

    const hintEntries = container.querySelectorAll("[data-issues-entry='hint']");
    expect(hintEntries).toHaveLength(1);

    expect(hintEntries[0].textContent).toContain("Use coupled PF for dynamic problems");
    expect(hintEntries[0].textContent).toContain("pf_type: coupled");

    const badge = hintEntries[0].querySelector(".issues-badge--warning");
    expect(badge).not.toBeNull();
  });

  it("shows empty state when both lists are empty", () => {
    const container = mount();
    renderIssues([], [], container);

    const empty = container.querySelector("[data-issues-empty]");
    expect(empty).not.toBeNull();
    expect(empty!.textContent).toContain("No issues");

    expect(container.querySelector("[data-issues-section]")).toBeNull();
  });
});

describe("click_focuses_field", () => {
  it("clicking an error entry calls focus on the matching [data-path] input", () => {
    const formRoot = mount();
    const input = document.createElement("input");
    input.setAttribute("data-path", "materials/0/Elastic/E");
    formRoot.appendChild(input);

    // jsdom has no scrollIntoView; the source guards on its presence.
    (input as unknown as Record<string, unknown>)["scrollIntoView"] = vi.fn();
    const focusSpy = vi.spyOn(input, "focus");
    const scrollSpy = vi.spyOn(input as unknown as { scrollIntoView: () => void }, "scrollIntoView");

    const container = mount();
    const errors: ErrorEntry[] = [
      {
        loc: ["materials", 0, "Elastic", "E"],
        type: "greater_than",
        msg: "E must be > 0",
        input: -1,
      },
    ];
    renderIssues(errors, [], container, { formRoot });

    const entry = container.querySelector<HTMLElement>("[data-issues-entry='error']");
    expect(entry).not.toBeNull();
    entry!.click();

    expect(focusSpy).toHaveBeenCalledOnce();
    expect(scrollSpy).toHaveBeenCalledOnce();
  });

  it("focusFieldByPath does nothing when no element matches the path", () => {
    const formRoot = mount();
    expect(() => focusFieldByPath("nonexistent/path", formRoot)).not.toThrow();
  });

  it("clicking a lesson hint with field_path focuses the matching input", () => {
    const formRoot = mount();
    const input = document.createElement("input");
    input.setAttribute("data-path", "pf_type");
    formRoot.appendChild(input);

    const focusSpy = vi.spyOn(input, "focus");

    const container = mount();
    const lessons: Lesson[] = [
      {
        id: 2,
        title: "PF type hint",
        severity: "info",
        message: "Consider coupled pf.",
        affected_demos: [],
        trigger: { field_path: "pf_type" },
      },
    ];
    renderIssues([], lessons, container, { formRoot });

    const entry = container.querySelector<HTMLElement>("[data-issues-entry='hint']");
    expect(entry).not.toBeNull();
    entry!.click();

    expect(focusSpy).toHaveBeenCalledOnce();
  });
});

describe("lesson_dotted_field_path_focuses_slash_path", () => {
  it("lesson with dotted field_path 'physics.damage.pf_type' focuses input at slash path 'physics/damage/pf_type'", () => {
    const formRoot = mount();
    const input = document.createElement("input");
    input.setAttribute("data-path", "physics/damage/pf_type");
    formRoot.appendChild(input);

    (input as unknown as Record<string, unknown>)["scrollIntoView"] = vi.fn();
    const focusSpy = vi.spyOn(input, "focus");

    // The backend produces a dotted field_path.
    const container = mount();
    const lessons: Lesson[] = [
      {
        id: 42,
        title: "Use coupled PF for dynamic problems",
        severity: "warning",
        message: "pf_type: coupled is recommended.",
        affected_demos: ["12_expdyn"],
        trigger: { field_path: "physics.damage.pf_type" },
      },
    ];
    renderIssues([], lessons, container, { formRoot });

    const entry = container.querySelector<HTMLElement>("[data-issues-entry='hint']");
    expect(entry).not.toBeNull();

    expect(entry!.getAttribute("data-focus-path")).toBe("physics/damage/pf_type");

    entry!.click();
    expect(focusSpy).toHaveBeenCalledOnce();
  });

  it("lesson field_path without dots (already slash-free) still focuses correctly", () => {
    const formRoot = mount();
    const input = document.createElement("input");
    input.setAttribute("data-path", "pf_type");
    formRoot.appendChild(input);

    (input as unknown as Record<string, unknown>)["scrollIntoView"] = vi.fn();
    const focusSpy = vi.spyOn(input, "focus");

    const container = mount();
    const lessons: Lesson[] = [
      {
        id: 2,
        title: "PF type hint",
        severity: "info",
        message: "Consider coupled pf.",
        affected_demos: [],
        trigger: { field_path: "pf_type" },
      },
    ];
    renderIssues([], lessons, container, { formRoot });

    const entry = container.querySelector<HTMLElement>("[data-issues-entry='hint']");
    expect(entry).not.toBeNull();
    expect(entry!.getAttribute("data-focus-path")).toBe("pf_type");

    entry!.click();
    expect(focusSpy).toHaveBeenCalledOnce();
  });
});

describe("mermaid_smoke", () => {
  it("renders an SVG via mocked mermaid.render for a known flowchart source", async () => {
    const preview: Flowtrace = {
      mermaid_src: "flowchart LR\n  A --> B",
      decisions: [
        {
          decision: "formulation",
          selected: "total-Lagrangian branch",
          value: "total_lagrangian",
          source: "physics.mechanics.formulation",
        },
        '- {"decision":"PF type","selected":"UniPF_Frac","value":"spall","source":"physics.damage.pf_type"}',
      ],
      evidence: {},
    };

    const container = mount();
    await _renderFlowtraceNow(preview, container);

    const openButton = container.querySelector<HTMLButtonElement>("[data-flowtrace-open]");
    expect(openButton).not.toBeNull();
    openButton!.click();

    // The SVG opens in a full-size modal, not the narrow inspector column.
    const modal = document.querySelector("[data-flowtrace-modal]");
    const diagram = modal?.querySelector("[data-flowtrace-diagram]");
    expect(modal).not.toBeNull();
    expect(diagram?.innerHTML).toContain("mermaid-svg");

    const decisions = container.querySelector("[data-flowtrace-decisions]");
    expect(decisions).not.toBeNull();
    expect(decisions!.textContent).toContain("formulation");
    expect(decisions!.textContent).toContain("total-Lagrangian branch");
    expect(decisions!.textContent).toContain("PF type");
    expect(decisions!.textContent).toContain("UniPF_Frac");
    expect(decisions!.textContent).not.toContain('{"decision"');
  });

  it("zooms the modal flowchart and closes it with Escape", async () => {
    const preview: Flowtrace = {
      mermaid_src: "flowchart LR\n  A --> B",
      decisions: [],
      evidence: null,
    };

    const container = mount();
    await _renderFlowtraceNow(preview, container);
    container.querySelector<HTMLButtonElement>("[data-flowtrace-open]")!.click();

    const stage = document.querySelector<HTMLElement>("[data-flowtrace-stage]")!;
    const zoomLabel = document.querySelector<HTMLOutputElement>("[data-flowtrace-zoom-label]")!;
    expect(stage.dataset.zoom).toBe("1");
    expect(zoomLabel.value).toBe("100%");

    document.querySelector<HTMLButtonElement>("[data-flowtrace-zoom-in]")!.click();
    expect(stage.dataset.zoom).toBe("1.25");
    expect(zoomLabel.value).toBe("125%");

    document.querySelector<HTMLButtonElement>("[data-flowtrace-zoom-out]")!.click();
    expect(stage.dataset.zoom).toBe("1");

    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    expect(document.querySelector("[data-flowtrace-modal]")).toBeNull();
  });

  it("pans a horizontally overflowing chart with the wheel and pointer drag", async () => {
    const preview: Flowtrace = {
      mermaid_src: "flowchart LR\n  A --> B",
      decisions: [],
      evidence: null,
    };

    const container = mount();
    await _renderFlowtraceNow(preview, container);
    container.querySelector<HTMLButtonElement>("[data-flowtrace-open]")!.click();

    const viewport = document.querySelector<HTMLElement>("[data-flowtrace-viewport]")!;
    Object.defineProperties(viewport, {
      clientWidth: { configurable: true, value: 800 },
      scrollWidth: { configurable: true, value: 1600 },
      clientHeight: { configurable: true, value: 700 },
      scrollHeight: { configurable: true, value: 700 },
    });

    viewport.dispatchEvent(new WheelEvent("wheel", { deltaY: 120, cancelable: true }));
    expect(viewport.scrollLeft).toBe(120);

    viewport.dispatchEvent(
      new MouseEvent("pointerdown", { button: 0, clientX: 300, clientY: 200, bubbles: true })
    );
    viewport.dispatchEvent(
      new MouseEvent("pointermove", { clientX: 220, clientY: 170, bubbles: true })
    );
    expect(viewport.scrollLeft).toBe(200);
    expect(viewport.scrollTop).toBe(30);
    expect(viewport.classList.contains("flowtrace-modal-viewport--panning")).toBe(true);

    viewport.dispatchEvent(new MouseEvent("pointerup", { bubbles: true }));
    expect(viewport.classList.contains("flowtrace-modal-viewport--panning")).toBe(false);
  });

  it("shows placeholder when preview is null", async () => {
    const container = mount();
    await _renderFlowtraceNow(null, container);

    const placeholder = container.querySelector("[data-flowtrace-placeholder]");
    expect(placeholder).not.toBeNull();
    expect(placeholder!.textContent).toContain("flowtrace will appear");
  });

  it("verifies mermaid.render was called with the correct mermaid_src", async () => {
    const mermaidMod = await import("mermaid");
    const mermaidStub = (mermaidMod.default ?? mermaidMod) as {
      render: ReturnType<typeof vi.fn>;
    };

    const preview: Flowtrace = {
      mermaid_src: "flowchart LR\n  X --> Y",
      decisions: [],
      evidence: null,
    };

    const container = mount();
    await _renderFlowtraceNow(preview, container);

    expect(mermaidStub.render).toHaveBeenCalledWith(
      expect.stringContaining("mermaid-flowtrace"),
      "flowchart LR\n  X --> Y"
    );
  });
});
