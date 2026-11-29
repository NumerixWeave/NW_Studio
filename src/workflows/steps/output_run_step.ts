/**
 * Fallback Output/Run card when no authoring profile is mounted. Presentation
 * only: save, validation, run streaming and cancel are callbacks, and runtime
 * status is injected, so this step never creates a second run controller.
 */

import {
  createStepShell,
  currentValueAt,
  exposureLevelOf,
  isAdvancedLevel,
  knobLabel,
  renderTypedPhysicsKnob,
  resolveFieldSpec,
  stepContext,
  stepKnobPaths,
} from "./step_kit.ts";
import { createButton, createChip } from "../../ui/components.ts";
import type { FormStateValue } from "../../types.ts";
import type { RunState } from "../../platform/run_store.ts";
import type { WorkflowAppState } from "../workflow_types.ts";

export type ValidationViewState = "unchecked" | "validating" | "valid" | "invalid" | "failed";
export type RunViewState = "idle" | RunState;

export interface OutputRunRuntimeState {
  validation: ValidationViewState;
  validationErrorCount: number;
  validationMessage?: string;
  run: RunViewState;
  exitCode?: number;
}

export const INITIAL_OUTPUT_RUN_RUNTIME: OutputRunRuntimeState = {
  validation: "unchecked",
  validationErrorCount: 0,
  run: "idle",
};

export interface OutputRunStepCallbacks {
  onChange?: (path: string, value: FormStateValue) => void;
  onSave?: () => void;
  onValidate?: () => void;
  onRun?: () => void;
  onCancel?: () => void;
}

const OUTPUT_PREFIXES = ["output."] as const;
const EMPTY_MESSAGE = "Choose a workflow to configure output and run it.";

/** Universal OutputConfig leaves from the SimConfig schema. */
const CORE_OUTPUT_PATHS = [
  "output.directory",
  "output.mode",
  "output.frequency",
  "output.time_interval",
  "output.format",
] as const;

const OUTPUT_LABELS: Record<string, string> = {
  "output.directory": "Output directory",
  "output.mode": "Write results by",
  "output.frequency": "Step frequency",
  "output.time_interval": "Time interval",
  "output.format": "Result format",
};

export function renderOutputRunStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: OutputRunStepCallbacks = {},
  runtime: OutputRunRuntimeState = INITIAL_OUTPUT_RUN_RUNTIME
): void {
  container.replaceChildren();

  const ctx = stepContext(state);
  const shell = createStepShell("output_run", "Output / Run");
  container.appendChild(shell.root);

  if (ctx === null) {
    const empty = document.createElement("p");
    empty.className = "workflow-step-empty";
    empty.setAttribute("data-step-empty", "");
    empty.textContent = EMPTY_MESSAGE;
    shell.body.appendChild(empty);
    return;
  }

  const intro = document.createElement("div");
  intro.className = "output-run-intro";
  const introCopy = document.createElement("div");
  const eyebrow = document.createElement("span");
  eyebrow.className = "output-run-eyebrow";
  eyebrow.textContent = "Final review";
  const title = document.createElement("h3");
  title.textContent = ctx.card.title;
  const copy = document.createElement("p");
  copy.textContent = "Confirm output settings, validate the active configuration, then use the existing run pipeline.";
  introCopy.append(eyebrow, title, copy);
  intro.append(introCopy, createChip(runChipLabel(runtime), runChipTone(runtime)));
  shell.body.appendChild(intro);

  renderOutputSettings(ctx, shell.body, shell.advanced, callbacks);
  shell.body.appendChild(renderReadiness(state, ctx, runtime));
  shell.body.appendChild(renderLifecycle(runtime));
  shell.body.appendChild(renderActions(callbacks, runtime));
}

