/**
 * Deterministic browser fixture for visual regression captures.
 *
 * Mounts the real workflow shell with fixed local data, without the Tauri boot
 * path or network, and sets a ready marker for screenshot automation. Pick a
 * state with `?scenario=<name>`; the names are the keys handled below.
 */
import { experimentalConfig, experimentalSchema } from "./fixtures/experimental.ts";
import { mountWorkflowShell, type WorkflowShellData } from "../src/workflows/workflow_shell.ts";
import type { AppId } from "../src/platform/app_catalog.ts";
import type {
  ConstraintManifest,
  FormState,
  FormSpec,
  MeshFacts,
  WorkflowCard,
  WorkflowCatalog,
} from "../src/workflows/workflow_types.ts";
import {
  createButton,
  createCard,
  createChip,
  createDataTable,
  createDisclosure,
  createField,
  createNumberControl,
  createSelect,
  createStatePanel,
  createSwitch,
  createTabs,
  decorateControl,
} from "../src/ui/components.ts";

const generatedAt = "2026-07-13T00:00:00Z";

const visualSpec: FormSpec = {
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
              enum: ["newton_krylov", "lbfgs", "explicit_central_diff", "newton_raphson"],
            },
            {
              name: "linear_solver",
              type: "enum",
              enum: ["cg", "gmres", "gmres_fused", "bicgstab", "minres"],
            },
            {
              name: "preconditioner",
              type: "enum",
              enum: ["none", "diagonal", "block_jacobi", "additive_schwarz", "hp_multigrid"],
            },
            { name: "rtol", type: "float", constraints: { gt: 0 } },
            { name: "maxiter", type: "int", constraints: { gt: 0 } },
            { name: "reduction_mode", type: "enum", enum: ["pairwise", "kahan"] },
          ],
        },
        {
          name: "damage",
          type: "object",
          nullable: true,
          fields: [
            { name: "type", type: "enum", enum: ["staggered_iteration", "monolithic"] },
            { name: "stagger_tol", type: "float", constraints: { gt: 0 } },
            { name: "max_stagger", type: "int", constraints: { gt: 0 } },
            {
              name: "phi_solver",
              type: "object",
              fields: [
                {
                  name: "type",
                  type: "enum",
                  enum: ["cg", "fista", "pdas_cg", "pdas_vi", "hybrid"],
                },
                { name: "rtol", type: "float", constraints: { gt: 0 } },
                { name: "maxiter", type: "int", constraints: { gt: 0 } },
              ],
            },
          ],
        },
      ],
    },
    {
      name: "optimization",
      type: "object",
      fields: [
        { name: "field_allocation", type: "enum", enum: ["global", "compact", "adaptive"] },
        { name: "compact_threshold", type: "float", constraints: { ge: 0, le: 1 } },
        { name: "ti_type", type: "enum", enum: ["f32", "f64"] },
      ],
    },
    {
      name: "output",
      type: "object",
      fields: [
        { name: "directory", type: "path", default: "results" },
        { name: "mode", type: "enum", enum: ["step_count", "time_interval"], default: "step_count" },
        { name: "frequency", type: "int", default: 1, constraints: { gt: 0 } },
        { name: "time_interval", type: "float", nullable: true, constraints: { gt: 0 } },
        { name: "format", type: "enum", enum: ["vtu", "npz"], default: "vtu" },
        {
          name: "element_dump",
          type: "object",
          nullable: true,
          fields: [{ name: "enabled", type: "bool", default: false }],
        },
      ],
    },
  ],
};

const visualManifest: ConstraintManifest = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "visual-fixture",
  generated_at: generatedAt,
  validator_currency: { ok: true, checks: [] },
  rules: [
    {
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
    },
    {
      id: "eos_requires_plastic",
      severity: "error",
      scope: "material",
      when: { EOS: { present: true } },
      requires: { Plastic: { present: true } },
      message: "EOS requires a Plastic model (e.g. JohnsonCook).",
      field_path: "materials[].Plastic",
      source_validator: "_check_eos_requires_plastic",
      kind: "requires",
    },
    {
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
    },
  ],
  disabled_options: [
    {
      path: "physics.mechanics.formulation",
      value: "updated_lagrangian",
      reason: "not planned yet",
      policy: "product_policy",
      source: "visual fixture mirrors generated product policy",
    },
  ],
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

