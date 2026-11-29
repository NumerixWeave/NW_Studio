/**
 * Reducer for navigation state (app, workflow, step, expert mode). `spec`,
 * `constraints`, `formState`, `mesh` and validation results are caches that
 * `SELECT_ENGINE` clears so they never leak across an engine switch.
 */

import type { AppId } from "../platform/app_catalog.ts";
import type {
  EngineInfo,
  FormState,
  WorkflowAppState,
  WorkflowCatalog,
  WorkflowStepId,
} from "./workflow_types.ts";

export const WORKFLOW_STEP_ORDER: readonly WorkflowStepId[] = [
  "choose",
  "mesh",
  "physics",
  "materials",
  "regions_bcs",
  "solver",
  "output_run",
];

export function firstLiveAppId(engines: readonly EngineInfo[]): AppId | null {
  return engines.find((engine) => engine.status === "live")?.app ?? null;
}

export function initialAppId(engines: readonly EngineInfo[]): AppId | null {
  return firstLiveAppId(engines) ?? engines[0]?.app ?? null;
}

/** Build the default `WorkflowAppState`, before `GET /api/apps` resolves. */
export function createInitialState(engines: EngineInfo[] = []): WorkflowAppState {
  return {
    engines,
    appId: initialAppId(engines),
    spec: null,
    workflows: null,
    constraints: null,
    uiState: [],
    workflowId: null,
    currentStep: "choose",
    formState: {},
    mesh: null,
    schemaValidation: null,
    workflowValidation: null,
    dirty: false,
    expertMode: false,
  };
}

export function isEngineLive(state: WorkflowAppState): boolean {
  return state.engines.some((e) => e.app === state.appId && e.status === "live");
}

/** True iff a workflow may be selected; a planned engine has no catalogue. */
export function canSelectWorkflow(state: WorkflowAppState): boolean {
  return isEngineLive(state);
}

/**
 * True iff `step` may be entered. `"choose"` and `"complete"` are always
 * reachable, so a provider cannot hide the schema editor; other steps need a
 * live engine and a selected workflow. Profile pages use page_nav instead.
 */
export function canEnterStep(state: WorkflowAppState, step: WorkflowStepId): boolean {
  if (step === "choose" || step === "complete") return true;
  return isEngineLive(state) && state.workflowId !== null;
}

export type WorkflowAction =
  | { type: "SET_ENGINES"; engines: EngineInfo[] }
  | { type: "SELECT_ENGINE"; appId: AppId }
  | { type: "SET_WORKFLOWS"; workflows: WorkflowCatalog }
  | { type: "SELECT_WORKFLOW"; workflowId: string; defaultPatch?: Record<string, string> }
  | { type: "SET_STEP"; step: WorkflowStepId }
  | { type: "SET_EXPERT_MODE"; expertMode: boolean };

/** The single transition function; invalid transitions return `state` unchanged instead of throwing. */
export function reduce(state: WorkflowAppState, action: WorkflowAction): WorkflowAppState {
  switch (action.type) {
    case "SET_ENGINES": {
      const engines = action.engines;
      const currentStillPresent =
        state.appId !== null && engines.some((engine) => engine.app === state.appId);
      const appId = currentStillPresent ? state.appId : initialAppId(engines);
      if (appId === state.appId) {
        return { ...state, engines };
      }
      return {
        ...clearAppScoped(state),
        engines,
        appId,
      };
    }

    case "SELECT_ENGINE": {
      if (action.appId === state.appId) return state;
      return {
        ...clearAppScoped(state),
        appId: action.appId,
      };
    }

    case "SET_WORKFLOWS":
      return { ...state, workflows: action.workflows };

    case "SELECT_WORKFLOW": {
      if (!canSelectWorkflow(state)) return state;
      // The card's `default_patch` is applied here, not in the picker, so the reducer
      // stays the single writer of formState.
      const formState = action.defaultPatch
        ? applyDefaultPatch(state.formState, action.defaultPatch)
        : state.formState;
      return {
        ...state,
        workflowId: action.workflowId,
        currentStep: "mesh",
        dirty: true,
        formState,
      };
    }

    case "SET_STEP": {
      if (!canEnterStep(state, action.step)) return state;
      return { ...state, currentStep: action.step };
    }

    case "SET_EXPERT_MODE":
      return { ...state, expertMode: action.expertMode };

    default:
      return state;
  }
}

function clearAppScoped(state: WorkflowAppState): WorkflowAppState {
  return {
    ...state,
    spec: null,
    workflows: null,
    constraints: null,
    uiState: [],
    workflowId: null,
    currentStep: "choose",
    formState: {},
    mesh: null,
    schemaValidation: null,
    workflowValidation: null,
    dirty: false,
  };
}

const ARRAY_WILDCARD_SEGMENT_RE = /^([^[\]]+)\[\]$/;

/**
 * Write `value` at `dottedPath` in a freshly cloned tree. A trailing-`[]`
 * segment (`"materials[].Elastic.model"`) resolves to index 0, created if
 * absent; any other bracket shape throws.
 */
function setDottedPath(root: Record<string, unknown>, dottedPath: string, value: string): void {
  const parts = dottedPath.split(".");
  let cur: Record<string, unknown> = root;
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i] as string;
    const isLast = i === parts.length - 1;

    const arrayMatch = ARRAY_WILDCARD_SEGMENT_RE.exec(part);
    if (arrayMatch) {
      if (isLast) {
        // A bracket segment as the terminal component has no defined write target.
        throw new Error(
          `applyDefaultPatch: array-wildcard segment "${part}" cannot be the terminal ` +
            `path component in "${dottedPath}"`
        );
      }
      const key = arrayMatch[1] as string;
      const existing = cur[key];
      const arr: unknown[] = Array.isArray(existing) ? existing : [];
      if (!Array.isArray(existing)) cur[key] = arr;
      let elem = arr[0];
      if (!elem || typeof elem !== "object" || Array.isArray(elem)) {
        elem = {};
        arr[0] = elem;
      }
      cur = elem as Record<string, unknown>;
      continue;
    }

    if (part.includes("[") || part.includes("]")) {
      throw new Error(
        `applyDefaultPatch: unsupported bracket segment "${part}" in "${dottedPath}"`
      );
    }

    if (isLast) {
      cur[part] = value;
      return;
    }
    const next = cur[part];
    if (next && typeof next === "object" && !Array.isArray(next)) {
      cur = next as Record<string, unknown>;
    } else {
      const created: Record<string, unknown> = {};
      cur[part] = created;
      cur = created;
    }
  }
}

/**
 * Apply a card's `default_patch` (dotted path → string, no coercion) onto a copy
 * of `formState`. Distinct from `patch.ts` auto-fixes, which show a diff.
 */
export function applyDefaultPatch(
  formState: FormState,
  patch: Record<string, string>
): FormState {
  // Clone so anything holding the previous formState, such as a rendered form
  // binding, is never mutated. FormState is JSON-serializable by construction.
  const next = JSON.parse(JSON.stringify(formState)) as Record<string, unknown>;
  for (const [path, value] of Object.entries(patch)) {
    setDottedPath(next, path, value);
  }
  return next as FormState;
}
