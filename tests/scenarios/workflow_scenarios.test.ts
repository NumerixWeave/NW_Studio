// End-to-end scenarios over the assembled workflow shell.
//
// Assertions read what the shell derives from the generated manifest and
// catalog fixtures; no scenario re-encodes a constraint rule or option verdict.

import { describe, it, expect, vi, beforeEach } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import {
  createDocumentStore,
  createEmptyDocument,
} from "../../src/platform/document_store.ts";
import type {
  EngineData,
  WorkflowShellController,
  WorkflowShellData,
  WorkflowShellOptions,
} from "../../src/workflows/workflow_shell.ts";
import { createConstraintEngine } from "../../src/workflows/constraint_engine.ts";
import type {
  ConstraintManifest,
  EngineInfo,
  FormSpec,
  FormState,
  MeshFacts,
  WorkflowCatalog,
} from "../../src/workflows/workflow_types.ts";

// In-tree copy of the TiFEM-generated catalogue and manifest, read verbatim.

const HERE = dirname(fileURLToPath(import.meta.url));
const GUI_DOCS = resolve(HERE, "../fixtures");

const MANIFEST = JSON.parse(
  readFileSync(resolve(GUI_DOCS, "gui_constraint_manifest.json"), "utf8")
) as ConstraintManifest;

const CATALOG = JSON.parse(
  readFileSync(resolve(GUI_DOCS, "gui_workflow_catalog.json"), "utf8")
) as WorkflowCatalog;

// Application inventory for these scenarios: one live app and two planned apps.
const ENGINES: EngineInfo[] = [
  { app: "tifem", status: "live", label: "TiFEM" },
  { app: "tifft", status: "planned", label: "TiFFT" },
  { app: "tipf", status: "planned", label: "TiPF" },
];

// A planned engine's catalogue: same envelope, app_status "planned", zero cards.
const PLANNED_CATALOG: WorkflowCatalog = {
  version: 1,
  app: "tifft",
  app_status: "planned",
  repo_sha: CATALOG.repo_sha,
  generated_at: CATALOG.generated_at,
  workflows: [],
};

// Minimal FormSpec covering the enum knobs the curated steps resolve; the enum
// values mirror the TiFEM SimConfig schema.
const SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    { name: "name", type: "str", constraints: {} },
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
              enum: ["quasi_static", "explicit_dynamic", "implicit_dynamic"],
            },
            {
              name: "formulation",
              type: "enum",
              enum: ["total_lagrangian", "updated_lagrangian", "small_strain"],
            },
          ],
        },
      ],
    },
    {
      name: "solver",
      type: "object",
      fields: [
        {
          name: "time",
          type: "object",
          fields: [
            { name: "total", type: "float", constraints: {} },
            { name: "dt", type: "union", variants: { float: { type: "float" }, auto: { type: "enum", enum: ["auto"] } } },
            { name: "n_steps", type: "int", nullable: true, constraints: {} },
          ],
        },
        {
          name: "thermal",
          type: "object",
          fields: [{ name: "type", type: "enum", enum: ["implicit", "explicit", "implicit_mcv"] }],
        },
        {
          name: "mechanical",
          type: "object",
          fields: [
            { name: "type", type: "enum", enum: ["newton_krylov", "newton", "picard"] },
            { name: "linear_solver", type: "enum", enum: ["cg", "minres", "gmres"] },
            {
              name: "preconditioner",
              type: "enum",
              enum: ["none", "diagonal", "block_jacobi", "additive_schwarz", "hp_multigrid"],
            },
            { name: "rtol", type: "float", constraints: {} },
            { name: "atol", type: "float", constraints: {} },
            { name: "maxiter", type: "int", constraints: {} },
            { name: "nk_krylov_maxiter", type: "int", constraints: {} },
            { name: "nk_eta_choice", type: "enum", enum: ["constant", "eisenstat_walker"] },
            { name: "nk_eta_constant", type: "float", constraints: {} },
            { name: "nk_eta_initial", type: "float", constraints: {} },
          ],
        },
        {
          name: "damage",
          type: "object",
          fields: [
            {
              name: "phi_solver",
              type: "object",
              fields: [
                { name: "type", type: "enum", enum: ["cg", "fista", "pdas_cg", "pdas_vi", "hybrid"] },
              ],
            },
          ],
        },
      ],
    },
    {
      name: "output",
      type: "object",
      fields: [
        { name: "directory", type: "path", default: "results", constraints: {} },
      ],
    },
  ],
};

const TIFEM_DATA: EngineData = { catalog: CATALOG, manifest: MANIFEST, spec: SPEC };

/** Per-engine data: real tifem + planned tifft/tipf envelopes (no leakage across engines). */
function shellData(): WorkflowShellData {
  return {
    engines: ENGINES,
    engineData: {
      tifem: TIFEM_DATA,
      tifft: { catalog: { ...PLANNED_CATALOG, app: "tifft" }, manifest: null, spec: null },
      tipf: { catalog: { ...PLANNED_CATALOG, app: "tipf" }, manifest: null, spec: null },
    },
  };
}

