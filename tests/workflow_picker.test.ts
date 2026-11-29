// Provider workflow cards are injected into these pure DOM renderers.

import { describe, it, expect } from "vitest";
import {
  renderEngineSwitch,
  renderWorkflowPicker,
} from "../src/workflows/workflow_picker.ts";
import { createInitialState, reduce } from "../src/workflows/workflow_store.ts";
import type { EngineInfo, WorkflowCard, WorkflowCatalog } from "../src/workflows/workflow_types.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

/** One realistic live-tifem workflow card (elastic mechanics). */
const ELASTIC_CARD: WorkflowCard = {
  id: "elastic_mechanics",
  title: "Elastic mechanics",
  description: "Quasi-static linear-elastic smoke run — the fastest end-to-end sanity check.",
  ui_status: "primary",
  confidence: "high",
  strongest_evidence: "demo_backed",
  gate: "none",
  gate_satisfied: true,
  seed_configs: [
    {
      kind: "demo",
      path: "examples/fem/demos/00_elastic_smoke",
      evidence: "demo_backed",
    },
  ],
  default_patch: {
    "physics.mechanics.analysis_type": "quasi_static",
    "physics.damage.model": "none",
  },
  knobs: [],
  exposure: {},
  notes: [],
};

/** A card whose `default_patch` uses the array-wildcard path `materials[].Elastic.model`. */
const ANISOTROPIC_CARD: WorkflowCard = {
  id: "anisotropic_orientation",
  title: "Anisotropic material orientation",
  description: "Oriented anisotropic elasticity (layered ply / fibre HGO) — demos 22/23.",
  ui_status: "primary",
  confidence: "high",
  strongest_evidence: "demo_backed",
  gate: "none",
  gate_satisfied: true,
  seed_configs: [
    { kind: "demo", path: "examples/fem/demos/22_layered_ply_orientation", evidence: "demo_backed" },
  ],
  default_patch: {
    "physics.mechanics.analysis_type": "quasi_static",
    "physics.damage.model": "none",
    "physics.mechanics.formulation": "total_lagrangian",
    "materials[].Elastic.model": "anisotropic",
  },
  knobs: [],
  exposure: {},
  notes: [],
};

const GATED_CARD: WorkflowCard = {
  id: "explicit_dynamic_no_damage",
  title: "Explicit dynamic (no damage)",
  description: "Explicit central-difference dynamics without damage — synthetic seed pending a smoke test.",
  ui_status: "candidate",
  confidence: "low",
  strongest_evidence: "strategy_supported",
  gate: "smoke",
  gate_satisfied: false,
  seed_configs: [
    { kind: "synthetic", path: "(synthetic — no first-class demo)", evidence: "strategy_supported" },
  ],
  default_patch: { "physics.mechanics.analysis_type": "explicit_dynamic" },
  knobs: [],
  exposure: {},
  notes: ["Promote to primary once a first-class explicit-dynamic smoke test exists."],
};

const LIVE_CATALOG: WorkflowCatalog = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "deadbeef",
  generated_at: "2026-07-09T00:00:00Z",
  workflows: [ELASTIC_CARD],
};

const PLANNED_CATALOG: WorkflowCatalog = {
  version: 1,
  app: "tifft",
  app_status: "planned",
  repo_sha: "deadbeef",
  generated_at: "2026-07-09T00:00:00Z",
  workflows: [],
};

const ENGINES: EngineInfo[] = [
  { app: "tifem", status: "live", label: "TiFEM" },
  { app: "tifft", status: "planned", label: "TiFFT" },
  { app: "tipf", status: "planned", label: "TiPF" },
];

