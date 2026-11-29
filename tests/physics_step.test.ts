// The physics step projects every enable/disable/visibility decision from
// provider-resolved ui_state; it never re-derives option rules.

import { describe, it, expect, vi } from "vitest";

// Step modules import tauri.ts transitively; mock it.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderPhysicsStep } from "../src/workflows/steps/physics_step.ts";
import { createInitialState } from "../src/workflows/workflow_store.ts";
import type {
  ConstraintManifest,
  FormSpec,
  FormState,
  WorkflowAppState,
  WorkflowCard,
  WorkflowCatalog,
} from "../src/workflows/workflow_types.ts";

// Fixtures are verbatim subsets of the generated manifest and catalog.

const MANIFEST: ConstraintManifest = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "a88adde6",
  generated_at: "2026-07-08T17:24:17+00:00",
  validator_currency: { ok: true, checks: [] },
  rules: [
    {
      id: "explicit_damage_requires_forward_euler_inputs",
      severity: "error",
      scope: "config",
      when: { "physics.damage.solver_approach": "explicit" },
      requires: {
        "physics.mechanics.analysis_type": "explicit_dynamic",
        "physics.damage.model": "phase_field",
        "physics.damage.pf_viscosity": { gt: 0 },
      },
      message:
        "Explicit PFF uses forward-Euler damage mass, so it needs explicit dynamics, a phase_field model, and positive PF viscosity (pf_viscosity > 0).",
      field_path: "physics.damage.pf_viscosity",
      source_validator: "_validate_explicit_damage_approach",
      kind: "requires",
    },
    {
      id: "explicit_coupled_pff_requires_asb_viscosity",
      severity: "error",
      scope: "config",
      when: {
        "physics.damage.solver_approach": "explicit",
        "physics.damage.pf_type": "coupled",
      },
      requires: { "physics.damage.pf_viscosity_asb": { gt: 0 } },
      message:
        "Coupled explicit PFF drives a second (ASB/shear) damage field, so it also needs pf_viscosity_asb > 0 for the forward-Euler shear sweep.",
      field_path: "physics.damage.pf_viscosity_asb",
      source_validator: "_validate_explicit_damage_approach",
      kind: "requires",
    },
  ],
  disabled_options: [
    {
      path: "physics.mechanics.formulation",
      value: "updated_lagrangian",
      reason: "not planned yet",
      policy: "product_policy",
      source: "owner product policy",
      revisit_when: "a real updated_lagrangian runtime path exists (then re-classify by probe)",
      suggested_patch: { "physics.mechanics.formulation": "total_lagrangian" },
    },
  ],
  allowed_options: [
    {
      path: "physics.damage.pf_type",
      value: "coupled",
      status: "allowed",
      corrects_claim: "The retired sim-setup lessons.md flagged pf_type=coupled as a blocked ERROR.",
      evidence: [
        "apps/tifem/src/tifem/Sim_managers/config/schema.py",
        "examples/fem/demos/12_expdyn_tl_jc_coupled_pff/config.yaml",
      ],
    },
  ],
  exposure_levels: [],
};

// The enums the physics knobs select over (subset of the provider schema).
const SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    {
      name: "physics",
      type: "object",
      fields: [
        {
          name: "mechanics",
          type: "object",
          fields: [
            {
              name: "analysis_type",
              type: "enum",
              enum: ["quasi_static", "explicit_dynamic"],
            },
            {
              name: "formulation",
              type: "enum",
              enum: ["total_lagrangian", "small_strain", "updated_lagrangian"],
            },
          ],
        },
        {
          name: "damage",
          type: "object",
          fields: [
            { name: "pf_type", type: "enum", enum: ["spall", "single", "coupled"] },
            {
              name: "solver_approach",
              type: "enum",
              enum: ["history", "damage_solver", "explicit"],
            },
          ],
        },
        {
          name: "thermal",
          type: "object",
          fields: [
            {
              name: "conductivity",
              type: "float",
              required: true,
              constraints: { gt: 0 },
            },
            { name: "radiation", type: "bool", default: false },
            { name: "source_file", type: "path", nullable: true },
          ],
        },
      ],
    },
  ],
};

// elastic_smoke card subset: analysis_type is workflow-owned.
const ELASTIC_CARD: WorkflowCard = {
  id: "elastic_smoke",
  title: "Elastic smoke test",
  description: "Quasi-static linear-elastic smoke run.",
  ui_status: "primary",
  confidence: "medium",
  strongest_evidence: "demo_backed",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {
    "physics.mechanics.analysis_type": "quasi_static",
    "physics.damage.model": "none",
  },
  knobs: [
    { path: "mesh.file", exposure: "required" },
    { path: "physics.mechanics.analysis_type", exposure: "primary", fixed_value: "quasi_static" },
    { path: "physics.mechanics.formulation", exposure: "primary" },
    { path: "optimization.ti_type", exposure: "advanced" },
    { path: "debug.*", exposure: "expert" },
  ],
  exposure: {
    required: ["mesh.file"],
    primary: ["physics.mechanics.analysis_type", "physics.mechanics.formulation"],
    common: [],
    advanced: ["optimization.ti_type"],
    expert: ["debug.*"],
    hidden: [],
  },
  notes: [],
};