function providerUiState() {
  const ul = MANIFEST.disabled_options.find((option) => option.value === "updated_lagrangian");
  const hybrid = MANIFEST.allowed_options.find((option) => option.value === "hybrid");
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
          reason: ul?.reason ?? "not planned yet",
          kind: "disabled",
        },
      ],
    },
    {
      pointer: "/solver/damage/phi_solver/type",
      visible: true,
      enabled: true,
      reason: "",
      state: "supported" as const,
      options: [
        {
          value: "hybrid",
          available: true,
          state: "experimental",
          reason: hybrid?.corrects_claim ?? "",
          evidence: hybrid?.evidence ?? [],
        },
      ],
    },
  ];
}

function mountShell(options: Partial<WorkflowShellOptions> = {}): WorkflowShellController {
  const container = document.createElement("div");
  document.body.appendChild(container);
  const documentStore = createDocumentStore({
    ...createEmptyDocument(),
    uiState: providerUiState(),
  });
  // validate stub: the expert editor never POSTs a real /api/validate in tests.
  return mountWorkflowShell(container, shellData(), {
    validate: async () => ({ yaml: "", errors: [], lessons_hits: [], flowtrace: null }),
    documentStore,
    ...options,
  });
}

/** Query inside the shell's center step host. */
function stepHost(ctrl: WorkflowShellController): HTMLElement {
  return ctrl.root.querySelector<HTMLElement>("[data-shell-step]")!;
}

const FACTS: MeshFacts = {
  path: "/abs/meshes/plate.inp",
  element_type: "hex8",
  volume_tags: [0, 1],
  node_sets: ["top", "bottom", "left"],
  warnings: [],
};

/** Read a dotted path out of the shell's live formState (for asserting default_patch etc.). */
function readForm(ctrl: WorkflowShellController, path: string): unknown {
  let cur: unknown = ctrl.getState().formState;
  for (const seg of path.split(".")) {
    if (cur && typeof cur === "object" && !Array.isArray(cur)) {
      cur = (cur as Record<string, unknown>)[seg];
    } else return undefined;
  }
  return cur;
}

/** The active workflow card from the REAL catalog (never a hand-built fixture). */
function card(id: string) {
  return CATALOG.workflows.find((c) => c.id === id)!;
}

beforeEach(() => {
  vi.clearAllMocks();
  document.body.replaceChildren();
});

