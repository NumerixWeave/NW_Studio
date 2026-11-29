import { describe, it, expect, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("../src/tauri.ts", () => ({ openMeshDialog: vi.fn(), api: vi.fn() }));

import { renderMeshStep } from "../src/workflows/steps/mesh_step.ts";
import { createInitialState } from "../src/workflows/workflow_store.ts";
import { api, openMeshDialog } from "../src/tauri.ts";
import type {
  MeshFacts,
  WorkflowAppState,
  WorkflowCard,
  WorkflowCatalog,
} from "../src/workflows/workflow_types.ts";

const CARD: WorkflowCard = {
  id: "elastic_smoke",
  title: "Elastic smoke test",
  description: "",
  ui_status: "primary",
  confidence: "medium",
  strongest_evidence: "demo_backed",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [{ path: "mesh.file", exposure: "required" }],
  exposure: {
    required: ["mesh.file"],
    primary: [],
    common: [],
    advanced: [],
    expert: [],
    hidden: [],
  },
  notes: [],
};

const CATALOG: WorkflowCatalog = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "a48f9d84",
  generated_at: "2026-07-08T22:17:10+00:00",
  workflows: [CARD],
};

const MESH: MeshFacts = {
  path: "/tmp/plate.msh",
  element_type: "hex8",
  volume_tags: [1, 2],
  node_sets: ["left", "right", "top"],
  warnings: ["duplicate node set 'top'"],
};

function makeState(overrides: Partial<WorkflowAppState>): WorkflowAppState {
  return { ...createInitialState(), workflows: CATALOG, workflowId: "elastic_smoke", ...overrides };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("mesh_step", () => {
  it("marks mesh.file required (from the card) and shows a pick button + no-mesh facts", () => {
    const container = mount();
    renderMeshStep(makeState({ mesh: null }), container);

    const knob = container.querySelector("[data-knob='mesh.file']")!;
    expect(knob.hasAttribute("data-required")).toBe(true);
    expect(container.querySelector("[data-action='pick-mesh']")).not.toBeNull();
    expect(container.querySelector("[data-mesh-facts-empty]")).not.toBeNull();
  });

  it("renders the probed mesh facts (element type, volume tags, node sets, warnings)", () => {
    const container = mount();
    renderMeshStep(makeState({ mesh: MESH }), container);

    expect(container.querySelector("[data-mesh-fact='element-type']")!.textContent).toContain("hex8");
    expect(container.querySelector("[data-mesh-fact='volume-tags']")!.textContent).toContain("1, 2");
    expect(container.querySelector("[data-mesh-fact='node-sets']")!.textContent).toContain(
      "left, right, top"
    );
    expect(container.querySelector("[data-mesh-warning]")!.textContent).toContain("duplicate node set");
  });

  it("does not create the #mount-mesh-facts id", () => {
    const container = mount();
    renderMeshStep(makeState({ mesh: MESH }), container);
    expect(container.querySelector("#mount-mesh-facts")).toBeNull();
  });

  it("keeps large real tag and node-set lists internally searchable", () => {
    const container = mount();
    const largeMesh: MeshFacts = {
      ...MESH,
      volume_tags: Array.from({ length: 12 }, (_, index) => index + 1),
      node_sets: Array.from({ length: 15 }, (_, index) => `set-${index + 1}`),
      warnings: [],
    };
    renderMeshStep(makeState({ mesh: largeMesh }), container);

    const search = container.querySelector<HTMLInputElement>("[data-mesh-fact-search]")!;
    expect(search).not.toBeNull();
    expect(container.querySelector("[data-mesh-search-result]")!.textContent).toContain(
      "27 of 27"
    );

    search.value = "set-12";
    search.dispatchEvent(new Event("input"));
    expect(container.querySelector("[data-mesh-search-result]")!.textContent).toContain(
      "1 of 27"
    );
    const visible = Array.from(
      container.querySelectorAll<HTMLElement>("[data-mesh-fact-item]")
    ).filter((item) => !item.hidden);
    expect(visible.map((item) => item.textContent)).toEqual(["set-12"]);
  });

  it("surfaces the real probe failure without replacing the last valid facts", async () => {
    vi.mocked(openMeshDialog).mockResolvedValue("/tmp/broken.msh");
    vi.mocked(api).mockRejectedValue(new Error("unsupported cell topology"));
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const container = mount();
    renderMeshStep(makeState({ mesh: MESH }), container);

    container.querySelector<HTMLButtonElement>("[data-action='pick-mesh']")!.click();
    await vi.waitFor(() => {
      expect(container.querySelector("[data-mesh-load-error]")?.textContent).toContain(
        "unsupported cell topology"
      );
    });

    expect(container.querySelector("[data-mesh-fact='element-type']")!.textContent).toContain(
      "hex8"
    );
    expect(container.querySelector("[data-mesh-picker-host]")!.textContent).toContain(
      "Probe failed"
    );
    consoleError.mockRestore();
  });
});
