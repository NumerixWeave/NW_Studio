// Solver presets render ahead of the raw solver knobs; raw-field option state
// comes from the constraint engine. Fixtures are verbatim manifest/catalog subsets.

import { describe, it, expect, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderSolverStep } from "../src/workflows/steps/solver_step.ts";
import { createInitialState } from "../src/workflows/workflow_store.ts";
import type {
  ConstraintManifest,
  FormSpec,
  WorkflowAppState,
  WorkflowCard,
  WorkflowCatalog,
} from "../src/workflows/workflow_types.ts";

const MANIFEST: ConstraintManifest = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "a88adde6",
  generated_at: "2026-07-08T17:24:17+00:00",
  validator_currency: { ok: true, checks: [] },
  rules: [],
  disabled_options: [],
  allowed_options: [
    {
      path: "solver.damage.phi_solver.type",
      value: "hybrid",
      status: "allowed",
      corrects_claim:
        "The retired sim-setup lessons.md flagged phi_solver.type=hybrid as not factory-supported.",
      evidence: [
        "apps/tifem/src/tifem/Sim_managers/config/schema.py",
        "apps/tifem/src/tifem/Sim_managers/factories/solver_factory.py",
      ],
    },
  ],
  exposure_levels: [],
};

const SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    {
      name: "solver",
      type: "object",
      fields: [
        {
          name: "time",
          type: "object",
          fields: [
            { name: "total", type: "float", required: true, constraints: { gt: 0 } },
            { name: "dt", type: "float", required: true, constraints: { gt: 0 } },
          ],
        },
        {
          name: "mechanical",
          type: "object",
          fields: [
            {
              name: "type",
              type: "enum",
              enum: ["newton_krylov", "lbfgs", "explicit_central_diff"],
            },
            { name: "linear_solver", type: "enum", enum: ["cg", "gmres", "minres"] },
            { name: "rtol", type: "float", constraints: { gt: 0 } },
          ],
        },
        {
          name: "thermal",
          type: "object",
          fields: [{ name: "type", type: "enum", enum: ["implicit", "implicit_mcv"] }],
        },
        {
          name: "damage",
          type: "object",
          fields: [
            {
              name: "phi_solver",
              type: "object",
              fields: [{ name: "type", type: "enum", enum: ["fista", "pdas_cg", "hybrid"] }],
            },
          ],
        },
      ],
    },
    {
      name: "optimization",
      type: "object",
      fields: [
        { name: "ti_type", type: "enum", enum: ["f32", "f64"] },
      ],
    },
  ],
};

// thermal_mcv subset: solver.thermal.type is workflow-owned (a preset).
const THERMAL_MCV_CARD: WorkflowCard = {
  id: "thermal_mcv",
  title: "Thermal (Maxwell-Cattaneo-Vernotte)",
  description: "Finite-speed MCV heat transport.",
  ui_status: "candidate",
  confidence: "low",
  strongest_evidence: "factory_constructible",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [
    { path: "mesh.file", exposure: "required" },
    { path: "solver.thermal.type", exposure: "primary", fixed_value: "implicit_mcv" },
    { path: "optimization.ti_type", exposure: "advanced" },
  ],
  exposure: {
    required: ["mesh.file"],
    primary: ["solver.thermal.type"],
    common: [],
    advanced: ["optimization.ti_type"],
    expert: [],
    hidden: [],
  },
  notes: [],
};

// pff_spall subset: solver.damage.phi_solver.type is an advanced raw knob.
const PFF_SPALL_CARD: WorkflowCard = {
  id: "pff_spall_history_seeded",
  title: "PFF spall (history, seeded)",
  description: "Phase-field spall damage.",
  ui_status: "primary",
  confidence: "medium",
  strongest_evidence: "demo_backed",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [
    { path: "mesh.file", exposure: "required" },
    { path: "solver.damage.phi_solver.type", exposure: "advanced" },
  ],
  exposure: {
    required: ["mesh.file"],
    primary: [],
    common: [],
    advanced: ["solver.damage.phi_solver.type"],
    expert: [],
    hidden: [],
  },
  notes: [],
};

const DENSE_SOLVER_CARD: WorkflowCard = {
  id: "solver_visual_contract",
  title: "Quasi-static solver contract",
  description: "Time, mechanical, and precision knobs for the grouping test.",
  ui_status: "primary",
  confidence: "high",
  strongest_evidence: "schema_constructible",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [
    { path: "solver.time.total", exposure: "required" },
    { path: "solver.time.dt", exposure: "required" },
    { path: "solver.mechanical.type", exposure: "primary" },
    { path: "solver.mechanical.linear_solver", exposure: "common" },
    { path: "solver.mechanical.rtol", exposure: "advanced" },
    { path: "optimization.ti_type", exposure: "advanced" },
  ],
  exposure: {
    required: ["solver.time.total", "solver.time.dt"],
    primary: ["solver.mechanical.type"],
    common: ["solver.mechanical.linear_solver"],
    advanced: ["solver.mechanical.rtol", "optimization.ti_type"],
    expert: [],
    hidden: [],
  },
  notes: [],
};

