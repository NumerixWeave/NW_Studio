import { describe, it, expect, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderOutputRunStep } from "../src/workflows/steps/output_run_step.ts";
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
  allowed_options: [],
  exposure_levels: [],
};

const SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    {
      name: "output",
      type: "object",
      fields: [
        { name: "directory", type: "path", default: "results" },
        { name: "mode", type: "enum", enum: ["step_count", "time_interval"], default: "step_count" },
        { name: "frequency", type: "int", default: 1, constraints: { gt: 0 } },
        { name: "time_interval", type: "float", nullable: true, constraints: { gt: 0 } },
        { name: "format", type: "enum", enum: ["vtu", "npz"], default: "vtu" },
      ],
    },
  ],
};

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

function makeState(overrides: Partial<WorkflowAppState>): WorkflowAppState {
  return {
    ...createInitialState(),
    constraints: MANIFEST,
    spec: SPEC,
    workflows: CATALOG,
    workflowId: "elastic_smoke",
    formState: {
      mesh: { file: "/workspace/block.inp" },
      output: { directory: "results/elastic", mode: "step_count", frequency: 5, format: "vtu" },
    },
    ...overrides,
  };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("output_run_step", () => {
  it("renders real output settings and routes Save, Validate, and Run through callbacks", () => {
    const container = mount();
    const onRun = vi.fn();
    const onSave = vi.fn();
    const onValidate = vi.fn();
    renderOutputRunStep(makeState({}), container, { onRun, onSave, onValidate });

    expect(container.querySelector("[data-knob='output.directory']")).not.toBeNull();
    expect(container.querySelector("[data-knob='output.mode']")).not.toBeNull();
    expect(container.querySelector("[data-knob='output.frequency'][data-field-type='int']"))
      .not.toBeNull();

    const runBtn = container.querySelector<HTMLButtonElement>("[data-run-trigger]")!;
    container.querySelector<HTMLButtonElement>("[data-save-trigger]")!.click();
    container.querySelector<HTMLButtonElement>("[data-validate-trigger]")!.click();
    runBtn.click();
    expect(onSave).toHaveBeenCalledOnce();
    expect(onValidate).toHaveBeenCalledOnce();
    expect(onRun).toHaveBeenCalledOnce();
  });

  it("shows time_interval only when the real output mode selects it", () => {
    const stepCount = mount();
    renderOutputRunStep(makeState({}), stepCount);
    expect(stepCount.querySelector("[data-knob='output.time_interval']")).toBeNull();

    const timed = mount();
    renderOutputRunStep(
      makeState({
        formState: {
          mesh: { file: "/workspace/block.inp" },
          output: {
            directory: "results/timed",
            mode: "time_interval",
            frequency: 1,
            time_interval: 0.02,
            format: "npz",
          },
        },
      }),
      timed
    );
    expect(timed.querySelector("[data-knob='output.time_interval'][data-field-type='float']"))
      .not.toBeNull();
  });

  it("renders ready, running, success, and failure states without adding another output pane", () => {
    const ready = mount();
    renderOutputRunStep(makeState({}), ready, {}, {
      validation: "valid",
      validationErrorCount: 0,
      run: "idle",
    });
    expect(ready.querySelector("[data-lifecycle-card='validation']")!.textContent).toContain("Ready");
    expect(ready.querySelectorAll("[data-run-output]")).toHaveLength(0);

    const running = mount();
    const onCancel = vi.fn();
    renderOutputRunStep(makeState({}), running, { onCancel }, {
      validation: "valid",
      validationErrorCount: 0,
      run: "running",
    });
    expect(running.querySelector<HTMLButtonElement>("[data-run-trigger]")!.disabled).toBe(true);
    running.querySelector<HTMLButtonElement>("[data-cancel-trigger]")!.click();
    expect(onCancel).toHaveBeenCalledOnce();

    const done = mount();
    renderOutputRunStep(makeState({}), done, {}, {
      validation: "valid",
      validationErrorCount: 0,
      run: "done",
      exitCode: 0,
    });
    expect(done.querySelector("[data-lifecycle-card='run']")!.textContent).toContain("Completed");

    const failed = mount();
    renderOutputRunStep(makeState({}), failed, {}, {
      validation: "valid",
      validationErrorCount: 0,
      run: "failed",
      exitCode: 2,
    });
    expect(failed.querySelector("[data-lifecycle-card='run']")!.textContent).toContain("code 2");
  });

  it("surfaces blocking validation errors in the readiness checklist", () => {
    const container = mount();
    renderOutputRunStep(makeState({}), container, {}, {
      validation: "invalid",
      validationErrorCount: 2,
      run: "idle",
    });
    expect(container.querySelector("[data-lifecycle-card='validation']")!.textContent).toContain(
      "2 blocking errors"
    );
    expect(container.querySelectorAll("[data-readiness-state='blocked']").length).toBeGreaterThan(0);
  });

  it("renders an empty state when no workflow is selected", () => {
    const container = mount();
    renderOutputRunStep(makeState({ workflowId: null }), container);
    expect(container.querySelector("[data-step-empty]")).not.toBeNull();
    expect(container.querySelector("[data-step='output_run']")).not.toBeNull();
  });
});