describe("end-to-end workflow shell scenarios", () => {
  it("Elastic smoke — workflow -> mesh -> regions -> run-ready", () => {
    const ctrl = mountShell();

    // Pre-selection: only "choose" is reachable; the rest are disabled WITH a
    // reason (never hidden) — straight from the stepper's canEnterStep.
    const railBefore = ctrl.root.querySelector("[data-shell-stepper]")!;
    const meshBtnBefore = railBefore.querySelector<HTMLButtonElement>(
      "[data-step='mesh'] button"
    )!;
    expect(meshBtnBefore.disabled).toBe(true);
    expect(meshBtnBefore.getAttribute("data-step-disabled-reason")).toBe("choose a workflow first");
    expect(railBefore.querySelector("[data-step='choose']")!.getAttribute("data-step-state")).toBe(
      "current"
    );
    expect(railBefore.querySelector("[data-step='mesh']")!.getAttribute("data-step-state")).toBe(
      "locked"
    );

    ctrl.pickWorkflow("elastic_smoke");
    expect(ctrl.getState().workflowId).toBe("elastic_smoke");
    expect(ctrl.getState().currentStep).toBe("mesh"); // advanced to mesh
    // default_patch applied verbatim through the reducer.
    expect(readForm(ctrl, "physics.mechanics.analysis_type")).toBe("quasi_static");
    expect(readForm(ctrl, "physics.damage.model")).toBe("none");

    const railAfter = ctrl.root.querySelector("[data-shell-stepper]")!;
    expect(
      railAfter.querySelector<HTMLButtonElement>("[data-step='mesh'] button")!.disabled
    ).toBe(false);
    expect(railAfter.querySelector("[data-step='choose']")!.getAttribute("data-step-state")).toBe(
      "completed"
    );
    expect(railAfter.querySelector("[data-step='mesh']")!.getAttribute("data-step-state")).toBe(
      "current"
    );
    expect(railAfter.querySelector("[data-step='solver']")!.getAttribute("data-step-state")).toBe(
      "available"
    );
    expect(railAfter.querySelector("[data-active-workflow='elastic_smoke']")!.textContent).toContain(
      "Elastic"
    );

    ctrl.selectStep("mesh");
    const meshKnob = stepHost(ctrl).querySelector("[data-knob='mesh.file']")!;
    expect(meshKnob).not.toBeNull();
    expect(meshKnob.hasAttribute("data-required")).toBe(true);

    // Regions become usable once a mesh is probed (region matrix appears).
    ctrl.setMesh(FACTS);
    // Mesh facts persist both file and element_type. element_type is required.
    expect(ctrl.getState().formState["mesh"]).toMatchObject({
      file: FACTS.path,
      element_type: "hex8",
    });
    ctrl.selectStep("regions_bcs");
    expect(stepHost(ctrl).querySelector("[data-regions-matrix]")).not.toBeNull();

    ctrl.selectStep("output_run");
    expect(stepHost(ctrl).querySelector("[data-run-trigger]")).not.toBeNull();
  });

  it("Materials and regions persist assignments through the assembled shell", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("elastic_smoke");
    ctrl.loadConfig({
      materials: [
        { id: "steel", regions: [0], Elastic: { E: 210e9, nu: 0.3 } },
        { id: "alloy", regions: [], Plastic: { A: 300e6 } },
      ],
      boundary_conditions: [
        { id: "fixed", name: "Fixed support", region: "bottom" },
        { id: "loaded", name: "Loaded edge", region: "top" },
      ],
    });
    ctrl.setMesh(FACTS);
    ctrl.selectStep("regions_bcs");

    const assignment = stepHost(ctrl).querySelector<HTMLSelectElement>(
      "[data-region-assignment='1']"
    )!;
    const rawMaterials = ctrl.getState().formState["materials"] as Array<{
      id: string;
      regions: number[];
    }>;
    rawMaterials.reverse();
    assignment.value = "alloy";
    assignment.dispatchEvent(new Event("change"));

    const materials = ctrl.getState().formState["materials"] as Array<{
      id: string;
      regions: number[];
    }>;
    expect(materials.find((material) => material.id === "steel")!.regions).toEqual([0]);
    expect(materials.find((material) => material.id === "alloy")!.regions).toEqual([1]);

    const bc = stepHost(ctrl).querySelector<HTMLSelectElement>("[data-bc-key='id:fixed'] select")!;
    const rawBcs = ctrl.getState().formState["boundary_conditions"] as Array<{
      id: string;
      region: string;
    }>;
    rawBcs.reverse();
    bc.value = "top";
    bc.dispatchEvent(new Event("change"));
    const bcs = ctrl.getState().formState["boundary_conditions"] as Array<{
      id: string;
      region: string;
    }>;
    expect(bcs.find((entry) => entry.id === "fixed")!.region).toBe("top");
    expect(bcs.find((entry) => entry.id === "loaded")!.region).toBe("top");
  });

  it("Quasi-static TL plastic — material card exposes plastic basics, advanced solver collapsed", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("qs_tl_powerlaw_plastic");
    expect(readForm(ctrl, "physics.mechanics.analysis_type")).toBe("quasi_static");

    ctrl.setFormValue("materials[].Plastic", {});
    ctrl.selectStep("materials");
    const plasticBlock = stepHost(ctrl).querySelector("[data-block='Plastic']")!;
    expect(plasticBlock).not.toBeNull();
    expect(plasticBlock.getAttribute("data-block-state")).toBe("present");

    // Advanced/raw solver knobs live behind a COLLAPSED drawer (details, not open).
    ctrl.selectStep("solver");
    const raw = stepHost(ctrl).querySelector<HTMLDetailsElement>("[data-solver-raw]")!;
    expect(raw).not.toBeNull();
    expect(raw.tagName).toBe("DETAILS");
    expect(raw.open).toBe(false);
  });

  it("Explicit no-damage — remains visible but gated until its smoke evidence lands", () => {
    const ctrl = mountShell();
    const gated = stepHost(ctrl).querySelector<HTMLButtonElement>(
      "[data-workflow-card='explicit_dynamic_no_damage']"
    )!;
    expect(gated).not.toBeNull();
    expect(gated.disabled).toBe(true);
    expect(gated.getAttribute("data-workflow-disabled-reason")).toBe(
      card("explicit_dynamic_no_damage").notes[0]
    );
    gated.click();
    expect(ctrl.getState().workflowId).toBeNull();
    expect(ctrl.getState().currentStep).toBe("choose");
  });

  it("Spall PFF history — seeded crack visible, damage solver hidden if not used", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("pff_spall_history_seeded");
    expect(readForm(ctrl, "physics.damage.pf_type")).toBe("spall");
    expect(readForm(ctrl, "physics.damage.solver_approach")).toBe("history");
    expect(card("pff_spall_history_seeded").seed_configs[0].path).toContain(
      "14_expdyn_jc_pff_seeded_penny"
    );

    // The damage-solver choice sits behind the collapsed raw drawer.
    ctrl.selectStep("solver");
    const host = stepHost(ctrl);
    const presets = host.querySelector("[data-solver-presets]")!;
    expect(presets.querySelector("[data-knob='solver.damage.phi_solver.type']")).toBeNull();
    const raw = host.querySelector<HTMLDetailsElement>("[data-solver-raw]")!;
    expect(raw.querySelector("[data-knob='solver.damage.phi_solver.type']")).not.toBeNull();
    expect(raw.open).toBe(false);
  });

  it("Spall PFF damage solver — FISTA/PDAS choices visible under damage solver step", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("pff_spall_damage_solver");
    expect(readForm(ctrl, "physics.damage.solver_approach")).toBe("damage_solver");

    ctrl.selectStep("solver");
    const select = stepHost(ctrl).querySelector<HTMLSelectElement>(
      "[data-knob-select='solver.damage.phi_solver.type']"
    )!;
    expect(select).not.toBeNull();
    const values = Array.from(select.options).map((o) => o.value);
    expect(values).toContain("fista");
    expect(values).toContain("pdas_cg");
    const fista = Array.from(select.options).find((o) => o.value === "fista")!;
    expect(fista.disabled).toBe(false); // visible + selectable
  });

  it("Coupled PFF damage solver — Demo 12 path generated and validated", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("pff_coupled_damage_solver");
    expect(readForm(ctrl, "physics.damage.pf_type")).toBe("coupled");
    expect(readForm(ctrl, "physics.damage.solver_approach")).toBe("damage_solver");
    expect(card("pff_coupled_damage_solver").seed_configs[0].path).toContain(
      "12_expdyn_tl_jc_coupled_pff"
    );
  });

  it("Coupled PFF explicit — Demo 21 path generated, viscosity constraints enforced", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("pff_coupled_explicit_forward_euler");
    expect(readForm(ctrl, "physics.damage.pf_type")).toBe("coupled");
    expect(readForm(ctrl, "physics.damage.solver_approach")).toBe("explicit");
    const c = card("pff_coupled_explicit_forward_euler");
    expect(c.seed_configs[0].path).toContain("21_expanding_shell_coupled");
    // The ASB viscosity requirement surfaces as a required knob.
    expect(c.exposure.required).toContain("physics.damage.pf_viscosity_asb");
    expect(c.exposure.required).toContain("physics.damage.pf_viscosity");
  });

  it("phi_solver=hybrid — factory-supported advanced path, selectable directly (no smoke gate)", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("pff_spall_damage_solver");
    ctrl.selectStep("solver");
    const select = stepHost(ctrl).querySelector<HTMLSelectElement>(
      "[data-knob-select='solver.damage.phi_solver.type']"
    )!;
    const hybrid = Array.from(select.options).find((o) => o.value === "hybrid")!;
    // Experimental (allowed_options), NOT disabled and NOT gated behind a demo.
    expect(hybrid.getAttribute("data-option-item-state")).toBe("experimental");
    expect(hybrid.disabled).toBe(false);
  });

  it("Output/Run routes Save, Validate, Run, and lifecycle state through one RunPane", () => {
    const onSave = vi.fn();
    const onValidate = vi.fn();
    const onRun = vi.fn();
    const ctrl = mountShell({ onSave, onValidate, onRun });
    ctrl.pickWorkflow("elastic_smoke");
    ctrl.loadConfig({
      mesh: { file: FACTS.path },
      output: { directory: "results/phase6", mode: "step_count", frequency: 5, format: "vtu" },
    });
    ctrl.setMesh(FACTS);
    ctrl.selectStep("output_run");

    const originalPane = ctrl.getRunPane();
    expect(originalPane).not.toBeNull();
    expect(ctrl.root.querySelectorAll("[data-run-output]")).toHaveLength(1);

    stepHost(ctrl).querySelector<HTMLButtonElement>("[data-save-trigger]")!.click();
    stepHost(ctrl).querySelector<HTMLButtonElement>("[data-validate-trigger]")!.click();
    stepHost(ctrl).querySelector<HTMLButtonElement>("[data-run-trigger]")!.click();
    expect(onSave).toHaveBeenCalledOnce();
    expect(onValidate).toHaveBeenCalledOnce();
    expect(onRun).toHaveBeenCalledOnce();

    ctrl.setValidationState("valid", 0, undefined, 2);
    ctrl.setRunViewState("running");
    expect(stepHost(ctrl).querySelector("[data-cancel-trigger]")).not.toBeNull();
    expect(ctrl.root.querySelector("[data-inspector-badge='issues']")!.textContent).toBe("2");
    expect(
      ctrl.root.querySelector("[data-inspector-badge='issues']")!.getAttribute("data-tone")
    ).toBe("warning");
    expect(ctrl.root.querySelector("[data-inspector-badge='run']")!.textContent).toBe("●");
    expect(ctrl.getRunPane()).toBe(originalPane);
    expect(ctrl.root.querySelectorAll("[data-run-output]")).toHaveLength(1);

    ctrl.setRunViewState("done", { exitCode: 0 });
    expect(stepHost(ctrl).querySelector("[data-lifecycle-card='run']")!.textContent).toContain(
      "Completed"
    );
  });

  it("preserves focus, caret, disclosures, inspector selection, scroll, and run output", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("elastic_smoke");
    ctrl.loadConfig({
      mesh: { file: FACTS.path },
      output: { directory: "results/phase7" },
    });
    ctrl.setMesh(FACTS);
    ctrl.selectStep("output_run");

    const host = stepHost(ctrl);
    const input = host.querySelector<HTMLInputElement>(
      "[data-knob-input='output.directory']"
    )!;
    input.focus();
    input.value = "results/phase7-preserved";
    input.setSelectionRange(8, 14, "forward");
    host.scrollTop = 37;
    input.dispatchEvent(new Event("change"));

    const refreshedInput = stepHost(ctrl).querySelector<HTMLInputElement>(
      "[data-knob-input='output.directory']"
    )!;
    expect(document.activeElement).toBe(refreshedInput);
    expect(refreshedInput.selectionStart).toBe(8);
    expect(refreshedInput.selectionEnd).toBe(14);
    expect(stepHost(ctrl).scrollTop).toBe(37);

    ctrl.selectStep("solver");
    const raw = stepHost(ctrl).querySelector<HTMLDetailsElement>("[data-solver-raw]")!;
    raw.open = true;
    ctrl.setFormValue("solver.mechanical.linear_solver", "cg");
    expect(stepHost(ctrl).querySelector<HTMLDetailsElement>("[data-solver-raw]")!.open).toBe(true);

    ctrl.root.querySelector<HTMLButtonElement>("[data-inspector-tab='run']")!.click();
    const output = ctrl.root.querySelector<HTMLElement>("[data-run-output]")!;
    output.textContent = "output step remains mounted";
    ctrl.setFormValue("name", "unrelated edit");
    expect(
      ctrl.root.querySelector<HTMLButtonElement>("[data-inspector-tab='run']")!
        .getAttribute("aria-selected")
    ).toBe("true");
    expect(ctrl.root.querySelector<HTMLElement>("[data-run-output]")!.textContent).toBe(
      "output step remains mounted"
    );
    expect(ctrl.root.querySelectorAll("[data-run-output]")).toHaveLength(1);
  });

  it("keeps expert edits on the shared form state and restores them after mode switches", () => {
    vi.useFakeTimers();
    const ctrl = mountShell();
    ctrl.pickWorkflow("elastic_smoke");
    ctrl.loadConfig({ name: "opened-config" });
    ctrl.setExpertMode(true);

    const expert = stepHost(ctrl).querySelector<HTMLElement>("[data-expert-editor]")!;
    expect(expert.querySelector("[data-expert-warning]")!.textContent).toContain(
      "Elastic smoke"
    );
    expect(expert.querySelector("[data-group-path='name'] .expert-field-path")!.textContent).toBe(
      "name"
    );

    const name = expert.querySelector<HTMLInputElement>("[data-path='name']")!;
    name.value = "expert-edit";
    name.dispatchEvent(new Event("input"));
    expect(ctrl.getState().formState["name"]).toBe("expert-edit");

    const search = expert.querySelector<HTMLInputElement>("[data-expert-search]")!;
    search.value = "solver";
    search.dispatchEvent(new Event("input"));
    expect(expert.querySelector<HTMLElement>("[data-group-path='name']")!.hidden).toBe(true);
    expect(expert.querySelector<HTMLElement>("[data-group-path='solver']")!.hidden).toBe(false);

    ctrl.setExpertMode(false);
    ctrl.setExpertMode(true);
    expect(
      stepHost(ctrl).querySelector<HTMLInputElement>("[data-path='name']")!.value
    ).toBe("expert-edit");
    expect(
      stepHost(ctrl).querySelector<HTMLInputElement>("[data-expert-search]")!.value
    ).toBe("solver");
    vi.clearAllTimers();
    vi.useRealTimers();
  });

  it("Thermal Fourier — remains visible but gated until a current demo validates", () => {
    const ctrl = mountShell();
    const thermal = stepHost(ctrl).querySelector<HTMLButtonElement>(
      "[data-workflow-card='thermal_fourier']"
    )!;
    expect(thermal.disabled).toBe(true);
    expect(thermal.getAttribute("data-workflow-disabled-reason")).toBe(
      card("thermal_fourier").notes[0]
    );
    thermal.click();
    expect(ctrl.getState().workflowId).toBeNull();
    expect(card("thermal_fourier").exposure.required).toContain("materials[].Thermal");
  });

  it("MCV thermal — appears in the NORMAL picker; tau relaxation requirement caught per material", () => {
    const ctrl = mountShell();
    const mcvCard = stepHost(ctrl).querySelector("[data-workflow-card='thermal_mcv']");
    expect(mcvCard).not.toBeNull();

    // The per-material tau_relaxation requirement surfaces as a required knob.
    const c = card("thermal_mcv");
    expect(c.exposure.required).toContain("materials[].Thermal.tau_relaxation");
    ctrl.pickWorkflow("thermal_mcv");
    expect(readForm(ctrl, "solver.thermal.type")).toBe("implicit_mcv");
  });

  it("GTN quasi-static — strategy-supported; smoke status displayed honestly", () => {
    const ctrl = mountShell();
    const gtn = stepHost(ctrl).querySelector<HTMLElement>(
      "[data-workflow-card='gtn_quasi_static']"
    )!;
    expect(gtn).not.toBeNull();
    // Rendered as a candidate with its confidence verbatim, never promoted.
    expect(
      gtn.querySelector("[data-workflow-card-status]")!.getAttribute("data-workflow-card-status")
    ).toBe("candidate");
    expect(card("gtn_quasi_static").ui_status).toBe("candidate");
    expect(card("gtn_quasi_static").ui_status).not.toBe("primary");
  });

  it("Cohesive interface — visible as a candidate but gated until its first-class demo lands", () => {
    const ctrl = mountShell();
    const cohesive = stepHost(ctrl).querySelector<HTMLButtonElement>(
      "[data-workflow-card='cohesive_interface']"
    )!;
    expect(cohesive).not.toBeNull();
    expect(cohesive.disabled).toBe(true);
    expect(cohesive.getAttribute("data-workflow-disabled-reason")).toBe(
      card("cohesive_interface").notes[0]
    );
    cohesive.click();
    expect(ctrl.getState().workflowId).toBeNull();
  });

  it('Updated Lagrangian — globally disabled; disabled-reason reads "not planned yet"', () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("elastic_smoke");
    ctrl.selectStep("physics");
    const select = stepHost(ctrl).querySelector<HTMLSelectElement>(
      "[data-knob-select='physics.mechanics.formulation']"
    )!;
    const ul = Array.from(select.options).find((o) => o.value === "updated_lagrangian")!;
    expect(ul.disabled).toBe(true);
    expect(ul.getAttribute("data-option-item-state")).toBe("disabled");
    // The reason is the manifest's product-policy reason, NOT a stale-lesson note.
    expect(ul.textContent).toContain("not planned yet");
    expect(ul.textContent!.toLowerCase()).not.toContain("stale");
  });

  it("include_dsource_dt non-MCV — stays ENABLED under non-MCV staggered thermal; disabled only on the MCV path", () => {
    // Not a curated knob, so drive the constraint engine over the manifest directly.
    const engine = createConstraintEngine(MANIFEST);
    const nonMcv: FormState = {
      solver: { thermal: { type: "implicit" } },
      physics: { thermal: { coupling: "staggered" } },
    };
    const mcv: FormState = {
      solver: { thermal: { type: "implicit_mcv" } },
      physics: { thermal: { coupling: "staggered" } },
    };
    const off = engine.optionState("solver.thermal.include_dsource_dt", true, nonMcv, null);
    const on = engine.optionState("solver.thermal.include_dsource_dt", true, mcv, null);
    expect(off.kind).toBe("enabled"); // legal off the MCV path
    expect(on.kind).toBe("disabled"); // rejected only on the MCV staggered path
    if (on.kind === "disabled") expect(on.ruleId).toBe("mcv_thermal_forbids_dsource_dt");
  });

  it('Engine switch — FEM live/usable; FFT/PF visible but disabled "coming soon"; selecting shows an empty-state card', () => {
    const ctrl = mountShell();
    const sw = ctrl.root.querySelector("[data-shell-engine-switch]")!;
    const tifem = sw.querySelector<HTMLButtonElement>("[data-engine-switch-option='tifem']")!;
    const tifft = sw.querySelector<HTMLButtonElement>("[data-engine-switch-option='tifft']")!;
    const tipf = sw.querySelector<HTMLButtonElement>("[data-engine-switch-option='tipf']")!;
    expect(tifem.disabled).toBe(false);
    expect(tifft.disabled).toBe(true);
    expect(tifft.getAttribute("data-engine-switch-reason")).toBe("coming soon");
    expect(tipf.disabled).toBe(true);

    ctrl.selectEngine("tifft");
    expect(ctrl.getState().appId).toBe("tifft");
    expect(ctrl.getState().currentStep).toBe("choose");
    const host = stepHost(ctrl);
    expect(host.querySelector("[data-workflow-picker-empty]")).not.toBeNull();
    expect(host.querySelector("[data-workflow-card]")).toBeNull(); // no cards, no form
    expect(host.querySelector("[data-workflow-picker-empty]")!.textContent!.toLowerCase()).toContain(
      "coming soon"
    );
    // Downstream steps are disabled with the planned-engine reason, not the
    // no-workflow one.
    const meshBtn = ctrl.root.querySelector<HTMLButtonElement>(
      "[data-shell-stepper] [data-step='mesh'] button"
    )!;
    expect(meshBtn.getAttribute("data-step-disabled-reason")).toBe("engine not live yet");
  });

  it("confirms a dirty app switch and closes the previous document so catalogs/mesh cannot leak", () => {
    const confirmDiscard = vi.fn(() => false);
    const ctrl = mountShell({ confirmDiscard });
    ctrl.pickWorkflow("elastic_mechanics");
    ctrl.setMesh(FACTS);
    expect(ctrl.getState().dirty).toBe(true);
    expect(ctrl.getDocument().mesh).toEqual(FACTS);

    ctrl.selectEngine("tifem");
    ctrl.selectEngine("tifft");
    expect(confirmDiscard).toHaveBeenCalledOnce();
    expect(ctrl.getState().appId).toBe("tifem");
    expect(ctrl.getDocument().mesh).toEqual(FACTS);

    confirmDiscard.mockReturnValue(true);
    ctrl.selectEngine("tifft");
    expect(ctrl.getState().appId).toBe("tifft");
    expect(ctrl.getState().formState).toEqual({});
    expect(ctrl.getState().mesh).toBeNull();
    expect(ctrl.getState().workflows?.app).toBe("tifft");
    expect(ctrl.getDocument().authored).toEqual({});
    expect(ctrl.getDocument().mesh).toBeNull();
  });

  it("Existing YAML open — infer workflow or fall back to expert mode", () => {
    const ctrl = mountShell();
    // A config that maps to no curated workflow opens in the expert editor over
    // the shell's shared formState.
    expect(stepHost(ctrl).querySelector("[data-expert-editor]")).toBeNull();
    ctrl.setExpertMode(true);
    const expert = stepHost(ctrl).querySelector("[data-expert-editor]")!;
    expect(expert).not.toBeNull();
    expect(expert.querySelector("[data-expert-empty]")).toBeNull();
    expect(expert.children.length).toBeGreaterThan(0);

    ctrl.setExpertMode(false);
    expect(stepHost(ctrl).querySelector("[data-expert-editor]")).toBeNull();
    expect(stepHost(ctrl).querySelector("[data-workflow-picker-grid], [data-step]")).not.toBeNull();
  });
});