function catalog(...cards: WorkflowCard[]): WorkflowCatalog {
  return {
    version: 1,
    app: "tifem",
    app_status: "live",
    repo_sha: "a48f9d84",
    generated_at: "2026-07-08T22:17:10+00:00",
    workflows: cards,
  };
}

function makeState(workflowId: string, cards: WorkflowCard[]): WorkflowAppState {
  return {
    ...createInitialState(),
    spec: SPEC,
    constraints: MANIFEST,
    workflows: catalog(...cards),
    workflowId,
    uiState: [
      {
        pointer: "/solver/damage/phi_solver/type",
        visible: true,
        enabled: true,
        reason: "",
        state: "supported",
        options: [
          {
            value: "hybrid",
            available: true,
            state: "experimental",
            reason: MANIFEST.allowed_options[0]?.corrects_claim,
            evidence: MANIFEST.allowed_options[0]?.evidence,
          },
        ],
      },
    ],
  };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("solver_step", () => {
  it("solver presets appear before raw solver fields", () => {
    const container = mount();
    renderSolverStep(makeState("thermal_mcv", [THERMAL_MCV_CARD]), container);

    const presets = container.querySelector("[data-solver-presets]");
    const raw = container.querySelector("[data-solver-raw]");
    expect(presets).not.toBeNull();
    expect(raw).not.toBeNull();

    const relation = presets!.compareDocumentPosition(raw!);
    expect(relation & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    // The MCV preset is locked to the card's fixed value with a `set by workflow` chip.
    const preset = presets!.querySelector("[data-knob='solver.thermal.type']")!;
    expect(preset.hasAttribute("data-locked")).toBe(true);
    expect(preset.querySelector("[data-locked-value]")!.textContent).toBe("implicit_mcv");
    expect(preset.querySelector("[data-lock='workflow']")).not.toBeNull();

    expect(raw!.querySelector("[data-knob='solver.thermal.type']")).toBeNull();
  });

  it("raw solver fields are gated by the constraint engine (phi_solver.type=hybrid is experimental)", () => {
    const container = mount();
    renderSolverStep(makeState("pff_spall_history_seeded", [PFF_SPALL_CARD]), container);

    const raw = container.querySelector("[data-solver-raw]")!;
    const select = raw.querySelector<HTMLSelectElement>(
      "[data-knob-select='solver.damage.phi_solver.type']"
    );
    expect(select).not.toBeNull();

    // hybrid reads experimental from allowed_options.
    const hybrid = Array.from(select!.options).find((o) => o.value === "hybrid")!;
    expect(hybrid.getAttribute("data-option-item-state")).toBe("experimental");
    expect(hybrid.disabled).toBe(false);
    const presets = container.querySelector("[data-solver-presets]")!;
    expect(presets.compareDocumentPosition(raw) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("groups real time, nonlinear/linear, and precision controls with typed widgets", () => {
    const container = mount();
    const state = makeState("solver_visual_contract", [DENSE_SOLVER_CARD]);
    state.formState = {
      solver: {
        time: { total: 1, dt: 0.01 },
        mechanical: { type: "newton_krylov", linear_solver: "cg", rtol: 1e-8 },
      },
      optimization: { ti_type: "f64" },
    };
    renderSolverStep(state, container);

    expect(container.querySelector("[data-solver-group='time']")).not.toBeNull();
    expect(container.querySelector("[data-solver-group='mechanical']")).not.toBeNull();
    expect(
      container.querySelector("[data-knob='solver.time.total'][data-field-type='float']")
    ).not.toBeNull();
    expect(
      container.querySelector("[data-knob='solver.mechanical.linear_solver'][data-field-type='enum']")
    ).not.toBeNull();

    const raw = container.querySelector<HTMLDetailsElement>("[data-solver-raw]")!;
    expect(raw.querySelector("[data-solver-group='precision']")).not.toBeNull();
    expect(raw.querySelector("[data-knob='optimization.ti_type']")).not.toBeNull();
  });

  it("renders an empty state when no workflow is selected", () => {
    const container = mount();
    renderSolverStep({ ...createInitialState(), constraints: MANIFEST, spec: SPEC }, container);
    expect(container.querySelector("[data-step-empty]")).not.toBeNull();
    expect(container.querySelector("[data-step='solver']")).not.toBeNull();
  });
});
