/**
 * Fallback Solver card when no authoring profile is mounted. Presets
 * (workflow-locked knobs and required/primary/common enums) render first in
 * `[data-solver-presets]`; advanced/expert knobs follow in
 * `[data-solver-raw]` behind the Advanced drawer.
 */

import {
  createStepShell,
  exposureLevelOf,
  knobLabel,
  renderTypedPhysicsKnob,
  stepContext,
  stepKnobPaths,
  workflowOwnedValue,
} from "./step_kit.ts";
import { createChip } from "../../ui/components.ts";
import type { StepRenderContext } from "./step_kit.ts";
import type { FormStateValue } from "../../types.ts";
import type { WorkflowAppState } from "../workflow_types.ts";

export interface SolverStepCallbacks {
  /** A solver choice changed; the caller writes it to `formState` and re-renders. */
  onChange?: (path: string, value: FormStateValue) => void;
}

const SOLVER_PREFIXES = ["solver.", "optimization."] as const;
const EMPTY_MESSAGE = "Choose a workflow to configure its solver.";
const NO_PRESET_NOTE = "Recommended solver defaults apply — no workflow-pinned solver settings.";
const NO_RAW_NOTE = "No advanced solver controls are exposed for this workflow.";

interface SolverGroup {
  id: string;
  title: string;
  description: string;
  matches: (path: string) => boolean;
}

const SOLVER_GROUPS: readonly SolverGroup[] = [
  {
    id: "time",
    title: "Time stepping",
    description: "Total duration, increment strategy, and integration controls.",
    matches: (path) => path.startsWith("solver.time.") || path.startsWith("solver.newmark."),
  },
  {
    id: "mechanical",
    title: "Mechanical solve",
    description: "Nonlinear method, Krylov solve, preconditioning, and convergence.",
    matches: (path) => path.startsWith("solver.mechanical."),
  },
  {
    id: "damage",
    title: "Damage solve",
    description: "Staggered phase-field strategy and inner solver configuration.",
    matches: (path) => path.startsWith("solver.damage.") || path === "solver.damage",
  },
  {
    id: "thermal",
    title: "Thermal solve",
    description: "Thermal integration, linear solve, and MCV-specific controls.",
    matches: (path) => path.startsWith("solver.thermal.") || path === "solver.thermal",
  },
  {
    id: "precision",
    title: "Optimization & precision",
    description: "Backend allocation and numerical precision from the real optimization contract.",
    matches: (path) => path.startsWith("optimization."),
  },
  {
    id: "other",
    title: "Coupling controls",
    description: "Additional solver cadence and coupling settings.",
    matches: () => true,
  },
];

/** True for locked knobs and required/primary/common exposure; `hidden` knobs are dropped. */
function isPresetKnob(ctx: StepRenderContext, path: string): boolean {
  if (workflowOwnedValue(ctx.card, path) !== null) return true;
  const level = exposureLevelOf(ctx.card, path);
  return level === "required" || level === "primary" || level === "common";
}

export function renderSolverStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: SolverStepCallbacks = {}
): void {
  container.replaceChildren();

  const ctx = stepContext(state);
  const shell = createStepShell("solver", "Solver");
  container.appendChild(shell.root);

  if (ctx === null) {
    const empty = document.createElement("p");
    empty.className = "workflow-step-empty";
    empty.setAttribute("data-step-empty", "");
    empty.textContent = EMPTY_MESSAGE;
    shell.body.appendChild(empty);
    return;
  }

  const paths = stepKnobPaths(ctx.card, SOLVER_PREFIXES).filter(
    (p) => exposureLevelOf(ctx.card, p) !== "hidden"
  );
  const presetPaths = paths.filter((p) => isPresetKnob(ctx, p));
  const rawPaths = paths.filter((p) => !isPresetKnob(ctx, p));

  const presets = document.createElement("div");
  presets.className = "solver-presets";
  presets.setAttribute("data-solver-presets", "");
  const presetsHeader = document.createElement("header");
  presetsHeader.className = "solver-profile-header";
  const profileCopy = document.createElement("div");
  const eyebrow = document.createElement("span");
  eyebrow.className = "solver-profile-eyebrow";
  eyebrow.textContent = "Workflow solver profile";
  const presetsHeading = document.createElement("h3");
  presetsHeading.className = "solver-section-heading";
  presetsHeading.textContent = ctx.card.title;
  const presetsNote = document.createElement("p");
  presetsNote.textContent = "Only fields exposed by the active workflow are shown; option states come from the constraint manifest.";
  profileCopy.append(eyebrow, presetsHeading, presetsNote);
  presetsHeader.append(profileCopy, createChip("schema driven", "primary"));
  presets.appendChild(presetsHeader);
  if (presetPaths.length === 0) {
    presets.appendChild(note(NO_PRESET_NOTE));
  } else {
    presets.appendChild(renderGroups(ctx, presetPaths, callbacks.onChange));
  }
  shell.body.appendChild(presets);

  // Raw solver fields, behind the Advanced drawer.
  const raw = document.createElement("details");
  raw.className = "solver-raw workflow-step-advanced";
  raw.setAttribute("data-solver-raw", "");
  const summary = document.createElement("summary");
  summary.textContent = "Advanced solver controls";
  raw.appendChild(summary);
  if (rawPaths.length === 0) {
    raw.appendChild(note(NO_RAW_NOTE));
  } else {
    raw.appendChild(renderGroups(ctx, rawPaths, callbacks.onChange));
  }
  shell.body.appendChild(raw);
}

function renderGroups(
  ctx: StepRenderContext,
  paths: readonly string[],
  onChange?: (path: string, value: FormStateValue) => void
): HTMLElement {
  const grid = document.createElement("div");
  grid.className = "solver-group-grid";

  const remaining = new Set(paths);
  for (const group of SOLVER_GROUPS) {
    const groupPaths = [...remaining].filter(group.matches);
    if (groupPaths.length === 0) continue;
    groupPaths.forEach((path) => remaining.delete(path));

    const section = document.createElement("section");
    section.className = "solver-group";
    section.setAttribute("data-solver-group", group.id);
    const header = document.createElement("header");
    const title = document.createElement("h4");
    title.textContent = group.title;
    const description = document.createElement("p");
    description.textContent = group.description;
    header.append(title, description);
    section.appendChild(header);

    const fields = document.createElement("div");
    fields.className = "solver-group-fields";
    for (const path of groupPaths) {
      fields.appendChild(
        renderTypedPhysicsKnob(ctx, path, knobLabel(ctx.card, path), onChange)
      );
    }
    section.appendChild(fields);
    grid.appendChild(section);
  }
  return grid;
}

function note(text: string): HTMLElement {
  const p = document.createElement("p");
  p.className = "solver-note";
  p.textContent = text;
  return p;
}
