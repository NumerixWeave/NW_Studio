// Material cards enforce block compatibility (HyperElastic/Plastic exclusive,
// EOS requires Plastic, Cohesive standalone) from the manifest's material-scope
// rules; fixtures are verbatim and assertions read messages from the rule objects.

import { describe, it, expect, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderMaterialsStep } from "../src/workflows/steps/materials_step.ts";
import { createInitialState } from "../src/workflows/workflow_store.ts";
import type {
  ConstraintManifest,
  ConstraintRule,
  FormSpec,
  FormState,
  WorkflowAppState,
  WorkflowCard,
  WorkflowCatalog,
} from "../src/workflows/workflow_types.ts";

const RULE_HYPERELASTIC: ConstraintRule = {
  id: "hyperelastic_plastic_exclusive",
  severity: "error",
  scope: "material",
  when: { HyperElastic: { present: true } },
  requires: { Plastic: { present: false } },
  message:
    "HyperElastic and Plastic are mutually exclusive on one material (HyperElastic is a purely elastic nonlinear material).",
  field_path: "materials[].Plastic",
  source_validator: "_check_hyperelastic_exclusive",
  kind: "rejected",
};

const RULE_EOS: ConstraintRule = {
  id: "eos_requires_plastic",
  severity: "error",
  scope: "material",
  when: { EOS: { present: true } },
  requires: { Plastic: { present: true } },
  message: "EOS requires a Plastic model (e.g. JohnsonCook).",
  field_path: "materials[].Plastic",
  source_validator: "_check_eos_requires_plastic",
  kind: "requires",
};

const RULE_COHESIVE: ConstraintRule = {
  id: "cohesive_excludes_bulk_constitutive",
  severity: "error",
  scope: "material",
  when: { Cohesive: { present: true } },
  requires: {
    Elastic: { present: false },
    Plastic: { present: false },
    EOS: { present: false },
  },
  message:
    "Cohesive is a standalone traction-separation material: it cannot be combined with Elastic, Plastic, or EOS on the same material.",
  field_path: "materials[].Cohesive",
  source_validator: "_check_cohesive_exclusive",
  kind: "rejected",
};

// A numeric-bound material rule, excluded from block compatibility.
const RULE_YIELD_SCATTER: ConstraintRule = {
  id: "yield_scatter_requires_plastic",
  severity: "error",
  scope: "material",
  when: { yield_scatter_std: { gt: 0 } },
  requires: { Plastic: { present: true } },
  message: "yield_scatter_std > 0 requires a Plastic model (it scales the yield surface).",
  field_path: "materials[].Plastic",
  source_validator: "_check_yield_scatter_requires_plastic",
  kind: "requires",
};

// A config-scope rule, also excluded.
const RULE_CONFIG_SCOPE: ConstraintRule = {
  id: "anisotropic_elastic_requires_total_lagrangian",
  severity: "error",
  scope: "config",
  when: { "materials[].Elastic.model": "anisotropic" },
  requires: { "physics.mechanics.formulation": "total_lagrangian" },
  message: "anisotropic requires total_lagrangian",
  field_path: "physics.mechanics.formulation",
  source_validator: "_validate_anisotropic_elastic_requires_total_lagrangian",
  kind: "requires",
};

const MANIFEST: ConstraintManifest = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "a88adde6",
  generated_at: "2026-07-08T17:24:17+00:00",
  validator_currency: { ok: true, checks: [] },
  rules: [RULE_HYPERELASTIC, RULE_EOS, RULE_COHESIVE, RULE_YIELD_SCATTER, RULE_CONFIG_SCOPE],
  disabled_options: [],
  allowed_options: [],
  exposure_levels: [],
};

const CARD: WorkflowCard = {
  id: "materials_wf",
  title: "Materials workflow",
  description: "",
  ui_status: "primary",
  confidence: "medium",
  strongest_evidence: null,
  gate: "",
  gate_satisfied: true,
  seed_configs: [],
  default_patch: {},
  knobs: [{ path: "materials[].Plastic", exposure: "primary" }],
  exposure: {
    required: [],
    primary: ["materials[].Plastic"],
    common: [],
    advanced: [],
    expert: [],
    hidden: [],
  },
  notes: [],
};

