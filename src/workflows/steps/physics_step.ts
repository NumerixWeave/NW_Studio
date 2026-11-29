/**
 * Fallback Physics card when no authoring profile is mounted. Renders the
 * workflow's curated `physics.*` knobs with option state from provider
 * `ui_state`; `hidden` knobs are omitted.
 */

import {
  createStepShell,
  exposureLevelOf,
  isAdvancedLevel,
  knobLabel,
  renderTypedPhysicsKnob,
  stepContext,
  stepKnobPaths,
  workflowOwnedValue,
} from "./step_kit.ts";
import { createChip, createStatePanel } from "../../ui/components.ts";
import type { FormStateValue } from "../../types.ts";
import type { WorkflowAppState } from "../workflow_types.ts";

export interface PhysicsStepCallbacks {
  /** A physics choice changed; the caller writes it to `formState` and re-renders so dependents update. */
  onChange?: (path: string, value: FormStateValue) => void;
}

const PHYSICS_PREFIXES = ["physics."] as const;
const EMPTY_MESSAGE = "Choose a workflow to configure its physics.";

export function renderPhysicsStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: PhysicsStepCallbacks = {}
): void {
  container.replaceChildren();

  const ctx = stepContext(state);
  const shell = createStepShell("physics", "Physics");
  container.appendChild(shell.root);

  if (ctx === null) {
    const empty = createStatePanel({
      state: "empty",
      title: "Choose a workflow",
      message: EMPTY_MESSAGE,
    });
    empty.classList.add("workflow-step-empty");
    empty.setAttribute("data-step-empty", "");
    shell.body.appendChild(empty);
    return;
  }

  const paths = stepKnobPaths(ctx.card, PHYSICS_PREFIXES).filter(
    (path) => exposureLevelOf(ctx.card, path) !== "hidden"
  );
  const overview = document.createElement("header");
  overview.className = "physics-step-overview";
  overview.setAttribute("data-physics-overview", "");
  const overviewCopy = document.createElement("div");
  const eyebrow = document.createElement("p");
  eyebrow.className = "physics-step-eyebrow";
  eyebrow.textContent = "Schema-driven configuration";
  const title = document.createElement("strong");
  title.textContent = ctx.card.title;
  const note = document.createElement("p");
  note.textContent =
    "Controls and availability come from the active workflow, form schema, and constraint manifest.";
  overviewCopy.append(eyebrow, title, note);
  const meta = document.createElement("div");
  meta.className = "physics-step-meta";
  meta.append(
    createChip(`${paths.length} exposed fields`, "info"),
    createChip(ctx.card.confidence, ctx.card.confidence === "high" ? "success" : "warning")
  );
  overview.append(overviewCopy, meta);
  shell.root.insertBefore(overview, shell.body);

  if (paths.length === 0) {
    shell.body.appendChild(
      createStatePanel({
        state: "empty",
        title: "No guided physics fields",
        message: "This workflow does not expose physics controls in guided mode.",
      })
    );
    return;
  }

  const lockedCount = paths.filter(
    (path) => workflowOwnedValue(ctx.card, path) !== null
  ).length;
  if (lockedCount > 0) {
    const locked = createStatePanel({
      state: "locked",
      title: `${lockedCount} workflow-owned ${lockedCount === 1 ? "value" : "values"}`,
      message: "Locked values are part of the selected workflow. Choose another workflow to change them.",
    });
    locked.setAttribute("data-physics-lock-summary", "");
    shell.body.appendChild(locked);
  }

  const primaryGroups = new Map<string, string[]>();
  const advancedGroups = new Map<string, string[]>();
  for (const path of paths) {
    const level = exposureLevelOf(ctx.card, path);
    const groupName = path.split(".")[1] ?? "general";
    const groups = isAdvancedLevel(level) ? advancedGroups : primaryGroups;
    const group = groups.get(groupName) ?? [];
    group.push(path);
    groups.set(groupName, group);
  }

  renderGroups(primaryGroups, shell.body, state, callbacks.onChange);
  if (advancedGroups.size > 0) {
    const advanced = shell.advanced();
    advanced.classList.add("physics-step-groups");
    renderGroups(advancedGroups, advanced, state, callbacks.onChange);
  }
}

function renderGroups(
  groups: Map<string, string[]>,
  host: HTMLElement,
  state: WorkflowAppState,
  onChange?: (path: string, value: FormStateValue) => void
): void {
  const ctx = stepContext(state);
  if (ctx === null) return;

  const grid = document.createElement("div");
  grid.className = "physics-step-groups";
  for (const [name, paths] of groups) {
    const group = document.createElement("section");
    group.className = "physics-step-group";
    group.setAttribute("data-physics-group", name);
    const heading = document.createElement("h3");
    heading.textContent = humanize(name);
    group.appendChild(heading);

    const fields = document.createElement("div");
    fields.className = "physics-step-fields";
    for (const path of paths) {
      const knob = renderTypedPhysicsKnob(ctx, path, knobLabel(ctx.card, path), onChange);
      const validation = validationMessage(state, path);
      if (validation !== null) {
        knob.dataset["uiState"] = "error";
        const control = knob.querySelector<HTMLElement>("input, select, textarea");
        control?.setAttribute("aria-invalid", "true");
        const message = document.createElement("small");
        message.className = "physics-field-validation nw-field__message";
        message.setAttribute("data-physics-validation", path);
        message.setAttribute("role", "alert");
        message.textContent = validation;
        knob.appendChild(message);
      }
      fields.appendChild(knob);
    }
    group.appendChild(fields);
    grid.appendChild(group);
  }
  host.appendChild(grid);
}

function validationMessage(state: WorkflowAppState, path: string): string | null {
  const messages: string[] = [];
  for (const error of state.schemaValidation?.errors ?? []) {
    if (error.loc.map(String).join(".") === path) messages.push(error.msg);
  }
  for (const violation of state.workflowValidation?.violations ?? []) {
    if (violation.field_path === path) messages.push(violation.message);
  }
  return messages.length > 0 ? [...new Set(messages)].join(" ") : null;
}

function humanize(value: string): string {
  return value
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .split(/\s+/)
    .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
    .join(" ");
}
