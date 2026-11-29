import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import {
  createDocumentStore,
  createEmptyDocument,
} from "../../src/platform/document_store.ts";
import {
  bindResourceController,
  createResourceController,
  _resetResourceControllerForTest,
} from "../../src/platform/resource_controller.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import type { WorkflowCatalog } from "../../src/workflows/workflow_types.ts";
import { catalog, meshInspectOperation } from "../resources/helpers.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const PROFILE = JSON.parse(
  readFileSync(resolve(HERE, "../authoring/fixtures/guided_widgets_profile.json"), "utf8")
) as unknown;

const CATALOG: WorkflowCatalog = {
  version: 1,
  app: "case-app",
  app_status: "live",
  repo_sha: "test",
  generated_at: "2026-01-01T00:00:00Z",
  workflows: [
    {
      id: "elastic_smoke",
      title: "Elastic smoke",
      description: "A guided elastic case.",
      ui_status: "primary",
      confidence: "high",
      strongest_evidence: "demo",
      gate: "smoke",
      gate_satisfied: true,
      notes: [],
      default_patch: { "physics.mechanics.analysis_type": "quasi_static" },
      exposure: { required: [], primary: [], common: [], advanced: [], expert: [], hidden: [] },
      seed_configs: [],
      knobs: [],
    },
  ],
};

const SCHEMA = {
  type: "object",
  properties: {
    name: { type: "string" },
    mesh: {
      type: "object",
      properties: { file: { type: "string" }, element_type: { type: "string" } },
    },
    physics: {
      type: "object",
      properties: {
        mechanics: {
          type: "object",
          properties: { analysis_type: { type: "string" } },
        },
      },
    },
    materials: {
      type: "array",
      items: {
        type: "object",
        properties: {
          id: { type: ["string", "integer"] },
          regions: { type: "array", items: { type: "integer" } },
          Elastic: { type: "object", additionalProperties: true },
          Plastic: { type: "object", additionalProperties: true },
        },
      },
    },
    boundary_conditions: {
      type: "object",
      properties: {
        dirichlet: {
          type: "array",
          items: {
            type: "object",
            properties: { field: { type: "string" }, region: { type: "string" } },
          },
        },
      },
    },
    solver: { type: "object", additionalProperties: true },
    output: { type: "object", properties: { directory: { type: "string" } } },
  },
} as const;

afterEach(() => {
  _resetResourceControllerForTest();
  document.body.replaceChildren();
});

beforeEach(() => {
  document.body.replaceChildren();
});

function mount() {
  const store = createDocumentStore({
    ...createEmptyDocument(),
    appId: "case-app",
    authored: {
      name: "",
      materials: [
        { id: "steel", regions: [0], Elastic: { E: 1 } },
        { id: "alloy", regions: [], Plastic: { A: 1 } },
      ],
      boundary_conditions: { dirichlet: [{ field: "displacement", region: "bottom" }] },
      output: { directory: "results" },
    },
  });
  const catalogs = [
    catalog("case.volume_tags", "Volume tags", [0, 1]),
    catalog("case.node_sets", "Node sets", ["top", "bottom"]),
  ];
  const controller = createResourceController({
    dialog: { open: async () => null },
  });
  bindResourceController(controller);
  controller.bindProvider({
    appId: "case-app",
    operations: [meshInspectOperation()],
    catalogs,
  });
  const host = document.createElement("div");
  document.body.appendChild(host);
  const ctrl = mountWorkflowShell(
    host,
    {
      engines: [{ app: "case-app", status: "live", label: "Case" }],
      engineData: {
        "case-app": {
          catalog: CATALOG,
          manifest: null,
          spec: { model: "Case", reveals: [], fields: [] },
          authoringProfile: PROFILE,
          authoringSchema: SCHEMA as JsonSchema,
        },
      },
    },
    { documentStore: store }
  );
  return { ctrl, store };
}

describe("guided screens composed from reusable widgets", () => {
  it("locks later pages until a workflow is chosen, then mounts generic widgets", () => {
    const { ctrl, store } = mount();
    expect(ctrl.root.querySelectorAll("[data-shell-inspector]")).toHaveLength(1);
    const meshBtn = ctrl.root.querySelector<HTMLButtonElement>("[data-step='mesh'] button")!;
    expect(meshBtn.disabled).toBe(true);
    expect(meshBtn.getAttribute("data-step-disabled-reason")).toBe("choose a workflow first");

    ctrl.pickWorkflow("elastic_smoke");
    expect(ctrl.getState().workflowId).toBe("elastic_smoke");
    expect(ctrl.getState().currentStep).toBe("mesh");
    expect(
      (store.getState().authored as { physics?: { mechanics?: { analysis_type?: string } } }).physics
        ?.mechanics?.analysis_type
    ).toBe("quasi_static");

    const step = ctrl.root.querySelector("[data-shell-step]")!;
    expect(step.querySelector("[data-widget='resource-picker']")).not.toBeNull();
    expect(step.querySelector("[data-widget='resource-inspector']")).not.toBeNull();

    ctrl.selectStep("materials");
    expect(step.querySelector("[data-widget='collection-card']")).not.toBeNull();
    expect(step.querySelector("[data-feature-field='Elastic']")?.getAttribute("data-feature-state")).toBe(
      "present"
    );

    ctrl.selectStep("regions_bcs");
    expect(step.querySelector("[data-widget='assignment-matrix']")).not.toBeNull();
    expect(step.querySelector("[data-matrix-row='0']")).not.toBeNull();
    expect(step.querySelector("[data-widget='resource-reference']")).not.toBeNull();

    const select = step.querySelector<HTMLSelectElement>("[data-matrix-select='1']")!;
    select.value = "alloy";
    select.dispatchEvent(new Event("change"));
    const materials = (store.getState().authored as { materials: Array<{ id: string; regions: number[] }> })
      .materials;
    expect(materials.find((item) => item.id === "steel")?.regions).toEqual([0]);
    expect(materials.find((item) => item.id === "alloy")?.regions).toEqual([1]);

    ctrl.selectStep("solver");
    expect(step.querySelector("[data-widget='field-group']")).not.toBeNull();

    ctrl.selectStep("output_run");
    expect(step.querySelector("[data-widget='run-panel']")).not.toBeNull();
    expect(step.querySelector("[data-run-trigger]")).not.toBeNull();

    ctrl.setExpertMode(true);
    expect(ctrl.root.querySelector("[data-complete-editor]")).not.toBeNull();
    expect(ctrl.root.querySelectorAll("[data-shell-inspector]")).toHaveLength(1);
    expect(ctrl.getDocument()).toBe(store.getState());
  });
});
