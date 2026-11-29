/**
 * Fallback workflow rail when no authoring profile is mounted (provider
 * navigation is `src/authoring/page_nav.ts`). Reachability comes from
 * `canEnterStep`; a disabled step stays visible with its reason.
 */

import { canEnterStep, isEngineLive, WORKFLOW_STEP_ORDER } from "./workflow_store.ts";
import type { WorkflowAppState, WorkflowStepId } from "./workflow_types.ts";

const STEP_LABELS: Record<string, string> = {
  choose: "Choose",
  mesh: "Mesh",
  physics: "Physics",
  materials: "Materials",
  regions_bcs: "Regions/BCs",
  solver: "Solver",
  output_run: "Output/Run",
  complete: "Complete configuration",
};

/** Reason on a disabled step of a live engine with no workflow selected yet. */
const DISABLED_STEP_REASON_NO_WORKFLOW = "choose a workflow first";

/** Reason on a disabled step of a planned engine; no workflow selection can fix it. */
const DISABLED_STEP_REASON_PLANNED_ENGINE = "engine not live yet";

/** Render the rail into `container`; clicks are reported through `onSelectStep`. */
export function renderStepper(
  state: WorkflowAppState,
  container: HTMLElement,
  onSelectStep: (step: WorkflowStepId) => void
): void {
  container.replaceChildren();

  const activeWorkflow = state.workflows?.workflows.find((card) => card.id === state.workflowId);
  const context = document.createElement("section");
  context.className = "workflow-stepper-context";
  context.setAttribute("data-active-workflow", activeWorkflow?.id ?? "");
  const eyebrow = document.createElement("p");
  eyebrow.textContent = activeWorkflow ? "Active workflow" : "Workflow rail";
  context.appendChild(eyebrow);
  const title = document.createElement("strong");
  title.textContent = activeWorkflow?.title ?? "No workflow selected";
  context.appendChild(title);
  if (activeWorkflow) {
    const detail = document.createElement("span");
    detail.textContent = `${activeWorkflow.ui_status} · ${activeWorkflow.confidence} confidence`;
    context.appendChild(detail);
  }
  container.appendChild(context);

  const rail = document.createElement("ol");
  rail.className = "workflow-stepper";
  rail.setAttribute("data-workflow-stepper", "");
  rail.setAttribute("aria-label", "Workflow steps");
  const currentIndex = WORKFLOW_STEP_ORDER.indexOf(state.currentStep);

  WORKFLOW_STEP_ORDER.forEach((step, index) => {
    const enabled = canEnterStep(state, step);
    const isCurrent = state.currentStep === step;
    const isCompleted = state.workflowId !== null && index < currentIndex;
    const stepState = isCurrent ? "current" : isCompleted ? "completed" : enabled ? "available" : "locked";

    const li = document.createElement("li");
    li.className = "workflow-stepper-item";
    li.setAttribute("data-step", step);
    li.setAttribute("data-step-state", stepState);
    if (isCurrent) li.setAttribute("data-current", "");

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "workflow-stepper-button";
    btn.setAttribute("aria-current", isCurrent ? "step" : "false");
    const number = document.createElement("span");
    number.className = "workflow-stepper-number";
    number.textContent = isCompleted ? "✓" : String(index + 1);
    number.setAttribute("aria-hidden", "true");
    btn.appendChild(number);
    const label = document.createElement("span");
    label.className = "workflow-stepper-label";
    const labelText = document.createElement("span");
    const stepLabel = STEP_LABELS[step] ?? step;
    labelText.textContent = stepLabel;
    label.appendChild(labelText);
    btn.appendChild(label);

    if (enabled) {
      if (isCurrent) btn.setAttribute("aria-label", `${stepLabel}, current step`);
      else if (isCompleted) btn.setAttribute("aria-label", `${stepLabel}, completed`);
      btn.addEventListener("click", () => onSelectStep(step));
    } else {
      const reason = isEngineLive(state)
        ? DISABLED_STEP_REASON_NO_WORKFLOW
        : DISABLED_STEP_REASON_PLANNED_ENGINE;
      btn.disabled = true;
      btn.title = reason;
      btn.setAttribute("data-step-disabled-reason", reason);
      btn.setAttribute("aria-label", `${stepLabel}, unavailable: ${reason}`);
      const reasonText = document.createElement("small");
      reasonText.className = "workflow-stepper-reason";
      reasonText.textContent = reason;
      label.appendChild(reasonText);
    }

    li.appendChild(btn);
    rail.appendChild(li);
  });

  container.appendChild(rail);
}
