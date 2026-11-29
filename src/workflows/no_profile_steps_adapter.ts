/**
 * Generic fixed-step renderer for providers that omit an authoring profile.
 * A supported fallback; keep provider-specific behavior out of it.
 */

import { renderMeshStep } from "./steps/mesh_step.ts";
import { renderPhysicsStep } from "./steps/physics_step.ts";
import { renderMaterialsStep } from "./steps/materials_step.ts";
import { renderRegionsBcsStep, type BoundaryConditionReference } from "./steps/regions_bcs_step.ts";
import { renderSolverStep } from "./steps/solver_step.ts";
import {
  INITIAL_OUTPUT_RUN_RUNTIME,
  renderOutputRunStep,
  type OutputRunRuntimeState,
  type RunViewState,
  type ValidationViewState,
} from "./steps/output_run_step.ts";
import type { MaterialEntry } from "../region_matrix.ts";
import type { FormStateValue } from "../types.ts";
import type { MeshFacts, WorkflowAppState, WorkflowStepId } from "./workflow_types.ts";

export type {
  BoundaryConditionReference as NoProfileBoundaryConditionReference,
  MaterialEntry as NoProfileMaterialEntry,
  OutputRunRuntimeState as NoProfileOutputRunRuntimeState,
  RunViewState as NoProfileRunViewState,
  ValidationViewState as NoProfileValidationViewState,
};

export function createNoProfileOutputRunRuntime(): OutputRunRuntimeState {
  return { ...INITIAL_OUTPUT_RUN_RUNTIME };
}

export interface NoProfileStepCallbacks {
  onMesh: (facts: MeshFacts) => void;
  onFormChange: (path: string, value: FormStateValue) => void;
  onToggleMaterial: (index: number, block: string, add: boolean) => void;
  onAddMaterial: () => void;
  onRemoveMaterial: (index: number) => void;
  onMaterialChange: () => void;
  onRegionChange: (materials: MaterialEntry[]) => void;
  onBoundaryRegionChange: (reference: BoundaryConditionReference, value: string) => void;
  onSave: () => void;
  onValidate: () => void;
  onRun: () => void;
  onCancel: () => void;
}

export function renderNoProfileWorkflowStep(
  step: WorkflowStepId,
  state: WorkflowAppState,
  host: HTMLElement,
  callbacks: NoProfileStepCallbacks,
  runtime: OutputRunRuntimeState
): void {
  switch (step) {
    case "mesh":
      renderMeshStep(state, host, { onMesh: callbacks.onMesh });
      return;
    case "physics":
      renderPhysicsStep(state, host, { onChange: callbacks.onFormChange });
      return;
    case "materials":
      renderMaterialsStep(state, host, {
        onToggleBlock: callbacks.onToggleMaterial,
        onAddMaterial: callbacks.onAddMaterial,
        onRemoveMaterial: callbacks.onRemoveMaterial,
        onMaterialChange: callbacks.onMaterialChange,
      });
      return;
    case "regions_bcs":
      renderRegionsBcsStep(state, host, {
        onRegionChange: callbacks.onRegionChange,
        onBcRegionChange: callbacks.onBoundaryRegionChange,
        onFormChange: callbacks.onMaterialChange,
        onBcPathChange: (path, value) => callbacks.onFormChange(path.split("/").join("."), value),
      });
      return;
    case "solver":
      renderSolverStep(state, host, { onChange: callbacks.onFormChange });
      return;
    case "output_run":
      renderOutputRunStep(state, host, {
        onChange: callbacks.onFormChange,
        onSave: callbacks.onSave,
        onValidate: callbacks.onValidate,
        onRun: callbacks.onRun,
        onCancel: callbacks.onCancel,
      }, runtime);
      return;
  }
}