function renderOutputSettings(
  ctx: NonNullable<ReturnType<typeof stepContext>>,
  body: HTMLElement,
  advanced: () => HTMLElement,
  callbacks: OutputRunStepCallbacks
): void {
  const section = document.createElement("section");
  section.className = "output-settings";
  section.setAttribute("data-output-knobs", "");
  const heading = document.createElement("div");
  heading.className = "output-section-heading";
  const title = document.createElement("h3");
  title.textContent = "Output settings";
  const note = document.createElement("p");
  note.textContent = "Paths and cadence come from the active SimConfig output contract.";
  heading.append(title, note);
  section.appendChild(heading);

  const curated = stepKnobPaths(ctx.card, OUTPUT_PREFIXES).filter(
    (path) => exposureLevelOf(ctx.card, path) !== "hidden"
  );
  const paths = uniquePaths([
    ...CORE_OUTPUT_PATHS.filter((path) => resolveFieldSpec(ctx.spec, path) !== null),
    ...curated,
  ]);
  const mode = currentValueAt(ctx.formState, "output.mode");

  const grid = document.createElement("div");
  grid.className = "output-settings-grid";
  for (const path of paths) {
    if (path === "output.time_interval" && mode !== "time_interval") continue;
    const knob = renderTypedPhysicsKnob(
      ctx,
      path,
      OUTPUT_LABELS[path] ?? knobLabel(ctx.card, path),
      callbacks.onChange
    );
    if (isAdvancedLevel(exposureLevelOf(ctx.card, path))) advanced().appendChild(knob);
    else grid.appendChild(knob);
  }

  if (grid.childElementCount === 0) {
    const empty = document.createElement("p");
    empty.className = "output-note";
    empty.setAttribute("data-output-empty", "");
    empty.textContent = "Schema defaults apply — no editable output leaves are available.";
    grid.appendChild(empty);
  }
  section.appendChild(grid);
  body.appendChild(section);
}

function renderReadiness(
  state: WorkflowAppState,
  ctx: NonNullable<ReturnType<typeof stepContext>>,
  runtime: OutputRunRuntimeState
): HTMLElement {
  const section = document.createElement("section");
  section.className = "run-readiness";
  section.setAttribute("data-run-readiness", "");
  const heading = document.createElement("div");
  heading.className = "output-section-heading";
  const title = document.createElement("h3");
  title.textContent = "Readiness checklist";
  const note = document.createElement("p");
  note.textContent = "Run always validates again before execution.";
  heading.append(title, note);
  section.appendChild(heading);

  const outputValue = currentValueAt(ctx.formState, "output.directory");
  const outputDefault = resolveFieldSpec(ctx.spec, "output.directory")?.default;
  const outputDirectory = String(outputValue ?? outputDefault ?? "").trim();
  const meshPath = String(currentValueAt(ctx.formState, "mesh.file") ?? state.mesh?.path ?? "").trim();
  const checks: Array<[string, string, "ready" | "pending" | "blocked"]> = [
    ["Workflow selected", ctx.card.title, "ready"],
    ["Mesh source", meshPath || "Choose a mesh before running", meshPath ? "ready" : "blocked"],
    [
      "Output directory",
      outputDirectory || "Set an output directory",
      outputDirectory ? "ready" : "blocked",
    ],
    validationReadiness(runtime),
  ];

  const list = document.createElement("ul");
  list.className = "run-readiness-list";
  for (const [label, detail, status] of checks) {
    const row = document.createElement("li");
    row.dataset["readinessState"] = status;
    const mark = document.createElement("span");
    mark.className = "run-readiness-mark";
    mark.setAttribute("aria-hidden", "true");
    mark.textContent = status === "ready" ? "✓" : status === "blocked" ? "!" : "·";
    const text = document.createElement("span");
    const strong = document.createElement("strong");
    strong.textContent = label;
    const small = document.createElement("small");
    small.textContent = detail;
    text.append(strong, small);
    row.append(mark, text);
    list.appendChild(row);
  }
  section.appendChild(list);
  return section;
}

function validationReadiness(
  runtime: OutputRunRuntimeState
): [string, string, "ready" | "pending" | "blocked"] {
  if (runtime.validation === "valid") return ["Validation", "No blocking errors", "ready"];
  if (runtime.validation === "invalid") {
    return [
      "Validation",
      `${runtime.validationErrorCount} blocking error${runtime.validationErrorCount === 1 ? "" : "s"}`,
      "blocked",
    ];
  }
  if (runtime.validation === "failed") {
    return ["Validation", runtime.validationMessage ?? "Validation request failed", "blocked"];
  }
  return [
    "Validation",
    runtime.validation === "validating" ? "Checking active configuration…" : "Not checked in this session",
    "pending",
  ];
}

function renderLifecycle(runtime: OutputRunRuntimeState): HTMLElement {
  const grid = document.createElement("div");
  grid.className = "output-lifecycle-grid";
  grid.setAttribute("data-output-lifecycle", "");
  grid.append(
    lifecycleCard(
      "Validation",
      validationTitle(runtime),
      validationDetail(runtime),
      runtime.validation === "invalid" || runtime.validation === "failed" ? "danger" : runtime.validation === "valid" ? "success" : "neutral",
      "validation"
    ),
    lifecycleCard(
      "Run status",
      runTitle(runtime),
      runDetail(runtime),
      runtime.run === "failed" ? "danger" : runtime.run === "done" ? "success" : runtime.run === "running" ? "info" : "neutral",
      "run"
    )
  );
  return grid;
}