const MATERIAL_FORM_SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    {
      name: "materials",
      type: "array",
      items: {
        type: "object",
        model: "MaterialConfig",
        fields: [
          { name: "id", type: "int" },
          { name: "regions", type: "array", items: { type: "int" } },
          { name: "type", type: "str" },
          {
            // tifem-only: owns rho / cp / taylor_quinney; tifft/tipf schemas forbid this key.
            name: "Physical",
            type: "object",
            nullable: true,
            fields: [
              { name: "rho", type: "float", nullable: true },
              { name: "cp", type: "float", nullable: true },
              { name: "taylor_quinney", type: "float", nullable: true },
            ],
          },
          {
            name: "Elastic",
            type: "union",
            nullable: true,
            discriminator: "model",
            variants: {
              isotropic: {
                type: "object",
                fields: [
                  { name: "model", type: "enum", enum: ["isotropic"], default: "isotropic" },
                  { name: "E", type: "float" },
                  { name: "nu", type: "float" },
                  { name: "rho", type: "float", nullable: true },
                ],
              },
            },
          },
          {
            name: "Plastic",
            type: "union",
            nullable: true,
            variants: {
              JohnsonCookParams: {
                type: "object",
                fields: [
                  { name: "A", type: "float" },
                  { name: "B", type: "float" },
                  { name: "n", type: "float" },
                ],
              },
              PowerLawSimpleParams: {
                type: "object",
                fields: [
                  { name: "sigma0", type: "float" },
                  { name: "K", type: "float" },
                  { name: "n", type: "float" },
                ],
              },
            },
          },
          {
            name: "Thermal",
            type: "object",
            nullable: true,
            fields: [
              { name: "specific_heat", type: "float", nullable: true },
              { name: "conductivity", type: "float", nullable: true },
            ],
          },
        ],
      },
    },
  ],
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