const visualMesh: MeshFacts = {
  path: "/workspace/examples/fem/demos/00_elastic_smoke/meshes/block.inp",
  element_type: "hex8",
  volume_tags: Array.from({ length: 14 }, (_, index) => index + 1),
  node_sets: [
    "bottom",
    "top",
    "left",
    "right",
    "front",
    "back",
    "load-face",
    "support-face",
    "symmetry-x",
    "symmetry-y",
    "monitor-a",
    "monitor-b",
  ],
  warnings: [
    "Node set 'monitor-b' contains nodes not referenced by the active volume tags.",
    "Element family is supported, but compatibility should be reviewed for the selected workflow.",
  ],
};

function emptyCatalog(app: AppId, status: "live" | "planned"): WorkflowCatalog {
  return {
    version: 1,
    app,
    app_status: status,
    repo_sha: "visual-fixture",
    generated_at: generatedAt,
    workflows: [],
  };
}

function visualCard(
  id: string,
  title: string,
  description: string,
  options: Partial<WorkflowCard> = {}
): WorkflowCard {
  return {
    id,
    title,
    description,
    ui_status: "primary",
    confidence: "high",
    strongest_evidence: "demo_backed",
    gate: "none",
    gate_satisfied: true,
    seed_configs: [{ kind: "demo", path: `examples/fem/demos/${id}`, evidence: "demo_backed" }],
    default_patch: {
      "physics.mechanics.analysis_type": "quasi_static",
      "physics.damage.model": "none",
    },
    knobs: [],
    exposure: {},
    notes: [],
    ...options,
  };
}

const visualCatalog: WorkflowCatalog = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "visual-fixture",
  generated_at: generatedAt,
  workflows: [
    visualCard(
      "elastic_smoke",
      "Elastic smoke",
      "Quasi-static linear-elastic run — the fastest end-to-end mechanics sanity check.",
      {
        knobs: [
          { path: "mesh.file", exposure: "required" },
          {
            path: "physics.mechanics.analysis_type",
            exposure: "primary",
            fixed_value: "quasi_static",
          },
          { path: "physics.mechanics.formulation", exposure: "primary" },
          { path: "physics.thermal.conductivity", exposure: "common" },
          { path: "physics.thermal.radiation", exposure: "common" },
          { path: "physics.thermal.source_file", exposure: "advanced" },
          { path: "solver.time.total", exposure: "required" },
          { path: "solver.time.dt", exposure: "required" },
          { path: "solver.mechanical.type", exposure: "primary" },
          { path: "solver.mechanical.linear_solver", exposure: "common" },
          { path: "solver.mechanical.preconditioner", exposure: "common" },
          { path: "solver.mechanical.rtol", exposure: "advanced" },
          { path: "solver.mechanical.maxiter", exposure: "advanced" },
          { path: "solver.mechanical.reduction_mode", exposure: "advanced" },
          { path: "optimization.ti_type", exposure: "advanced" },
          { path: "optimization.field_allocation", exposure: "expert" },
          { path: "output.directory", exposure: "common" },
          { path: "output.mode", exposure: "common" },
          { path: "output.frequency", exposure: "common" },
          { path: "output.format", exposure: "common" },
          { path: "output.element_dump.enabled", exposure: "advanced" },
        ],
        exposure: {
          required: ["mesh.file", "solver.time.total", "solver.time.dt"],
          primary: [
            "physics.mechanics.analysis_type",
            "physics.mechanics.formulation",
            "solver.mechanical.type",
          ],
          common: [
            "physics.thermal.conductivity",
            "physics.thermal.radiation",
            "solver.mechanical.linear_solver",
            "solver.mechanical.preconditioner",
            "output.directory",
            "output.mode",
            "output.frequency",
            "output.format",
          ],
          advanced: [
            "physics.thermal.source_file",
            "solver.mechanical.rtol",
            "solver.mechanical.maxiter",
            "solver.mechanical.reduction_mode",
            "optimization.ti_type",
            "output.element_dump.enabled",
          ],
          expert: ["optimization.field_allocation"],
          hidden: [],
        },
      }
    ),
    visualCard(
      "qs_tl_powerlaw_plastic",
      "Quasi-static plasticity",
      "Total-Lagrangian J2 power-law plasticity for monotonic solid mechanics."
    ),
    visualCard(
      "pff_spall_history_seeded",
      "Spall PFF · history",
      "Seeded phase-field spall using the history-field damage formulation.",
      {
        ui_status: "candidate",
        confidence: "medium",
        strongest_evidence: "demo_backed",
        default_patch: {
          "physics.mechanics.analysis_type": "explicit_dynamic",
          "physics.damage.model": "phase_field",
          "physics.damage.pf_type": "spall",
          "physics.damage.solver_approach": "history",
        },
        knobs: [
          { path: "mesh.file", exposure: "required" },
          { path: "solver.damage.phi_solver.type", exposure: "advanced" },
          { path: "solver.damage.phi_solver.rtol", exposure: "advanced" },
          { path: "solver.damage.phi_solver.maxiter", exposure: "advanced" },
          { path: "optimization.ti_type", exposure: "advanced" },
        ],
        exposure: {
          required: ["mesh.file"],
          primary: [],
          common: [],
          advanced: [
            "solver.damage.phi_solver.type",
            "solver.damage.phi_solver.rtol",
            "solver.damage.phi_solver.maxiter",
            "optimization.ti_type",
          ],
          expert: [],
          hidden: [],
        },
      }
    ),
    visualCard(
      "anisotropic_orientation",
      "Anisotropic orientation",
      "Oriented anisotropic elasticity for layered ply and fibre-reinforced studies.",
      { seed_configs: [
        { kind: "demo", path: "examples/fem/demos/22_layered_ply_orientation", evidence: "demo_backed" },
        { kind: "demo", path: "examples/fem/demos/23_hgo_fibre_orientation", evidence: "demo_backed" },
      ] }
    ),
    visualCard(
      "explicit_dynamic_no_damage",
      "Explicit dynamic · no damage",
      "Explicit central-difference dynamics without damage — synthetic seed pending a smoke test.",
      {
        ui_status: "candidate",
        confidence: "low",
        strongest_evidence: "strategy_supported",
        gate: "smoke",
        gate_satisfied: false,
        seed_configs: [{ kind: "synthetic", path: "(synthetic — no first-class demo)", evidence: "strategy_supported" }],
        notes: ["Promote to primary once a first-class explicit-dynamic smoke test exists."],
      }
    ),
    visualCard(
      "thermal_fourier",
      "Thermal · Fourier conduction",
      "Standard Fourier heat conduction coupled to the mechanical solve (staggered).",
      {
        ui_status: "candidate",
        confidence: "low",
        strongest_evidence: "strategy_supported",
        gate: "demo",
        gate_satisfied: false,
        seed_configs: [{ kind: "synthetic", path: "(thermal strategy — no current demo)", evidence: "strategy_supported" }],
        notes: ["Promote to primary once a current thermal demo is confirmed to validate."],
      }
    ),
  ],
};