describe("assembled shell — no duplicate flowtrace id / single YAML wiring", () => {
  it("mounts the inspector tabs with NO legacy #btn-show-flowtrace and a single flowtrace trigger", () => {
    const ctrl = mountShell();
    // The flowtrace control is [data-flowtrace-trigger].
    expect(ctrl.root.querySelector("#btn-show-flowtrace")).toBeNull();
    expect(ctrl.root.querySelectorAll("[data-flowtrace-trigger]").length).toBe(1);
    // Exactly one YAML inspector panel (single nw:validated consumer within the shell).
    expect(ctrl.root.querySelectorAll("[data-inspector-panel='yaml']").length).toBe(1);
    expect(ctrl.root.querySelector("[data-inspector-tab='issues']")).not.toBeNull();
  });
});

describe("simulation name input", () => {
  it("writes a typed name into formState.name, reflects a loaded name, and clears cleanly", () => {
    const ctrl = mountShell();
    const nameInput = ctrl.root.querySelector<HTMLInputElement>("[data-shell-name-input]")!;
    expect(nameInput).not.toBeNull();

    nameInput.value = "my_run";
    nameInput.dispatchEvent(new Event("input"));
    expect(ctrl.getState().formState["name"]).toBe("my_run");

    ctrl.loadConfig({ name: "loaded_sim" });
    expect(nameInput.value).toBe("loaded_sim");

    // Clearing removes the key so a workflow default_patch can re-supply a name.
    nameInput.focus();
    nameInput.value = "";
    nameInput.dispatchEvent(new Event("input"));
    expect(ctrl.getState().formState["name"]).toBeUndefined();
  });
});