describe("workflow picker", () => {
  it("renders injected workflow cards and applies the default patch on select", () => {
    const catalog = LIVE_CATALOG;
    const container = mount();
    let picked: WorkflowCard | null = null;
    renderWorkflowPicker(catalog, container, (card) => {
      picked = card;
    });

    expect(container.querySelector("[data-workflow-picker-empty]")).toBeNull();
    const cardEl = container.querySelector<HTMLElement>(
      "[data-workflow-card='elastic_mechanics']"
    );
    expect(cardEl).not.toBeNull();
    expect(cardEl!.textContent).toContain("Elastic mechanics");
    expect(cardEl!.textContent).toContain("Quasi-static linear-elastic smoke run");

    // Selecting the card reports it via onPick; the picker never touches formState.
    cardEl!.click();
    expect(picked).not.toBeNull();
    // The catalog went through a JSON round-trip, so this is a deep-equal copy.
    expect(picked!).toEqual(ELASTIC_CARD);

    // The caller applies the default patch through the reducer.
    let state = createInitialState();
    state = reduce(state, { type: "SET_ENGINES", engines: ENGINES });
    state = reduce(state, {
      type: "SELECT_WORKFLOW",
      workflowId: picked!.id,
      defaultPatch: picked!.default_patch,
    });

    expect(state.workflowId).toBe("elastic_mechanics");
    expect(state.currentStep).toBe("mesh");
    expect(state.dirty).toBe(true);
    const physics = state.formState["physics"] as Record<string, unknown>;
    expect((physics["mechanics"] as Record<string, unknown>)["analysis_type"]).toBe(
      "quasi_static"
    );
    expect((physics["damage"] as Record<string, unknown>)["model"]).toBe("none");
  });

  it("selecting a planned engine shows an empty-state card", async () => {
    const container = mount();
    let onPickCalled = false;
    renderWorkflowPicker(PLANNED_CATALOG, container, () => {
      onPickCalled = true;
    });

    expect(container.querySelector("[data-workflow-card]")).toBeNull();
    const empty = container.querySelector("[data-workflow-picker-empty]");
    expect(empty).not.toBeNull();
    expect(empty!.textContent).toContain("coming soon");
    expect(onPickCalled).toBe(false);

    // A not-yet-fetched catalogue (null) must also render safely.
    const loadingContainer = mount();
    expect(() => renderWorkflowPicker(null, loadingContainer, () => {})).not.toThrow();
    expect(loadingContainer.querySelector("[data-workflow-card]")).toBeNull();
  });

  it("searches live catalogue titles and physical-purpose descriptions without inventing filters", () => {
    const container = mount();
    renderWorkflowPicker(
      { ...LIVE_CATALOG, workflows: [ELASTIC_CARD, ANISOTROPIC_CARD, GATED_CARD] },
      container,
      () => {}
    );

    expect(container.querySelector("[data-workflow-filter]")).toBeNull();
    const search = container.querySelector<HTMLInputElement>("[data-workflow-search]")!;
    const results = container.querySelector("[data-workflow-results]")!;
    expect(results.textContent).toBe("3 workflows shown");

    search.value = "layered ply";
    search.dispatchEvent(new Event("input"));
    expect(container.querySelector<HTMLElement>("[data-workflow-card='anisotropic_orientation']")!.hidden).toBe(false);
    expect(container.querySelector<HTMLElement>("[data-workflow-card='elastic_mechanics']")!.hidden).toBe(true);
    expect(results.textContent).toBe("1 of 3 workflows shown");

    search.value = "not a physical purpose";
    search.dispatchEvent(new Event("input"));
    expect(container.querySelector<HTMLElement>("[data-workflow-picker-grid]")!.hidden).toBe(true);
    expect(container.querySelector<HTMLElement>("[data-workflow-no-matches]")!.hidden).toBe(false);
    expect(results.textContent).toBe("0 of 3 workflows shown");
  });

  it("keeps unsatisfied workflow gates visible and disabled with catalogue-authored reasons", () => {
    const container = mount();
    const picked: string[] = [];
    renderWorkflowPicker(
      { ...LIVE_CATALOG, workflows: [ELASTIC_CARD, GATED_CARD] },
      container,
      (card) => picked.push(card.id)
    );

    const gated = container.querySelector<HTMLButtonElement>(
      "[data-workflow-card='explicit_dynamic_no_damage']"
    )!;
    expect(gated).not.toBeNull();
    expect(gated.disabled).toBe(true);
    expect(gated.getAttribute("data-workflow-card-status")).toBe("candidate");
    expect(gated.getAttribute("data-workflow-card-confidence")).toBe("low");
    expect(gated.getAttribute("data-workflow-card-evidence")).toBeNull();
    expect(gated.querySelector("[data-workflow-card-evidence]")!.getAttribute("data-workflow-card-evidence")).toBe(
      "strategy_supported"
    );
    expect(gated.getAttribute("data-workflow-disabled-reason")).toBe(GATED_CARD.notes[0]);
    expect(gated.textContent).toContain("gate pending · smoke");
    gated.click();
    expect(picked).toEqual([]);

    container.querySelector<HTMLButtonElement>("[data-workflow-card='elastic_mechanics']")!.click();
    expect(picked).toEqual(["elastic_mechanics"]);
  });

  it("engine switch always lists all three engines; planned ones are disabled with a reason", () => {
    const container = mount();
    const selected: string[] = [];
    renderEngineSwitch(ENGINES, "tifem", container, (appId) => {
      selected.push(appId);
    });

    const options = container.querySelectorAll<HTMLButtonElement>("[data-engine-switch-option]");
    expect(options).toHaveLength(3);

    const tifemBtn = container.querySelector<HTMLButtonElement>(
      "[data-engine-switch-option='tifem']"
    )!;
    expect(tifemBtn.disabled).toBe(false);
    expect(tifemBtn.getAttribute("aria-pressed")).toBe("true");

    for (const app of ["tifft", "tipf"]) {
      const btn = container.querySelector<HTMLButtonElement>(
        `[data-engine-switch-option='${app}']`
      )!;
      expect(btn.disabled).toBe(true);
      expect(btn.title).toBe("coming soon");
      expect(btn.getAttribute("data-engine-switch-reason")).toBe("coming soon");

      // Disabled buttons never fire their click handler.
      btn.click();
    }
    expect(selected).toEqual([]);

    tifemBtn.click();
    expect(selected).toEqual(["tifem"]);
  });

  it("SELECT_WORKFLOW with a bracket-path default_patch (materials[].Elastic.model) lands at formState.materials[0].Elastic.model", () => {
    // "materials[]" writes into the existing array element, not a literal key.
    let state = createInitialState();
    state = reduce(state, { type: "SET_ENGINES", engines: ENGINES });
    state = {
      ...state,
      formState: { materials: [{ Elastic: { model: "isotropic", E: 210e9 } }] },
    };

    state = reduce(state, {
      type: "SELECT_WORKFLOW",
      workflowId: ANISOTROPIC_CARD.id,
      defaultPatch: ANISOTROPIC_CARD.default_patch,
    });

    expect(state.workflowId).toBe("anisotropic_orientation");
    expect((state.formState as { "materials[]"?: unknown })["materials[]"]).toBeUndefined();

    const materials = state.formState["materials"] as Array<Record<string, unknown>>;
    expect(materials).toHaveLength(1);
    const elastic = materials[0]!["Elastic"] as Record<string, unknown>;
    expect(elastic["model"]).toBe("anisotropic");
    // The array-wildcard write merges into the existing element.
    expect(elastic["E"]).toBe(210e9);

    const physics = state.formState["physics"] as Record<string, unknown>;
    expect((physics["mechanics"] as Record<string, unknown>)["analysis_type"]).toBe(
      "quasi_static"
    );
    expect((physics["mechanics"] as Record<string, unknown>)["formulation"]).toBe(
      "total_lagrangian"
    );
  });

  it("SET_WORKFLOWS stores the fetched catalogue on state.workflows", () => {
    let state = createInitialState();
    expect(state.workflows).toBeNull();

    state = reduce(state, { type: "SET_WORKFLOWS", workflows: LIVE_CATALOG });
    expect(state.workflows).toEqual(LIVE_CATALOG);
    expect(state.workflows).toBe(LIVE_CATALOG);
  });
});