const data: WorkflowShellData = {
  engines: [
    { app: "tifem", status: "live", label: "TiFEM" },
    { app: "tifft", status: "planned", label: "TiFFT" },
    { app: "tipf", status: "planned", label: "TiPF" },
  ],
  engineData: {
    tifem: { catalog: visualCatalog, manifest: visualManifest, spec: visualSpec },
    tifft: { catalog: emptyCatalog("tifft", "planned"), manifest: null, spec: null },
    tipf: { catalog: emptyCatalog("tipf", "planned"), manifest: null, spec: null },
  },
};

const host = document.getElementById("app-body");
if (!host) throw new Error("visual fixture requires #app-body");

const scenario = new URLSearchParams(window.location.search).get("scenario") ?? "chooser";

if (scenario === "experimental") {
  data.engineData["tifem"] = {
    catalog: null,
    manifest: null,
    spec: null,
    authoringProfile: null,
    authoringSchema: experimentalSchema,
  };
}

if (scenario === "components") {
  host.className = "app-body--gallery";
  document.getElementById("app-project")!.textContent = "Component gallery";
  document.getElementById("footer-status")!.textContent = "Deterministic component states";
  renderComponentGallery(host);
} else {
  const shell = mountWorkflowShell(host, data, { initialAppId: "tifem" });
  if (scenario === "collapsed") {
    shell.root.querySelector<HTMLButtonElement>("[data-inspector-toggle]")?.click();
  } else if (scenario === "rail") {
    shell.pickWorkflow("elastic_smoke");
    shell.selectStep("physics");
  } else if (scenario === "mesh-empty") {
    shell.pickWorkflow("elastic_smoke");
    shell.selectStep("mesh");
  } else if (scenario === "mesh-loaded") {
    shell.pickWorkflow("elastic_smoke");
    shell.setMesh(visualMesh);
    shell.selectStep("mesh");
  } else if (scenario === "physics") {
    shell.pickWorkflow("elastic_smoke");
    shell.setFormValue("physics.mechanics.formulation", "total_lagrangian");
    shell.setFormValue("physics.thermal.conductivity", 42.5);
    shell.setFormValue("physics.thermal.radiation", true);
    shell.setFormValue("physics.thermal.source_file", "/workspace/thermal/source.csv");
    shell.selectStep("physics");
    shell.root.querySelector<HTMLDetailsElement>("[data-advanced-drawer]")?.setAttribute("open", "");
  } else if (scenario === "physics-validation") {
    shell.pickWorkflow("elastic_smoke");
    shell.setFormValue("physics.mechanics.formulation", "updated_lagrangian");
    shell.setFormValue("physics.thermal.conductivity", 0);
    shell.setFormValue("physics.thermal.radiation", false);
    shell.selectStep("physics");
  } else if (scenario === "materials") {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(regionsFixtureConfig(false));
    shell.setMesh(visualMesh);
    shell.selectStep("materials");
    shell.root.querySelector<HTMLButtonElement>("[data-material-select='1']")?.click();
  } else if (scenario === "regions" || scenario === "regions-validation") {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(regionsFixtureConfig(scenario === "regions-validation"));
    shell.setMesh(visualMesh);
    shell.selectStep("regions_bcs");
  } else if (scenario === "solver") {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(solverFixtureConfig());
    shell.setMesh(visualMesh);
    shell.selectStep("solver");
    shell.root.querySelector<HTMLDetailsElement>("[data-solver-raw]")?.setAttribute("open", "");
  } else if (scenario === "solver-experimental") {
    shell.pickWorkflow("pff_spall_history_seeded");
    shell.loadConfig(solverFixtureConfig(true));
    shell.setMesh(visualMesh);
    shell.selectStep("solver");
    shell.root.querySelector<HTMLDetailsElement>("[data-solver-raw]")?.setAttribute("open", "");
  } else if (
    scenario === "run-ready" ||
    scenario === "run-running" ||
    scenario === "run-validation"
  ) {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(solverFixtureConfig());
    shell.setMesh(visualMesh);
    shell.setValidationState(scenario === "run-validation" ? "invalid" : "valid", scenario === "run-validation" ? 3 : 0);
    if (scenario === "run-running") shell.setRunViewState("running");
    shell.selectStep("output_run");

    if (scenario === "run-running") {
      shell.root.querySelector<HTMLButtonElement>("[data-inspector-tab='run']")?.click();
      const output = shell.root.querySelector<HTMLElement>("[data-run-output]");
      if (output) {
        output.textContent = [
          "$ numerixweave run solver_visual_fixture.yaml",
          "[mesh] 14 active volume regions · hex8",
          "[solver] newton_krylov / cg / diagonal",
          "[step 24/100] residual 3.18e-07 · dt 1.00e-03",
          "[output] wrote results/solver_visual_fixture/step_0024.vtu",
          "[step 25/100] assembling tangent…",
        ].join("\n");
      }
    } else if (scenario === "run-ready") {
      document.dispatchEvent(
        new CustomEvent("nw:validated", {
          detail: {
            yaml: "name: solver_visual_fixture\n",
            errors: [],
            lessons_hits: [],
            flowtrace: null,
          },
        })
      );
    }
    if (
      scenario === "run-ready" ||
      scenario === "run-running" ||
      scenario === "run-validation"
    ) {
      const workArea = shell.root.querySelector<HTMLElement>("[data-shell-step]");
      if (workArea) workArea.scrollTop = workArea.scrollHeight;
    }
  } else if (scenario === "experimental") {
    shell.loadConfig(experimentalConfig);
    shell.setExpertMode(true);
    shell.root.querySelector<HTMLDetailsElement>("[data-experimental-panel]")!.open = true;
  } else if (scenario === "expert-editor" || scenario === "expert-search") {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(solverFixtureConfig());
    shell.setMesh(visualMesh);
    shell.setExpertMode(true);
    if (scenario === "expert-search") {
      const search = shell.root.querySelector<HTMLInputElement>("[data-expert-search]");
      if (search) {
        search.value = "solver";
        search.dispatchEvent(new Event("input"));
        search.focus();
      }
    }
  } else if (
    scenario === "inspector-yaml" ||
    scenario === "inspector-issues" ||
    scenario === "inspector-flowtrace" ||
    scenario === "inspector-run-stable"
  ) {
    shell.pickWorkflow("elastic_smoke");
    shell.loadConfig(solverFixtureConfig());
    shell.setMesh(visualMesh);

    if (scenario === "inspector-yaml") {
      document.dispatchEvent(
        new CustomEvent("nw:validated", {
          detail: {
            yaml: [
              "name: shared_state_visual_fixture",
              `mesh:\n  file: ${visualMesh.path}`,
              "solver:\n  mechanical:\n    type: newton_krylov\n    linear_solver: cg",
              "output:\n  directory: results/shared_state_visual_fixture\n  format: vtu",
            ].join("\n"),
            errors: [],
            lessons_hits: [
              {
                id: 701,
                title: "Review output cadence",
                trigger: null,
                severity: "warning",
                message: "Confirm the selected write cadence for long simulations.",
                affected_demos: [],
              },
            ],
            flowtrace: null,
          },
        })
      );
      shell.setValidationState("valid", 0, undefined, 1);
      shell.root.querySelector<HTMLButtonElement>("[data-inspector-tab='yaml']")?.click();
      shell.selectStep("output_run");
    } else if (scenario === "inspector-issues") {
      document.dispatchEvent(
        new CustomEvent("nw:validated", {
          detail: {
            yaml: "name: shared_state_visual_fixture\n",
            errors: [
              { loc: ["mesh", "file"], type: "path", msg: "mesh file is unavailable", input: "missing.inp" },
              { loc: ["solver", "time", "dt"], type: "greater_than", msg: "must be greater than zero", input: 0 },
              { loc: ["output", "directory"], type: "path", msg: "output directory is required", input: "" },
            ],
            lessons_hits: [],
            flowtrace: null,
          },
        })
      );
      shell.setValidationState("invalid", 3);
      shell.selectStep("output_run");
    } else if (scenario === "inspector-flowtrace") {
      shell.selectStep("physics");
      shell.root.querySelector<HTMLButtonElement>("[data-inspector-tab='flowtrace']")?.click();
    } else {
      shell.selectStep("solver");
      shell.root.querySelector<HTMLDetailsElement>("[data-solver-raw]")?.setAttribute("open", "");
      shell.setRunViewState("running");
      shell.root.querySelector<HTMLButtonElement>("[data-inspector-tab='run']")?.click();
      const output = shell.root.querySelector<HTMLElement>("[data-run-output]");
      if (output) {
        output.textContent = [
          "$ numerixweave run shared_state_visual_fixture.yaml",
          "[state] Guided and Expert views share one SimConfig",
          "[step 41/100] residual 8.10e-08 · dt 1.00e-03",
          "[inspector] output retained after unrelated field update",
          "[step 42/100] assembling tangent…",
        ].join("\n");
      }
      const focused = shell.root.querySelector<HTMLInputElement>(
        "[data-knob-input='solver.mechanical.rtol']"
      );
      focused?.focus();
      shell.setFormValue("name", "shared_state_visual_fixture");
    }
  }
}