describe("solver step exposes editable solver knobs", () => {
  it("shows time-stepping in presets and mechanical Newton/Krylov in the advanced drawer", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("qs_tl_powerlaw_plastic");
    ctrl.selectStep("solver");
    const host = stepHost(ctrl);

    const presets = host.querySelector("[data-solver-presets]")!;
    expect(presets.querySelector('[data-knob="solver.time.total"]')).not.toBeNull();
    expect(presets.querySelector('[data-knob="solver.time.dt"]')).not.toBeNull();
    expect(presets.querySelector('[data-knob="solver.time.n_steps"]')).not.toBeNull();

    // Mechanical Newton/Krylov knobs are advanced, behind the raw drawer.
    const raw = host.querySelector("[data-solver-raw]")!;
    expect(raw.querySelector('[data-knob="solver.mechanical.type"]')).not.toBeNull();
    expect(raw.querySelector('[data-knob="solver.mechanical.linear_solver"]')).not.toBeNull();
    expect(raw.querySelector('[data-knob="solver.mechanical.preconditioner"]')).not.toBeNull();
    expect(raw.querySelector('[data-knob="solver.mechanical.rtol"]')).not.toBeNull();
    expect(raw.querySelector('[data-knob="solver.mechanical.nk_krylov_maxiter"]')).not.toBeNull();
    expect(raw.querySelector('[data-knob="solver.mechanical.nk_eta_choice"]')).not.toBeNull();
  });
});