function makeState(formState: FormState): WorkflowAppState {
  return {
    ...createInitialState(),
    constraints: MANIFEST,
    workflows: catalog(CARD),
    workflowId: "materials_wf",
    formState,
  };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

function block(container: HTMLElement, index: number, name: string): HTMLElement | null {
  return container.querySelector(`[data-material-card='${index}'] [data-block='${name}']`);
}

describe("materials_step", () => {
  it("material card enforces block compatibility (HyperElastic⊕Plastic, EOS→Plastic, Cohesive standalone)", () => {
    // HyperElastic present: Plastic cannot be added.
    let container = mount();
    renderMaterialsStep(makeState({ materials: [{ HyperElastic: { model: "neo_hookean" } }] }), container);
    const plasticVsHyper = block(container, 0, "Plastic")!;
    expect(plasticVsHyper.getAttribute("data-block-state")).toBe("incompatible");
    expect(plasticVsHyper.getAttribute("data-rule-id")).toBe(RULE_HYPERELASTIC.id);
    expect(plasticVsHyper.title).toBe(RULE_HYPERELASTIC.message);
    expect(
      plasticVsHyper.querySelector<HTMLInputElement>("[data-block-toggle='Plastic']")!.disabled
    ).toBe(true);

    // EOS present without Plastic: Plastic is required.
    container = mount();
    renderMaterialsStep(makeState({ materials: [{ EOS: { gamma: 2 } }] }), container);
    const plasticVsEos = block(container, 0, "Plastic")!;
    expect(plasticVsEos.getAttribute("data-block-state")).toBe("required");
    const requiresWarn = container.querySelector("[data-block-requires='Plastic']")!;
    expect(requiresWarn).not.toBeNull();
    expect(requiresWarn.getAttribute("data-rule-id")).toBe(RULE_EOS.id);
    expect(requiresWarn.textContent).toBe(RULE_EOS.message);

    // Cohesive present: Elastic/Plastic/EOS are incompatible.
    container = mount();
    renderMaterialsStep(makeState({ materials: [{ Cohesive: { Gc: 100 } }] }), container);
    for (const bulk of ["Elastic", "Plastic", "EOS"]) {
      const b = block(container, 0, bulk)!;
      expect(b.getAttribute("data-block-state")).toBe("incompatible");
      expect(b.getAttribute("data-rule-id")).toBe(RULE_COHESIVE.id);
      expect(b.title).toBe(RULE_COHESIVE.message);
    }
    expect(block(container, 0, "Cohesive")!.getAttribute("data-block-state")).toBe("present");
  });

  it("both blocks of a live HyperElastic+Plastic pairing read 'conflict' with the manifest message", () => {
    const container = mount();
    renderMaterialsStep(
      makeState({ materials: [{ HyperElastic: { model: "neo_hookean" }, Plastic: { sigma_y: 250 } }] }),
      container
    );
    for (const name of ["HyperElastic", "Plastic"]) {
      const b = block(container, 0, name)!;
      expect(b.getAttribute("data-block-state")).toBe("conflict");
      expect(b.getAttribute("data-rule-id")).toBe(RULE_HYPERELASTIC.id);
    }
  });

  it("the compat legend lists ONLY the material block-presence rules (no yield-scatter, no config-scope)", () => {
    const container = mount();
    renderMaterialsStep(makeState({ materials: [{ Elastic: { E: 1 } }] }), container);
    const legend = container.querySelector("[data-block-compat-rules]")!;
    const ids = Array.from(legend.querySelectorAll("[data-compat-rule]")).map((e) =>
      e.getAttribute("data-compat-rule")
    );
    expect(ids).toEqual([RULE_HYPERELASTIC.id, RULE_EOS.id, RULE_COHESIVE.id]);
    expect(ids).not.toContain(RULE_YIELD_SCATTER.id);
    expect(ids).not.toContain(RULE_CONFIG_SCOPE.id);
  });

  it("renders a no-materials note (still with the compat legend) when the form has no materials", () => {
    const container = mount();
    renderMaterialsStep(makeState({}), container);
    expect(container.querySelector("[data-materials-empty]")).not.toBeNull();
    expect(container.querySelector("[data-block-compat-rules]")).not.toBeNull();
    expect(container.querySelector("[data-material-card]")).toBeNull();
  });

  it("uses a searchable master/detail view for multiple real material blocks", () => {
    const container = mount();
    renderMaterialsStep(
      makeState({
        materials: [
          { id: "steel", regions: [1, 2], Elastic: { E: 210e9, nu: 0.3 } },
          {
            id: "copper",
            regions: [3],
            Elastic: { E: 120e9, nu: 0.34 },
            Plastic: { A: 90e6, n: 0.31 },
            Thermal: { conductivity: 400 },
          },
        ],
      }),
      container
    );

    const items = container.querySelectorAll<HTMLButtonElement>("[data-material-select]");
    expect(items).toHaveLength(2);
    expect(items[0].getAttribute("aria-selected")).toBe("true");
    expect(container.querySelector<HTMLElement>("[data-material-card='1']")!.hidden).toBe(true);

    items[1].click();
    expect(container.dataset["materialSelection"]).toBe("1");
    expect(container.querySelector<HTMLElement>("[data-material-card='1']")!.hidden).toBe(false);
    expect(container.querySelector("[data-material-card='1'] [data-model-block='Thermal']"))
      .not.toBeNull();
    expect(
      container.querySelector("[data-material-card='1'] [data-model-block='Plastic']")!.textContent
    ).toContain("90000000");

    const search = container.querySelector<HTMLInputElement>(".materials-search")!;
    search.value = "copper";
    search.dispatchEvent(new Event("input"));
    expect(items[0].hidden).toBe(true);
    expect(items[1].hidden).toBe(false);
  });

  it("keeps the selected material across a same-container rerender and shows validation", () => {
    const container = mount();
    const state = makeState({
      materials: [
        { id: "steel", Elastic: { E: 210e9 } },
        { id: "cohesive", Cohesive: { stiffness: -1 } },
      ],
    });
    state.schemaValidation = {
      yaml: "",
      lessons_hits: [],
      flowtrace: null,
      errors: [
        {
          loc: ["materials", 1, "Cohesive", "stiffness"],
          type: "greater_than",
          msg: "must be greater than zero",
          input: -1,
        },
      ],
    };

    renderMaterialsStep(state, container);
    container.querySelector<HTMLButtonElement>("[data-material-select='1']")!.click();
    renderMaterialsStep(state, container);

    expect(container.querySelector<HTMLElement>("[data-material-card='1']")!.hidden).toBe(false);
    expect(container.querySelector("[data-material-validation='1']")!.textContent).toContain(
      "greater than zero"
    );
  });

  it("edits material behavior, model selection, and schema-backed parameters", () => {
    const container = mount();
    const state = makeState({
      materials: [{ id: 1, regions: [], Elastic: {}, Plastic: {} }],
    });
    state.spec = MATERIAL_FORM_SPEC;
    const onMaterialChange = vi.fn();

    renderMaterialsStep(state, container, { onMaterialChange });

    // Rendering the discriminated Elastic editor is observational.
    expect((state.formState.materials as FormState[])[0].Elastic).toEqual({});
    expect(block(container, 0, "Thermal")?.dataset["blockState"]).toBe("available");

    const behavior = container.querySelector<HTMLInputElement>('[data-path="type"]')!;
    expect(behavior).not.toBeNull();
    behavior.value = "PowerLawSimp";
    behavior.dispatchEvent(new Event("input"));

    const plasticModel = container.querySelector<HTMLSelectElement>(
      '[data-union-tag="Plastic"]'
    )!;
    expect([...plasticModel.options].map((option) => option.value)).toEqual([
      "JohnsonCookParams",
      "PowerLawSimpleParams",
    ]);
    plasticModel.value = "PowerLawSimpleParams";
    plasticModel.dispatchEvent(new Event("change"));

    const hardening = container.querySelector<HTMLInputElement>('[data-path="Plastic/K"]')!;
    expect(hardening).not.toBeNull();
    hardening.value = "500000000";
    hardening.dispatchEvent(new Event("input"));

    const material = (state.formState.materials as FormState[])[0];
    expect(material.type).toBe("PowerLawSimp");
    expect((material.Plastic as FormState).K).toBe(500000000);
    expect(onMaterialChange).toHaveBeenCalled();
  });
});