document.documentElement.dataset["visualScenario"] = scenario;
requestAnimationFrame(() => {
  requestAnimationFrame(() => {
    document.documentElement.dataset["visualReady"] = "true";
  });
});

function regionsFixtureConfig(withValidationState: boolean): FormState {
  return {
    name: "regions_visual_fixture",
    mesh: { file: visualMesh.path },
    materials: [
      {
        id: "structural-steel",
        regions: [1, 2, 3, 4, 5, ...(withValidationState ? [99] : [])],
        // Physical owns density; Elastic.rho remains a write-only mirror in tifem.
        Physical: { rho: 7850 },
        Elastic: { E: 210e9, nu: 0.3 },
      },
      {
        id: "copper-alloy",
        regions: [6, 7, 8, 9, 10],
        Physical: { rho: 8930, cp: 385, taylor_quinney: 0.9 },
        Elastic: { E: 120e9, nu: 0.34 },
        Plastic: { A: 90e6, B: 292e6, n: 0.31, C: 0.025, m: 1.09 },
        Thermal: { conductivity: 400 },
      },
      {
        id: "cohesive-interface",
        regions: withValidationState ? [11, 12, 13] : [11, 12, 13, 14],
        Cohesive: { stiffness: 1.5e6, fracture_energy: 0.25, traction_limit: 35 },
      },
    ],
    boundary_conditions: [
      { name: "Fixed support", type: "Dirichlet", region: "bottom" },
      { name: "Applied displacement", type: "Dirichlet", region: "top" },
      {
        name: "Monitor target",
        type: "Monitor",
        region: withValidationState ? "retired-monitor-set" : "monitor-a",
      },
    ],
  };
}