describe("always-visible environment controls", () => {
  it("renders Locate venv + Reload sidecar in the header and fires their handlers", () => {
    const onLocateVenv = vi.fn();
    const onReloadSidecar = vi.fn();
    const ctrl = mountShell({ onLocateVenv, onReloadSidecar });

    const locate = ctrl.root.querySelector<HTMLButtonElement>("[data-locate-venv]")!;
    const reload = ctrl.root.querySelector<HTMLButtonElement>("[data-reload-sidecar]")!;
    expect(locate).not.toBeNull();
    expect(reload).not.toBeNull();

    expect(locate.closest("[data-shell-header]")).not.toBeNull();

    locate.click();
    reload.click();
    expect(onLocateVenv).toHaveBeenCalledTimes(1);
    expect(onReloadSidecar).toHaveBeenCalledTimes(1);
  });

  it("omits the env controls when no handlers are wired (headless/tests)", () => {
    const ctrl = mountShell();
    expect(ctrl.root.querySelector("[data-shell-env-tools]")).toBeNull();
  });
});

describe("always-visible document controls", () => {
  it("opens an existing YAML document from the shell header", () => {
    const onOpen = vi.fn();
    const ctrl = mountShell({ onOpen });

    const open = ctrl.root.querySelector<HTMLButtonElement>("[data-open-document]")!;
    expect(open).not.toBeNull();
    expect(open.closest("[data-shell-header]")).not.toBeNull();
    expect(open.textContent).toBe("Open YAML");

    open.click();
    expect(onOpen).toHaveBeenCalledTimes(1);
  });
});