// A custom PFF card exposing pf_type + solver_approach as free selects.
const CUSTOM_PFF_CARD: WorkflowCard = {
  id: "custom_pff",
  title: "Custom PFF",
  description: "Free phase-field damage knobs.",
  ui_status: "primary",
  confidence: "low",
  strongest_evidence: null,
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [
    { path: "physics.mechanics.formulation", exposure: "primary" },
    { path: "physics.damage.pf_type", exposure: "primary" },
    { path: "physics.damage.solver_approach", exposure: "primary" },
  ],
  exposure: {
    required: [],
    primary: [
      "physics.mechanics.formulation",
      "physics.damage.pf_type",
      "physics.damage.solver_approach",
    ],
    common: [],
    advanced: [],
    expert: [],
    hidden: [],
  },
  notes: [],
};

const TYPED_THERMAL_CARD: WorkflowCard = {
  id: "typed_thermal",
  title: "Typed thermal physics",
  description: "Schema-typed thermal controls.",
  ui_status: "candidate",
  confidence: "high",
  strongest_evidence: "schema_backed",
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [
    { path: "physics.thermal.conductivity", exposure: "primary" },
    { path: "physics.thermal.radiation", exposure: "primary" },
    { path: "physics.thermal.source_file", exposure: "advanced" },
  ],
  exposure: {
    required: [],
    primary: ["physics.thermal.conductivity", "physics.thermal.radiation"],
    common: [],
    advanced: ["physics.thermal.source_file"],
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

function makeState(overrides: Partial<WorkflowAppState>): WorkflowAppState {
  return { ...createInitialState(), spec: SPEC, constraints: MANIFEST, uiState: [], ...overrides };
}

function formulationUiState() {
  return [
    {
      pointer: "/physics/mechanics/formulation",
      visible: true,
      enabled: true,
      reason: "",
      state: "supported" as const,
      options: [
        {
          value: "updated_lagrangian",
          available: false,
          state: "unsupported",
          reason: "not planned yet",
          kind: "disabled",
        },
        { value: "total_lagrangian", available: true, state: "supported" },
      ],
    },
  ];
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("physics_step", () => {
  it("renders workflow-owned physics knobs locked and gates enum options via the constraint engine", () => {
    const container = mount();
    const state = makeState({
      workflows: catalog(ELASTIC_CARD),
      workflowId: "elastic_smoke",
      formState: { physics: { mechanics: { analysis_type: "quasi_static" } } },
      uiState: formulationUiState(),
    });

    renderPhysicsStep(state, container);

    // analysis_type is workflow-owned: locked display showing the card's fixed value.
    const locked = container.querySelector(
      "[data-knob='physics.mechanics.analysis_type']"
    );
    expect(locked).not.toBeNull();
    expect(locked!.hasAttribute("data-locked")).toBe(true);
    expect(locked!.querySelector("[data-lock='workflow']")!.textContent).toBe("set by workflow");
    expect(locked!.querySelector("[data-locked-value]")!.textContent).toBe("quasi_static");

    // updated_lagrangian is disabled with the manifest's exact reason.
    const formulation = container.querySelector<HTMLSelectElement>(
      "[data-knob-select='physics.mechanics.formulation']"
    );
    expect(formulation).not.toBeNull();
    const ulOption = Array.from(formulation!.options).find((o) => o.value === "updated_lagrangian")!;
    expect(ulOption.disabled).toBe(true);
    expect(ulOption.textContent).toContain(MANIFEST.disabled_options[0].reason);
    expect(ulOption.textContent).toContain("not planned yet");
    const tlOption = Array.from(formulation!.options).find((o) => o.value === "total_lagrangian")!;
    expect(tlOption.disabled).toBe(false);
  });

  it("physics change updates dependent solver/material visibility via constraint_engine", () => {
    const container = mount();
    const onChange = vi.fn();

    // History approach: the explicit-coupled rule does not fire, so coupled is experimental.
    const formA: FormState = {
      physics: { damage: { solver_approach: "history", pf_type: "coupled" } },
    };
    const stateA = makeState({
      workflows: catalog(CUSTOM_PFF_CARD),
      workflowId: "custom_pff",
      formState: formA,
      uiState: [
        {
          pointer: "/physics/damage/pf_type",
          visible: true,
          enabled: true,
          reason: "",
          state: "supported",
          options: [
            {
              value: "coupled",
              available: true,
              state: "experimental",
              reason: MANIFEST.allowed_options[0].corrects_claim,
              evidence: MANIFEST.allowed_options[0].evidence,
            },
          ],
        },
      ],
    });
    renderPhysicsStep(stateA, container, { onChange });

    const pfTypeKnobA = container.querySelector("[data-knob='physics.damage.pf_type']")!;
    expect(pfTypeKnobA.querySelector("[data-option-state='experimental']")).not.toBeNull();
    expect(pfTypeKnobA.querySelector("[data-option-state='warning']")).toBeNull();

    const approachSelect = container.querySelector<HTMLSelectElement>(
      "[data-knob-select='physics.damage.solver_approach']"
    )!;
    approachSelect.value = "explicit";
    approachSelect.dispatchEvent(new Event("change"));
    expect(onChange).toHaveBeenCalledWith("physics.damage.solver_approach", "explicit");

    // The shell applied the change (asb still unmet); re-render.
    const formB: FormState = {
      physics: {
        mechanics: { analysis_type: "explicit_dynamic" },
        damage: { solver_approach: "explicit", pf_type: "coupled", pf_viscosity_asb: 0 },
      },
    };
    renderPhysicsStep(makeState({
      workflows: catalog(CUSTOM_PFF_CARD),
      workflowId: "custom_pff",
      formState: formB,
      uiState: [
        {
          pointer: "/physics/damage/pf_type",
          visible: true,
          enabled: true,
          reason: "",
          state: "supported",
          options: [
            {
              value: "coupled",
              available: true,
              state: "supported",
              kind: "warning",
              reason: MANIFEST.rules[1].message,
              rule_id: MANIFEST.rules[1].id,
            },
          ],
        },
      ],
    }), container, { onChange });

    // coupled now warns that pf_viscosity_asb is required, with the manifest rule's message.
    const pfTypeKnobB = container.querySelector("[data-knob='physics.damage.pf_type']")!;
    const warnChip = pfTypeKnobB.querySelector("[data-option-state='warning']");
    expect(warnChip).not.toBeNull();
    expect(warnChip!.getAttribute("data-rule-id")).toBe(
      "explicit_coupled_pff_requires_asb_viscosity"
    );
    expect(warnChip!.textContent).toContain(MANIFEST.rules[1].message);
    expect(pfTypeKnobB.querySelector("[data-option-state='experimental']")).toBeNull();
  });

  it("renders an empty state when no workflow is selected", () => {
    const container = mount();
    renderPhysicsStep(makeState({ workflows: catalog(ELASTIC_CARD), workflowId: null }), container);
    expect(container.querySelector("[data-step-empty]")).not.toBeNull();
    expect(container.querySelector("[data-step='physics']")).not.toBeNull();
  });

  it("uses schema-correct numeric, boolean, and path controls without stringifying values", () => {
    const container = mount();
    const onChange = vi.fn();
    renderPhysicsStep(
      makeState({
        workflows: catalog(TYPED_THERMAL_CARD),
        workflowId: "typed_thermal",
        formState: {
          physics: {
            thermal: {
              conductivity: 12.5,
              radiation: false,
              source_file: "/tmp/source.csv",
            },
          },
        },
      }),
      container,
      { onChange }
    );

    const number = container.querySelector<HTMLInputElement>(
      "[data-knob-input='physics.thermal.conductivity']"
    )!;
    expect(number.type).toBe("number");
    expect(number.valueAsNumber).toBe(12.5);
    number.value = "18.75";
    number.dispatchEvent(new Event("change"));
    expect(onChange).toHaveBeenCalledWith("physics.thermal.conductivity", 18.75);

    const toggle = container.querySelector<HTMLInputElement>(
      "[data-knob-input='physics.thermal.radiation']"
    )!;
    expect(toggle.type).toBe("checkbox");
    expect(toggle.getAttribute("role")).toBe("switch");
    toggle.checked = true;
    toggle.dispatchEvent(new Event("change"));
    expect(onChange).toHaveBeenCalledWith("physics.thermal.radiation", true);

    const path = container.querySelector<HTMLInputElement>(
      "[data-knob-input='physics.thermal.source_file']"
    )!;
    expect(path.type).toBe("text");
    expect(path.hasAttribute("data-path-input")).toBe(true);
    expect(path.closest("[data-advanced-drawer]")).not.toBeNull();
  });

  it("shows schema and workflow validation at the matching field", () => {
    const container = mount();
    const message = "Input should be greater than 0";
    renderPhysicsStep(
      makeState({
        workflows: catalog(TYPED_THERMAL_CARD),
        workflowId: "typed_thermal",
        formState: { physics: { thermal: { conductivity: 0 } } },
        schemaValidation: {
          yaml: "",
          errors: [
            {
              loc: ["physics", "thermal", "conductivity"],
              type: "greater_than",
              msg: message,
              input: 0,
            },
          ],
          lessons_hits: [],
          flowtrace: null,
        },
      }),
      container
    );

    expect(
      container.querySelector("[data-physics-validation='physics.thermal.conductivity']")!
        .textContent
    ).toBe(message);
    expect(
      container
        .querySelector("[data-knob-input='physics.thermal.conductivity']")!
        .getAttribute("aria-invalid")
    ).toBe("true");
    expect(
      container.querySelector("[data-field-validation='physics.thermal.conductivity']")!.textContent
    ).toContain("greater than 0");
  });
});