function solverFixtureConfig(experimentalDamage = false): FormState {
  return {
    ...regionsFixtureConfig(false),
    name: "solver_visual_fixture",
    solver: {
      time: { total: 0.1, dt: 0.001 },
      mechanical: {
        type: "newton_krylov",
        linear_solver: "cg",
        preconditioner: "diagonal",
        rtol: 1e-8,
        maxiter: 500,
        reduction_mode: "pairwise",
      },
      damage: experimentalDamage
        ? {
            type: "staggered_iteration",
            stagger_tol: 1e-6,
            max_stagger: 10,
            phi_solver: { type: "hybrid", rtol: 1e-8, maxiter: 500 },
          }
        : null,
    },
    optimization: {
      field_allocation: "adaptive",
      compact_threshold: 0.3,
      ti_type: "f64",
    },
    output: {
      directory: "results/solver_visual_fixture",
      mode: "step_count",
      frequency: 5,
      format: "vtu",
      element_dump: { enabled: false },
    },
  };
}

function gallerySection(title: string, note: string, wide = false): HTMLElement {
  const section = document.createElement("section");
  section.className = `nw-gallery-section${wide ? " nw-gallery-section--wide" : ""}`;
  const header = document.createElement("header");
  header.className = "nw-gallery-section__header";
  const heading = document.createElement("h2");
  heading.textContent = title;
  header.appendChild(heading);
  const description = document.createElement("p");
  description.textContent = note;
  header.appendChild(description);
  section.appendChild(header);
  return section;
}