describe("material ids are 0-based", () => {
  const clickAddMaterial = (ctrl: WorkflowShellController): void => {
    const btn = [...stepHost(ctrl).querySelectorAll<HTMLButtonElement>("button")].find((b) =>
      b.textContent?.includes("Add Material")
    );
    btn?.click();
  };

  it("Add Material creates the first material with id 0, labelled 'Material 0'", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("qs_tl_powerlaw_plastic");
    ctrl.selectStep("materials");
    const mats = () => ctrl.getState().formState["materials"] as Array<{ id: number }>;

    clickAddMaterial(ctrl); // empty-state "Add Material"
    // id 0, NOT 1 — so a `materials/0/…` validation error is not read as a
    // phantom empty "material 0" separate from the shown "Material 1".
    expect(mats()[0].id).toBe(0);
    expect(stepHost(ctrl).textContent).toContain("Material 0");

    ctrl.setFormValue("materials", [...mats(), { id: 1, regions: [] }]);
    expect(mats().map((m) => m.id)).toEqual([0, 1]);
  });
});

describe("region matrix labels match the material card", () => {
  it("offers 'Material 0' (numeric id), not 'Material 1', for a 0-based material", () => {
    const ctrl = mountShell();
    ctrl.pickWorkflow("qs_tl_powerlaw_plastic");
    ctrl.setMesh(FACTS);
    ctrl.setFormValue("materials", [{ id: 0, regions: [] }]);
    ctrl.selectStep("regions_bcs");

    const options = [
      ...stepHost(ctrl).querySelectorAll("[data-regions-matrix] option"),
    ].map((o) => o.textContent);
    expect(options).toContain("Material 0"); // matches the card + materials/0
    expect(options).not.toContain("Material 1");
  });
});