function lifecycleCard(
  eyebrowText: string,
  titleText: string,
  detailText: string,
  tone: "neutral" | "success" | "danger" | "info",
  kind: string
): HTMLElement {
  const card = document.createElement("article");
  card.className = "output-lifecycle-card";
  card.dataset["tone"] = tone;
  card.setAttribute("data-lifecycle-card", kind);
  const eyebrow = document.createElement("span");
  eyebrow.textContent = eyebrowText;
  const title = document.createElement("strong");
  title.textContent = titleText;
  const detail = document.createElement("p");
  detail.textContent = detailText;
  card.append(eyebrow, title, detail);
  return card;
}

function renderActions(
  callbacks: OutputRunStepCallbacks,
  runtime: OutputRunRuntimeState
): HTMLElement {
  const actions = document.createElement("div");
  actions.className = "output-run-actions";
  actions.setAttribute("data-output-actions", "");
  const running = runtime.run === "running";

  const save = createButton("Save YAML", { variant: "quiet", onClick: callbacks.onSave });
  save.setAttribute("data-save-trigger", "");
  const validate = createButton("Validate", {
    variant: "secondary",
    disabled: runtime.validation === "validating" || running,
    loading: runtime.validation === "validating",
    onClick: callbacks.onValidate,
  });
  validate.setAttribute("data-validate-trigger", "");
  const run = createButton("Run Simulation", {
    variant: "primary",
    disabled: running || runtime.validation === "validating",
    loading: running,
    onClick: callbacks.onRun,
  });
  run.setAttribute("data-run-trigger", "");
  actions.append(save, validate, run);

  if (running) {
    const cancel = createButton("Cancel run", {
      variant: "danger",
      onClick: callbacks.onCancel,
    });
    cancel.setAttribute("data-cancel-trigger", "");
    actions.appendChild(cancel);
  }
  return actions;
}

function validationTitle(runtime: OutputRunRuntimeState): string {
  if (runtime.validation === "valid") return "Ready";
  if (runtime.validation === "invalid") return "Needs attention";
  if (runtime.validation === "validating") return "Validating";
  if (runtime.validation === "failed") return "Validation failed";
  return "Not checked";
}

function validationDetail(runtime: OutputRunRuntimeState): string {
  if (runtime.validation === "valid") return "The active configuration has no blocking errors.";
  if (runtime.validation === "invalid") {
    return `${runtime.validationErrorCount} blocking error${runtime.validationErrorCount === 1 ? "" : "s"} must be resolved.`;
  }
  if (runtime.validation === "validating") return "The active shell state is being checked.";
  if (runtime.validation === "failed") return runtime.validationMessage ?? "The validation request could not complete.";
  return "Validate now, or Run Simulation to validate automatically.";
}

function runTitle(runtime: OutputRunRuntimeState): string {
  if (runtime.run === "running") return "Running";
  if (runtime.run === "done") return "Completed";
  if (runtime.run === "failed") return "Failed";
  if (runtime.run === "cancelled") return "Cancelled";
  return "Idle";
}

function runDetail(runtime: OutputRunRuntimeState): string {
  if (runtime.run === "running") return "Output is streaming into the existing Run inspector pane.";
  if (runtime.run === "done") return "The simulation exited successfully.";
  if (runtime.run === "failed") {
    return runtime.exitCode === undefined
      ? "The run failed before an exit code was reported."
      : `The simulation exited with code ${runtime.exitCode}.`;
  }
  if (runtime.run === "cancelled") return "Cancellation completed through the active run controller.";
  return "No simulation is currently active.";
}

function runChipLabel(runtime: OutputRunRuntimeState): string {
  return runtime.run === "idle" ? "not started" : runTitle(runtime).toLowerCase();
}

function runChipTone(
  runtime: OutputRunRuntimeState
): "neutral" | "success" | "danger" | "info" | "warning" {
  if (runtime.run === "done") return "success";
  if (runtime.run === "failed") return "danger";
  if (runtime.run === "running") return "info";
  if (runtime.run === "cancelled") return "warning";
  return "neutral";
}

function uniquePaths(paths: readonly string[]): string[] {
  return [...new Set(paths)];
}