function stack(): HTMLElement {
  const el = document.createElement("div");
  el.className = "nw-gallery-stack";
  return el;
}

function renderComponentGallery(container: HTMLElement): void {
  const gallery = document.createElement("main");
  gallery.className = "nw-component-gallery";
  gallery.setAttribute("data-component-gallery", "");

  const intro = document.createElement("header");
  intro.className = "nw-component-gallery__intro";
  const title = document.createElement("h1");
  title.textContent = "Scientific UI kit";
  intro.appendChild(title);
  const note = document.createElement("p");
  note.textContent = "One warm, tactile component language for dense configuration work — with keyboard focus and semantic states visible.";
  intro.appendChild(note);
  gallery.appendChild(intro);

  const grid = document.createElement("div");
  grid.className = "nw-component-gallery__grid";
  gallery.appendChild(grid);

  const actions = gallerySection("Actions & status", "Primary hierarchy, disabled and in-progress states.");
  const actionStack = stack();
  const buttonRow = document.createElement("div");
  buttonRow.className = "nw-gallery-row";
  buttonRow.append(
    createButton("Run study", { variant: "primary" }),
    createButton("Validate", { variant: "secondary" }),
    createButton("Details", { variant: "quiet" }),
    createButton("Remove", { variant: "danger", size: "small" }),
    createButton("Unavailable", { disabled: true, size: "small" }),
    createButton("Loading", { loading: true, size: "small" })
  );
  actionStack.appendChild(buttonRow);
  const chips = document.createElement("div");
  chips.className = "nw-gallery-row";
  chips.append(
    createChip("recommended", "primary"),
    createChip("supported", "success"),
    createChip("experimental", "warning"),
    createChip("running", "info"),
    createChip("invalid", "danger"),
    createChip("set by workflow", "locked")
  );
  actionStack.appendChild(chips);
  actions.appendChild(actionStack);
  grid.appendChild(actions);

  const fields = gallerySection("Fields & typed controls", "Text, enum, numeric-unit, warning, error, lock and focus.", true);
  const fieldGrid = document.createElement("div");
  fieldGrid.className = "nw-gallery-cards";
  const nameInput = document.createElement("input");
  nameInput.id = "gallery-name";
  nameInput.value = "cantilever_qs";
  decorateControl(nameInput);
  nameInput.dataset["focusPreview"] = "true";
  fieldGrid.appendChild(createField(nameInput, { label: "Configuration name", hint: "Visible keyboard-focus treatment" }));
  const formulation = createSelect({
    id: "gallery-formulation",
    value: "total_lagrangian",
    options: [
      { label: "Total Lagrangian", value: "total_lagrangian" },
      { label: "Updated Lagrangian — unavailable", value: "updated_lagrangian", disabled: true },
    ],
  });
  fieldGrid.appendChild(createField(formulation, { label: "Formulation" }));
  fieldGrid.appendChild(createField(createNumberControl({ id: "gallery-youngs", value: 210, unit: "GPa", min: 0 }), { label: "Young’s modulus" }));
  const tolerance = document.createElement("input");
  tolerance.id = "gallery-tolerance";
  tolerance.value = "1e-4";
  decorateControl(tolerance, "warning");
  fieldGrid.appendChild(createField(tolerance, { label: "Tolerance", state: "warning", message: "Looser than the recommended preset." }));
  const invalid = document.createElement("input");
  invalid.id = "gallery-invalid";
  invalid.value = "-1";
  decorateControl(invalid, "error");
  fieldGrid.appendChild(createField(invalid, { label: "Time step", state: "error", message: "Must be greater than zero." }));
  const locked = document.createElement("input");
  locked.id = "gallery-locked";
  locked.value = "quasi_static";
  decorateControl(locked, "locked");
  fieldGrid.appendChild(createField(locked, { label: "Analysis type", state: "locked", message: "Set by the selected workflow." }));
  fields.appendChild(fieldGrid);
  grid.appendChild(fields);

  const switches = gallerySection("Switches & cards", "Binary controls and selected/locked surfaces.");
  const switchStack = stack();
  switchStack.append(
    createSwitch({ id: "gallery-output", label: "Write checkpoints", checked: true, hint: "Every 20 increments" }),
    createSwitch({ id: "gallery-damage", label: "Damage coupling", disabled: true, hint: "Unavailable for this workflow" })
  );
  const cardGrid = document.createElement("div");
  cardGrid.className = "nw-gallery-cards";
  cardGrid.append(
    createCard("Quasi-static solid", "Curated mechanics workflow.", { eyebrow: "Selected", selected: true, interactive: true }),
    createCard("Thermal coupling", "Requires a coupled workflow.", { eyebrow: "Locked", tone: "locked" })
  );
  switchStack.appendChild(cardGrid);
  switches.appendChild(switchStack);
  grid.appendChild(switches);

  const states = gallerySection("System states", "Reusable empty, loading, warning, error and locked feedback.", true);
  const stateGrid = document.createElement("div");
  stateGrid.className = "nw-gallery-states";
  stateGrid.append(
    createStatePanel({ state: "empty", title: "Nothing selected", message: "Choose a workflow to begin." }),
    createStatePanel({ state: "loading", title: "Probing mesh", message: "Reading regions and element metadata." }),
    createStatePanel({ state: "warning", title: "Review recommended", message: "One solver option is experimental." }),
    createStatePanel({ state: "error", title: "Validation failed", message: "Time step must be greater than zero." }),
    createStatePanel({ state: "locked", title: "Workflow-owned", message: "Change workflows to edit this value." })
  );
  states.appendChild(stateGrid);
  grid.appendChild(states);

  const dataSection = gallerySection("Tables, tabs & disclosures", "Dense technical structures with shared borders and spacing.", true);
  const dataStack = stack();
  dataStack.appendChild(createDataTable("Region assignments", ["Region", "Material", "State"], [
    ["1", "Al 6061", "assigned"],
    ["2", "Steel insert", "assigned"],
    ["7", "—", "missing"],
  ]));
  const issues = document.createElement("p");
  issues.textContent = "No blocking issues. Two advisory notes remain.";
  const yaml = document.createElement("code");
  yaml.textContent = "analysis_type: quasi_static";
  const tabs = createTabs([
    { id: "issues", label: "Issues 2", content: issues },
    { id: "yaml", label: "YAML", content: yaml },
  ]);
  dataStack.appendChild(tabs.root);
  const disclosureText = document.createElement("p");
  disclosureText.textContent = "Advanced controls remain available without overwhelming the primary workflow.";
  const disclosure = createDisclosure("Advanced solver controls", disclosureText);
  disclosure.open = true;
  dataStack.appendChild(disclosure);
  dataSection.appendChild(dataStack);
  grid.appendChild(dataSection);

  container.appendChild(gallery);
}