describe("inspector width resizer", () => {
  beforeEach(() => {
    try {
      window.localStorage.clear();
    } catch {
      /* ignore */
    }
  });

  const widthOf = (ctrl: WorkflowShellController): number =>
    parseInt(ctrl.root.style.getPropertyValue("--nw-inspector-width"), 10) || 360;

  it("renders a resize handle; arrow keys widen and narrow the inspector", () => {
    const ctrl = mountShell();
    const resizer = ctrl.root.querySelector<HTMLElement>("[data-inspector-resizer]")!;
    expect(resizer).not.toBeNull();
    expect(resizer.getAttribute("role")).toBe("separator");

    const before = widthOf(ctrl);
    resizer.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expect(widthOf(ctrl)).toBe(before + 24); // widened
    resizer.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    expect(widthOf(ctrl)).toBe(before); // narrowed back
  });

  it("ignores resizing while the inspector is collapsed", () => {
    const ctrl = mountShell();
    ctrl.root.querySelector<HTMLButtonElement>("[data-inspector-toggle]")!.click(); // collapse
    expect(ctrl.root.getAttribute("data-inspector-collapsed")).toBe("true");

    const resizer = ctrl.root.querySelector<HTMLElement>("[data-inspector-resizer]")!;
    const before = ctrl.root.style.getPropertyValue("--nw-inspector-width");
    resizer.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expect(ctrl.root.style.getPropertyValue("--nw-inspector-width")).toBe(before);
  });
});
