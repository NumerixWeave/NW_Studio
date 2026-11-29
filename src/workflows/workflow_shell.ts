/**
 * Assembles the workflow shell: engine switch, step rail or provider page nav,
 * the active step, and the inspector tabs. Machine transitions go through
 * `workflow_store.reduce`; other writes update state and call `render()`.
 * Option enablement comes from provider `ui_state`, never from the shell.
 */

import { renderEngineSwitch } from "./workflow_picker.ts";
import { renderWorkflowPicker } from "./workflow_picker.ts";
import { renderStepper } from "./stepper.ts";
import { reduce, createInitialState, initialAppId } from "./workflow_store.ts";
import {
  renderInspectorTabs,
  type InspectorTabBadge,
} from "./inspector_tabs.ts";
import { createIssuesTab } from "./inspector/issues_tab.ts";
import { createYamlTab } from "./inspector/yaml_tab.ts";
import { mountDiagnosticInspector } from "../inspector/issues_tab.ts";
import { mountDocumentInspector } from "../inspector/document_tab.ts";
import type { EvaluationController } from "../platform/evaluation_controller.ts";
import { createFlowtraceTab } from "./inspector/flowtrace_tab.ts";
import { createRunTab } from "./inspector/run_tab.ts";
import { mountExpertEditor } from "./expert_editor_bridge.ts";
import {
  captureInteractionState,
  restoreInteractionState,
  type InteractionCheckpoint,
} from "./interaction_state.ts";
import type { AppId } from "../platform/app_catalog.ts";
import {
  asFormState,
  createDocumentStore,
  toJsonPointer,
  type DocumentStore,
  type SimulationDocument,
} from "../platform/document_store.ts";

import {
  createNoProfileOutputRunRuntime,
  renderNoProfileWorkflowStep,
  type NoProfileBoundaryConditionReference,
  type NoProfileMaterialEntry,
  type NoProfileOutputRunRuntimeState,
  type NoProfileRunViewState,
  type NoProfileValidationViewState,
} from "./no_profile_steps_adapter.ts";

import type { RenderFormOptions } from "../form_renderer.ts";
import type { RunPane, RunStateListener } from "../platform/run_store.ts";
import type { FormStateValue } from "../types.ts";
import type {
  ConstraintManifest,
  EngineInfo,
  FormSpec,
  FormState,
  MeshFacts,
  ValidateResponse,
  WorkflowAppState,
  WorkflowStepId,
} from "./workflow_types.ts";
import type { WorkflowCatalog } from "./workflow_types.ts";
import {
  createAuthoringRuntime,
  interpretAuthoringProfile,
  type AuthoringRuntime,
  type InterpretResult,
} from "../authoring/authoring_runtime.ts";
import {
  firstReachableProviderPage,
  renderPageNav,
} from "../authoring/page_nav.ts";
import { createWidgetRegistry } from "../authoring/widget_registry.ts";
import type { CatalogChoice } from "../authoring/authoring_types.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { getResourceController } from "../platform/resource_controller.ts";

export interface EngineData {
  catalog: WorkflowCatalog | null;
  manifest: ConstraintManifest | null;
  spec: FormSpec | null;
  /** Provider authoring profile; when present it drives page navigation. */
  authoringProfile?: unknown | null;
  authoringCatalogs?: readonly CatalogChoice[];
  authoringSchema?: JsonSchema | null;
}

/** Everything the shell renders, injected rather than fetched. */
export interface WorkflowShellData {
  engines: EngineInfo[];
  /** Per-app catalogue, manifest and spec; the active application's entry drives the shell. */
  engineData: Partial<Record<AppId, EngineData>>;
}

export interface WorkflowShellOptions {
  validate?: RenderFormOptions["validate"];
  onOpen?: () => void;
  /** Fired by the Output/Run step's Run button; the shell owns no run pipeline. */
  onRun?: (state: WorkflowAppState) => void;
  onSave?: (state: WorkflowAppState) => void;
  onValidate?: (state: WorkflowAppState) => void;
  /** Forwarded to the inspector Run tab; fires on every run-state transition. */
  onRunState?: RunStateListener;
  /** Re-point the app at the folder containing the Python `.venv`; renders a "Locate venv" button when set. */
  onLocateVenv?: () => void;
  /** Restart the capability service; renders a "Reload sidecar" button when set. */
  onReloadSidecar?: () => void;
  /** The application the shell starts on (first live catalog row when omitted). */
  initialAppId?: AppId | null;
  documentStore?: DocumentStore;
  /** Confirm discarding a dirty document before an app switch; defaults to `window.confirm`. */
  confirmDiscard?: () => boolean;
  onSessionClose?: () => void;
  knownWidgetIds?: Iterable<string>;
  /** Provider evaluation controller; patch/replace on the store schedules it. */
  evaluation?: EvaluationController;
}

export interface WorkflowShellController {
  getState: () => WorkflowAppState;
  /** Switch the active application (confirms if dirty, then closes the previous document). */
  selectEngine: (appId: AppId) => void;
  /** Click a workflow card by id on the choose step (the real picker → reducer path). */
  pickWorkflow: (workflowId: string) => void;
  /** Move to a rail step; the reducer silently rejects unreachable steps. */
  selectStep: (step: WorkflowStepId) => void;
  setExpertMode: (on: boolean) => void;
  /** Write a value at a dotted path and re-render so dependent option states re-derive. */
  setFormValue: (path: string, value: FormStateValue) => void;
  /** Stash probed mesh facts as if the Mesh step's picker fired. */
  setMesh: (facts: MeshFacts) => void;
  /** Replace the whole `formState` with a loaded config (the only YAML-to-state transfer). */
  loadConfig: (config: FormState) => void;
  syncDocument: (document: SimulationDocument) => void;
  getDocument: () => SimulationDocument;
  /** Cancel/isRunning adapter over the process-wide run controller; there is no second pipeline. */
  getRunPane: () => RunPane | null;
  setValidationState: (
    validation: NoProfileValidationViewState,
    errorCount?: number,
    message?: string,
    warningCount?: number
  ) => void;
  setRunViewState: (run: NoProfileRunViewState, detail?: { exitCode?: number }) => void;
  root: HTMLElement;
}

/** Center step-host renderers, keyed by step id (`"choose"` is the picker). */
type StepHost = HTMLElement;

/** Mount the workflow shell into `container` and return its controller. */
export function mountWorkflowShell(
  container: HTMLElement,
  data: WorkflowShellData,
  opts: WorkflowShellOptions = {}
): WorkflowShellController {
  const documents = opts.documentStore ?? createDocumentStore();
  const appId =
    opts.initialAppId !== undefined ? opts.initialAppId : initialAppId(data.engines);

  let state: WorkflowAppState = {
    ...createInitialState(data.engines),
    appId,
  };
  const initialDoc = documents.getState();
  if (initialDoc.appId == null && appId != null) {
    documents.dispatch({
      type: "replace",
      document: { ...initialDoc, appId, authored: state.formState },
    });
  } else if (initialDoc.authored && typeof initialDoc.authored === "object") {
    state = {
      ...state,
      formState: asFormState(initialDoc.authored) as FormState,
      dirty: initialDoc.dirty,
      mesh: initialDoc.mesh,
      appId: initialDoc.appId ?? appId,
    };
  }
  state = { ...state, uiState: documents.getState().uiState };
  let outputRunRuntime: NoProfileOutputRunRuntimeState = createNoProfileOutputRunRuntime();
  let validationWarningCount = 0;
  let renderedSurfaceKey: string | null = null;
  let expertSearchQuery = "";
  const interactionBySurface = new Map<string, InteractionCheckpoint>();
  let authoring: InterpretResult | null = null;
  let authoringRuntime: AuthoringRuntime | null = null;
  applyEngineData(appId);
  loadAuthoring(appId);

  container.replaceChildren();
  const root = document.createElement("div");
  root.className = "workflow-shell";
  root.setAttribute("data-workflow-shell", "");
  root.setAttribute("data-inspector-collapsed", "false");
  root.setAttribute("aria-label", "NumerixWeave configuration workspace");

  const skipLink = document.createElement("a");
  skipLink.className = "nw-skip-link";
  skipLink.href = "#workflow-main";
  skipLink.textContent = "Skip to configuration";
  root.appendChild(skipLink);

  const header = document.createElement("div");
  header.className = "workflow-shell-header";
  header.setAttribute("data-shell-header", "");

  const context = document.createElement("div");
  context.className = "workflow-shell-context";

  const contextLabel = document.createElement("span");
  contextLabel.className = "workflow-shell-context-label";
  contextLabel.textContent = "Configuration workspace";
  context.appendChild(contextLabel);

  const contextTitle = document.createElement("strong");
  contextTitle.className = "workflow-shell-context-title";
  contextTitle.textContent = "Guided workflow";
  context.appendChild(contextTitle);

  // `SimConfig.name` is required but no curated step exposes it. The field lives
  // in the header, which render() never rebuilds, so typing is never reset.
  const nameField = document.createElement("label");
  nameField.className = "workflow-shell-name-field";
  const nameLabel = document.createElement("span");
  nameLabel.className = "workflow-shell-name-label";
  nameLabel.textContent = "Simulation name";
  const nameInput = document.createElement("input");
  nameInput.type = "text";
  nameInput.className = "workflow-shell-name-input";
  nameInput.setAttribute("data-shell-name-input", "");
  nameInput.setAttribute("aria-label", "Simulation name");
  nameInput.placeholder = "name this simulation…";
  nameInput.addEventListener("input", () => {
    const value = nameInput.value;
    if (value === "") {
      applyAuthoredPatch("/name", undefined, "remove");
    } else {
      applyAuthoredPatch("/name", value);
    }
  });
  nameField.append(nameLabel, nameInput);
  context.appendChild(nameField);
  header.appendChild(context);

  const headerTools = document.createElement("div");
  headerTools.className = "workflow-shell-header-tools";

  if (opts.onOpen) {
    const documentTools = document.createElement("div");
    documentTools.className = "workflow-shell-document-tools";
    documentTools.setAttribute("data-shell-document-tools", "");
    const open = document.createElement("button");
    open.type = "button";
    open.className = "workflow-shell-header-button";
    open.setAttribute("data-open-document", "");
    open.textContent = "Open YAML";
    open.title = "Open an existing YAML configuration";
    open.addEventListener("click", () => opts.onOpen?.());
    documentTools.appendChild(open);
    headerTools.appendChild(documentTools);
  }

  if (opts.onLocateVenv || opts.onReloadSidecar) {
    const envTools = document.createElement("div");
    envTools.className = "workflow-shell-env-tools";
    envTools.setAttribute("data-shell-env-tools", "");
    if (opts.onLocateVenv) {
      const locate = document.createElement("button");
      locate.type = "button";
      locate.className = "workflow-shell-header-button";
      locate.setAttribute("data-locate-venv", "");
      locate.textContent = "Locate venv";
      locate.title = "Point the app at the folder containing your .venv";
      locate.addEventListener("click", () => opts.onLocateVenv?.());
      envTools.appendChild(locate);
    }
    if (opts.onReloadSidecar) {
      const reload = document.createElement("button");
      reload.type = "button";
      reload.className = "workflow-shell-header-button";
      reload.setAttribute("data-reload-sidecar", "");
      reload.textContent = "Reload sidecar";
      reload.title = "Restart the Python backend";
      reload.addEventListener("click", () => opts.onReloadSidecar?.());
      envTools.appendChild(reload);
    }
    headerTools.appendChild(envTools);
  }

  const engineSwitchHost = document.createElement("div");
  engineSwitchHost.setAttribute("data-shell-engine-switch", "");
  headerTools.appendChild(engineSwitchHost);

  const expertToggle = document.createElement("button");
  expertToggle.type = "button";
  expertToggle.className = "workflow-shell-expert-toggle";
  expertToggle.setAttribute("data-expert-toggle", "");
  expertToggle.textContent = "Expert editor";
  expertToggle.addEventListener("click", () => setExpertMode(!state.expertMode));
  headerTools.appendChild(expertToggle);

  const inspectorToggle = document.createElement("button");
  inspectorToggle.type = "button";
  inspectorToggle.className = "workflow-shell-inspector-toggle";
  inspectorToggle.setAttribute("data-inspector-toggle", "");
  inspectorToggle.setAttribute("aria-expanded", "true");
  inspectorToggle.setAttribute("aria-controls", "workflow-inspector");
  inspectorToggle.setAttribute("aria-label", "Collapse inspector");
  inspectorToggle.textContent = "Inspector ◂";
  inspectorToggle.addEventListener("click", () => {
    const collapsed = root.getAttribute("data-inspector-collapsed") !== "true";
    root.setAttribute("data-inspector-collapsed", String(collapsed));
    inspectorToggle.setAttribute("aria-expanded", String(!collapsed));
    inspectorToggle.setAttribute(
      "aria-label",
      collapsed ? "Expand inspector" : "Collapse inspector"
    );
    inspectorToggle.textContent = collapsed ? "Inspector ▸" : "Inspector ◂";
  });
  headerTools.appendChild(inspectorToggle);
  header.appendChild(headerTools);
  root.appendChild(header);

  const body = document.createElement("div");
  body.className = "workflow-shell-body";
  body.setAttribute("data-shell-body", "");

  const stepperHost = document.createElement("nav");
  stepperHost.className = "workflow-shell-rail";
  stepperHost.setAttribute("data-shell-stepper", "");
  stepperHost.setAttribute("aria-label", "Configuration workflow");
  body.appendChild(stepperHost);

  const stepHost: StepHost = document.createElement("main");
  stepHost.className = "workflow-shell-step";
  stepHost.id = "workflow-main";
  stepHost.tabIndex = -1;
  stepHost.setAttribute("data-shell-step", "");
  stepHost.setAttribute("aria-label", "Workflow configuration");
  skipLink.addEventListener("click", () => stepHost.focus());
  body.appendChild(stepHost);

  const inspectorHost = document.createElement("aside");
  inspectorHost.className = "workflow-shell-inspector";
  inspectorHost.id = "workflow-inspector";
  inspectorHost.setAttribute("data-shell-inspector", "");
  inspectorHost.setAttribute("aria-label", "Configuration inspector");
  body.appendChild(inspectorHost);

  // The divider sits at `--nw-inspector-width` from the body's right edge, so
  // updating that property moves both the grid column and the handle.
  const INSPECTOR_MIN = 300;
  const inspectorMax = (): number =>
    Math.max(INSPECTOR_MIN, Math.min(920, Math.round(window.innerWidth * 0.55)));
  const applyInspectorWidth = (px: number): void => {
    const clamped = Math.max(INSPECTOR_MIN, Math.min(inspectorMax(), px));
    root.style.setProperty("--nw-inspector-width", `${Math.round(clamped)}px`);
    try {
      window.localStorage?.setItem("nw:inspector-width", String(Math.round(clamped)));
    } catch {
      /* storage unavailable (private mode / headless) — width stays session-only */
    }
  };
  try {
    const saved = Number(window.localStorage?.getItem("nw:inspector-width"));
    if (Number.isFinite(saved) && saved > 0) applyInspectorWidth(saved);
  } catch {
    /* ignore */
  }

  const inspectorResizer = document.createElement("div");
  inspectorResizer.className = "workflow-shell-inspector-resizer";
  inspectorResizer.setAttribute("data-inspector-resizer", "");
  inspectorResizer.setAttribute("role", "separator");
  inspectorResizer.setAttribute("aria-orientation", "vertical");
  inspectorResizer.setAttribute("aria-label", "Resize inspector");
  inspectorResizer.tabIndex = 0;
  const isCollapsed = (): boolean => root.getAttribute("data-inspector-collapsed") === "true";

  inspectorResizer.addEventListener("pointerdown", (ev) => {
    if (isCollapsed()) return;
    ev.preventDefault();
    try {
      inspectorResizer.setPointerCapture(ev.pointerId);
    } catch {
      /* not implemented (jsdom/headless) — events still bubble to our listeners */
    }
    root.setAttribute("data-resizing", "true");
    const onMove = (m: PointerEvent): void => {
      applyInspectorWidth(body.getBoundingClientRect().right - m.clientX);
    };
    const onUp = (u: PointerEvent): void => {
      try {
        inspectorResizer.releasePointerCapture(u.pointerId);
      } catch {
        /* ignore */
      }
      root.removeAttribute("data-resizing");
      inspectorResizer.removeEventListener("pointermove", onMove);
      inspectorResizer.removeEventListener("pointerup", onUp);
    };
    inspectorResizer.addEventListener("pointermove", onMove);
    inspectorResizer.addEventListener("pointerup", onUp);
  });
  inspectorResizer.addEventListener("keydown", (ev) => {
    if (isCollapsed()) return;
    const current =
      parseInt(getComputedStyle(root).getPropertyValue("--nw-inspector-width"), 10) || 360;
    if (ev.key === "ArrowLeft") {
      applyInspectorWidth(current + 24);
      ev.preventDefault();
    } else if (ev.key === "ArrowRight") {
      applyInspectorWidth(current - 24);
      ev.preventDefault();
    }
  });
  body.appendChild(inspectorResizer);

  root.appendChild(body);
  container.appendChild(root);

  // Inspector panes carry document listeners, so they mount exactly once.
  const runTab = createRunTab({
    onState: (runState, detail) => {
      setRunViewState(runState, detail);
      opts.onRunState?.(runState, detail);
    },
  });
  const inspectorTabs = renderInspectorTabs(
    [
      createIssuesTab({
        formRoot: stepHost,
      }),
      createYamlTab(),
      createFlowtraceTab(() => state.formState),
      runTab.tab,
    ],
    inspectorHost
  );
  const issuesPanel = inspectorHost.querySelector<HTMLElement>('[data-inspector-panel="issues"]');
  const yamlPanel = inspectorHost.querySelector<HTMLElement>('[data-inspector-panel="yaml"]');
  if (issuesPanel) {
    mountDiagnosticInspector(issuesPanel, {
      formRoot: stepHost,
      store: documents,
      evaluation: opts.evaluation,
    });
  }
  if (yamlPanel) {
    mountDocumentInspector(yamlPanel, {
      getDocument: () => documents.getState(),
    });
  }
  getResourceController()?.store.subscribe(() => {
    if (authoringRuntime) render();
  });
  opts.evaluation?.subscribe((snapshot) => {
    pullEvaluation(snapshot.document);
    const errorCount = snapshot.diagnostics.filter((item) => item.severity === "error").length;
    const warningCount = snapshot.diagnostics.filter((item) => item.severity === "warning").length;
    setValidationState(
      errorCount === 0 ? "valid" : "invalid",
      errorCount,
      undefined,
      warningCount
    );
    render();
  });

  function applyEngineData(id: AppId | null): void {
    if (id == null) {
      state = { ...state, workflows: null, constraints: null, spec: null };
      return;
    }
    const ed = data.engineData[id];
    state = {
      ...state,
      workflows: ed?.catalog ?? null,
      constraints: ed?.manifest ?? null,
      spec: ed?.spec ?? null,
    };
  }

  function loadAuthoring(id: AppId | null): void {
    authoring = null;
    authoringRuntime = null;
    if (id == null) return;
    const raw = data.engineData[id]?.authoringProfile;
    if (raw == null) return;
    const knownWidgets = createWidgetRegistry(opts.knownWidgetIds ?? []);
    const snapshot = documents.getState();
    authoring = interpretAuthoringProfile(raw, {
      knownWidgets,
      document: snapshot.authored,
      uiState: snapshot.uiState,
    });
    authoringRuntime = createAuthoringRuntime({
      store: documents,
      profile: raw,
      knownWidgets,
      catalogs: data.engineData[id]?.authoringCatalogs,
      schema: data.engineData[id]?.authoringSchema ?? undefined,
      onOpenComplete: () => setExpertMode(true),
      onAction: handleAuthoringAction,
    });
    if (authoring.ok) {
      const first = firstReachableProviderPage(authoringRuntime.pages);
      if (first) {
        authoringRuntime.selectPage(first.id);
        state = {
          ...state,
          currentStep: first.id,
          expertMode: first.kind === "complete",
        };
      }
    } else {
      authoringRuntime.selectPage(authoring.completePageId);
      state = {
        ...state,
        currentStep: authoring.completePageId,
        expertMode: true,
      };
    }
  }

  /** App-neutral platform actions; provider profiles select them by id. */
  function handleAuthoringAction(actionId: string): void {
    if (actionId === "save") {
      opts.onSave?.(state);
      return;
    }
    if (actionId === "validate") {
      opts.onValidate?.(state);
      return;
    }
    if (actionId === "run" || actionId === "prepare-run") {
      opts.onRun?.(state);
      return;
    }
    if (actionId === "cancel") {
      void runTab.getPane()?.cancel();
      return;
    }
    console.warn(`[workflow_shell] provider requested unsupported action ${JSON.stringify(actionId)}`);
  }

  function render(): void {
    const nextSurfaceKey = surfaceKey();
    if (renderedSurfaceKey !== null) {
      interactionBySurface.set(
        renderedSurfaceKey,
        captureInteractionState(stepHost)
      );
    }

    renderEngineSwitch(state.engines, state.appId, engineSwitchHost, (id) => selectEngine(id));

    if (authoring && authoringRuntime) {
      const pages = authoringNavPages();
      const current = state.expertMode ? authoring.completePageId : state.currentStep;
      renderPageNav(pages, current, stepperHost, (step) => selectStep(step), {
        eyebrow: authoring.ok ? "Authoring" : "Complete configuration",
        title: authoring.ok ? authoring.view.title : "Profile unavailable",
        detail: authoring.ok ? undefined : authoring.fatal.message,
        activeId: authoring.ok ? authoring.view.id : "",
      });
    } else {
      renderStepper(state, stepperHost, (step) => selectStep(step));
    }

    expertToggle.setAttribute("aria-pressed", String(state.expertMode));

    stepHost.replaceChildren();
    if (state.engines.length === 0) {
      renderEmptyInventory(stepHost);
    } else if (state.expertMode) {
      renderExpertEditor(stepHost);
    } else {
      renderCurrentStep(stepHost);
    }
    restoreInteractionState(stepHost, interactionBySurface.get(nextSurfaceKey));
    renderedSurfaceKey = nextSurfaceKey;

    // Reflect the config name into the header without clobbering active typing.
    if (document.activeElement !== nameInput) {
      const nm = state.formState["name"];
      nameInput.value = typeof nm === "string" ? nm : "";
    }
  }

  function surfaceKey(): string {
    return state.expertMode
      ? `expert:${state.appId}`
      : `guided:${state.appId}:${state.currentStep}`;
  }

  function renderExpertEditor(host: HTMLElement): void {
    const wrap = document.createElement("section");
    wrap.className = "workflow-shell-expert";
    wrap.setAttribute("data-expert-editor", "");
    wrap.setAttribute("data-complete-editor", "");
    host.appendChild(wrap);
    if (authoring?.fatal) {
      wrap.appendChild(
        renderAuthoringFatal(authoring.fatal.message, authoring.fatal.widgetId)
      );
    }

    const header = document.createElement("header");
    header.className = "expert-editor-header";
    const headingCopy = document.createElement("div");
    const eyebrow = document.createElement("span");
    eyebrow.className = "expert-editor-eyebrow";
    eyebrow.textContent = "Direct SimConfig editor";
    const title = document.createElement("h2");
    title.textContent = "Expert configuration";
    const description = document.createElement("p");
    description.textContent =
      "A complete schema-driven view over the same configuration used by Guided mode.";
    headingCopy.append(eyebrow, title, description);
    const stateChip = document.createElement("span");
    stateChip.className = "expert-editor-state-chip";
    stateChip.textContent = "shared state";
    header.append(headingCopy, stateChip);
    wrap.appendChild(header);

    const profileSchema = state.appId == null ? null : data.engineData[state.appId]?.authoringSchema ?? null;
    const completeSchema = profileSchema ?? state.spec;
    if (completeSchema === null) {
      const note = document.createElement("p");
      note.className = "workflow-shell-expert-empty";
      note.setAttribute("data-expert-empty", "");
      note.textContent = "No schema available for the expert editor on this engine.";
      wrap.appendChild(note);
      return;
    }

    const activeWorkflow = state.workflows?.workflows.find(
      (workflow) => workflow.id === state.workflowId
    );
    const warning = document.createElement("aside");
    warning.className = "expert-editor-warning";
    warning.setAttribute("data-expert-warning", "");
    warning.setAttribute("role", "note");
    warning.textContent = activeWorkflow
      ? `Expert edits write directly to the active configuration and may override values initially set by ${activeWorkflow.title}. Validate before running.`
      : "Expert edits write directly to the active configuration. Validate before running.";
    wrap.appendChild(warning);

    const tools = document.createElement("div");
    tools.className = "expert-editor-tools";
    const searchLabel = document.createElement("label");
    searchLabel.textContent = "Find a section or field";
    const search = document.createElement("input");
    search.type = "search";
    search.value = expertSearchQuery;
    search.placeholder = "mesh, solver.time.dt, material…";
    search.setAttribute("data-expert-search", "sections");
    searchLabel.appendChild(search);
    const results = document.createElement("span");
    results.className = "expert-editor-search-result";
    results.setAttribute("data-expert-search-result", "");
    results.setAttribute("aria-live", "polite");
    tools.append(searchLabel, results);
    wrap.appendChild(tools);

    const formHost = document.createElement("div");
    formHost.className = "expert-editor-form";
    formHost.setAttribute("data-expert-form", "");
    wrap.appendChild(formHost);

    mountExpertEditor(completeSchema, state.formState, formHost, {
      validate: opts.validate,
      onValidated: (response) => projectExpertValidation(response),
      onStateChange: (path, value) => applyAuthoredPatch(toJsonPointer(path), value),
      diagnostics: documents.getState().diagnostics,
      uiState: documents.getState().uiState,
      onPatch: (ops) => {
        documents.dispatch({ type: "patch", ops });
        pullEvaluation(documents.getState());
      },
    });
    decorateExpertPaths(formHost);

    const applySearch = (): void => {
      expertSearchQuery = search.value.trim().toLowerCase();
      const sections = Array.from(formHost.children).filter(
        (child): child is HTMLElement => child instanceof HTMLElement
      );
      let visible = 0;
      for (const section of sections) {
        const haystack = [
          section.getAttribute("data-group-path") ?? "",
          section.textContent ?? "",
        ]
          .join(" ")
          .toLowerCase();
        section.hidden = expertSearchQuery !== "" && !haystack.includes(expertSearchQuery);
        if (!section.hidden) visible += 1;
      }
      results.textContent = expertSearchQuery === "" ? "" : `${visible} section${visible === 1 ? "" : "s"}`;
    };
    search.addEventListener("input", applySearch);
    applySearch();
  }

  function decorateExpertPaths(formHost: HTMLElement): void {
    for (const group of formHost.querySelectorAll<HTMLElement>(
      ".form-group[data-group-path]:not(.form-object)"
    )) {
      const path = group.getAttribute("data-group-path");
      if (path === null || path === "") continue;
      const metadata = document.createElement("code");
      metadata.className = "expert-field-path";
      metadata.textContent = path.split("/").join(".");
      group.appendChild(metadata);
    }
  }

  function projectExpertValidation(response: ValidateResponse): void {
    const errorCount = response.errors?.length ?? 0;
    const warningCount = response.lessons_hits?.filter(
      (lesson) => lesson.severity === "warning"
    ).length ?? 0;
    setValidationState(
      errorCount === 0 ? "valid" : "invalid",
      errorCount,
      undefined,
      warningCount
    );
  }

  function renderEmptyInventory(host: HTMLElement): void {
    const panel = document.createElement("section");
    panel.className = "workflow-picker-empty";
    panel.setAttribute("data-empty-inventory", "");
    panel.setAttribute("data-workflow-picker-empty", "");
    const title = document.createElement("h2");
    title.textContent = "No applications available";
    const body = document.createElement("p");
    body.textContent =
      "No capability providers are installed in this Python environment. Locate a Python environment that includes NumerixWeave applications, then reload the sidecar.";
    panel.append(title, body);
    host.appendChild(panel);
  }

  function authoringNavPages() {
    const pages = authoringRuntime?.pages ?? [];
    if (!state.workflows?.workflows.length || state.workflowId) return pages;
    const first = pages.find((page) => page.kind === "provider");
    return pages.map((page) => {
      if (page.kind === "complete" || page.id === first?.id) return page;
      return { ...page, reachable: false, disabledReason: "choose a workflow first" };
    });
  }

  function applyWorkflowCard(card: { id: string; default_patch?: Record<string, string> }): void {
    state = reduce(state, {
      type: "SELECT_WORKFLOW",
      workflowId: card.id,
      defaultPatch: card.default_patch,
    });
    if (authoring && authoringRuntime) {
      const runtime = authoringRuntime;
      const pages = authoringNavPages().filter((page) => page.kind === "provider" && page.reachable);
      const idx = pages.findIndex((page) => page.id === runtime.currentPageId);
      const next = pages[idx + 1] ?? pages.find((page) => page.id !== runtime.currentPageId);
      if (next) {
        runtime.selectPage(next.id);
        state = { ...state, currentStep: next.id };
      }
    }
    commitAuthored(state.formState, { dirty: true });
    render();
  }

  function renderCurrentStep(host: HTMLElement): void {
    if (authoring && authoringRuntime) {
      if (authoring.fatal) {
        host.appendChild(renderAuthoringFatal(authoring.fatal.message, authoring.fatal.widgetId));
      }
      if (
        state.currentStep === authoring.completePageId ||
        !authoring.ok ||
        authoring.pages.find((page) => page.id === state.currentStep)?.kind === "complete"
      ) {
        renderExpertEditor(host);
        return;
      }
      authoringRuntime.selectPage(state.currentStep);
      authoringRuntime.render(host);
      const first = authoringNavPages().find((page) => page.kind === "provider");
      if (first && state.currentStep === first.id && state.workflows) {
        const pickerHost = document.createElement("div");
        pickerHost.setAttribute("data-authoring-workflow-picker", "");
        host.insertBefore(pickerHost, host.firstChild);
        renderWorkflowPicker(state.workflows, pickerHost, (card) => applyWorkflowCard(card));
      }
      host.querySelectorAll<HTMLButtonElement>("[data-open-complete]").forEach((button) => {
        button.addEventListener("click", () => setExpertMode(true));
      });
      return;
    }
    if (state.currentStep === "choose") {
      renderWorkflowPicker(state.workflows, host, (card) => applyWorkflowCard(card));
      return;
    }
    renderNoProfileWorkflowStep(state.currentStep, state, host, {
      onMesh: setMesh,
      onFormChange: setFormValue,
      onToggleMaterial: toggleMaterialBlock,
      onAddMaterial: addMaterial,
      onRemoveMaterial: removeMaterial,
      onMaterialChange: markFormDirty,
      onRegionChange: applyRegionAssignments,
      onBoundaryRegionChange: setBcRegion,
      onSave: () => opts.onSave?.(state),
      onValidate: () => opts.onValidate?.(state),
      onRun: () => opts.onRun?.(state),
      onCancel: () => {
        void runTab.getPane()?.cancel();
      },
    }, outputRunRuntime);
  }

  function selectEngine(id: AppId): void {
    if (id === state.appId) return;
    if (state.dirty || documents.getState().dirty) {
      const ok =
        opts.confirmDiscard?.() ??
        window.confirm("Discard unsaved changes and switch application?");
      if (!ok) return;
    }
    documents.dispatch({ type: "close" });
    opts.onSessionClose?.();
    state = reduce(state, { type: "SELECT_ENGINE", appId: id });
    applyEngineData(id);
    documents.dispatch({
      type: "replace",
      document: { ...documents.getState(), appId: id, authored: {} },
    });
    loadAuthoring(id);
    render();
  }

  function pickWorkflow(workflowId: string): void {
    // Click the rendered card so selection has a single code path.
    const card = stepHost.querySelector<HTMLButtonElement>(
      `[data-workflow-card='${cssEscape(workflowId)}']`
    );
    if (card) {
      card.click();
      return;
    }
    const found = state.workflows?.workflows.find((c) => c.id === workflowId);
    if (found) applyWorkflowCard(found);
  }

  function selectStep(step: WorkflowStepId): void {
    if (authoring && authoringRuntime) {
      const nav = authoringNavPages().find((item) => item.id === step);
      if (!nav || !nav.reachable) return;
      if (!authoringRuntime.selectPage(step)) return;
      const page = authoringRuntime.pages.find((item) => item.id === step);
      state = {
        ...reduce(state, { type: "SET_EXPERT_MODE", expertMode: page?.kind === "complete" }),
        currentStep: step,
      };
      render();
      return;
    }
    state = reduce(state, { type: "SET_STEP", step });
    if (step === "complete") {
      state = reduce(state, { type: "SET_EXPERT_MODE", expertMode: true });
    }
    render();
  }

  function setExpertMode(on: boolean): void {
    state = reduce(state, { type: "SET_EXPERT_MODE", expertMode: on });
    if (authoring && authoringRuntime) {
      if (on) {
        authoringRuntime.selectPage(authoring.completePageId);
        state = { ...state, currentStep: authoring.completePageId };
      } else if (authoring.ok) {
        const first = firstReachableProviderPage(authoringRuntime.pages);
        if (first && first.kind === "provider") {
          authoringRuntime.selectPage(first.id);
          state = { ...state, currentStep: first.id };
        }
      }
    }
    render();
  }

  function setFormValue(path: string, value: FormStateValue): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    writeAuthoredPath(next, path, value);
    commitAuthored(next as FormState);
    render();
  }

  function markFormDirty(): void {
    commitAuthored(state.formState, { dirty: true });
  }

  function loadConfig(config: FormState): void {
    const next = JSON.parse(JSON.stringify(config)) as FormState;
    commitAuthored(next, { dirty: true });
    render();
  }

  function syncDocument(document: SimulationDocument): void {
    const previousAppId = state.appId;
    documents.dispatch({ type: "replace", document });
    const doc = documents.getState();
    if (doc.appId && doc.appId !== previousAppId) {
      state = reduce(state, { type: "SELECT_ENGINE", appId: doc.appId });
      applyEngineData(doc.appId);
      loadAuthoring(doc.appId);
    }
    pullEvaluation(doc);
    render();
  }

  function setMesh(facts: MeshFacts): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const meshNode =
      next["mesh"] && typeof next["mesh"] === "object" && !Array.isArray(next["mesh"])
        ? (next["mesh"] as Record<string, unknown>)
        : ((next["mesh"] = {}) as Record<string, unknown>);
    meshNode["file"] = facts.path;
    meshNode["element_type"] = facts.element_type;
    commitAuthored(next as FormState, { mesh: facts, dirty: true });
    render();
  }

  function toggleMaterialBlock(index: number, block: string, add: boolean): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const materials = Array.isArray(next["materials"]) ? (next["materials"] as unknown[]) : [];
    const mat = materials[index];
    if (mat && typeof mat === "object" && !Array.isArray(mat)) {
      const obj = mat as Record<string, unknown>;
      if (add) obj[block] = obj[block] ?? {};
      else delete obj[block];
    }
    commitAuthored(next as FormState);
    render();
  }

  function addMaterial(): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const materials = Array.isArray(next["materials"]) ? (next["materials"] as unknown[]) : [];
    // Material ids are 0-based to match the array index and `materials/<id>` validation paths.
    const nextId =
      materials.length > 0
        ? Math.max(...materials.map((m) => (typeof (m as any)?.id === "number" ? (m as any).id : -1))) + 1
        : 0;
    materials.push({ id: nextId, regions: [] });
    next["materials"] = materials;
    commitAuthored(next as FormState);
    render();
  }

  function removeMaterial(index: number): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const materials = Array.isArray(next["materials"]) ? (next["materials"] as unknown[]) : [];
    if (index >= 0 && index < materials.length) {
      materials.splice(index, 1);
      next["materials"] = materials;
      commitAuthored(next as FormState);
      render();
    }
  }

  function applyRegionAssignments(materials: NoProfileMaterialEntry[]): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const raw = next["materials"];
    if (Array.isArray(raw)) {
      const entriesById = new Map(materials.map((entry) => [entry.id, entry]));
      raw.forEach((mat, index) => {
        if (mat && typeof mat === "object" && !Array.isArray(mat)) {
          const entry = entriesById.get(materialId(mat as Record<string, unknown>, index));
          if (entry) (mat as Record<string, unknown>)["regions"] = entry.regions;
        }
      });
    }
    commitAuthored(next as FormState, { dirty: true });
    render();
  }

  function setBcRegion(reference: NoProfileBoundaryConditionReference, value: string): void {
    const next = JSON.parse(JSON.stringify(state.formState)) as Record<string, unknown>;
    const bcs = next["boundary_conditions"];
    const entries = Array.isArray(bcs)
      ? bcs
      : reference.category && bcs && typeof bcs === "object"
        ? (bcs as Record<string, unknown>)[reference.category]
        : undefined;
    if (Array.isArray(entries)) {
      const bc =
        reference.field === "index"
          ? entries[reference.value]
          : entries.find(
              (candidate) =>
                candidate !== null &&
                typeof candidate === "object" &&
                !Array.isArray(candidate) &&
                (candidate as Record<string, unknown>)[reference.field] === reference.value
            );
      if (bc && typeof bc === "object" && !Array.isArray(bc)) {
        (bc as Record<string, unknown>)["region"] = value;
      }
    }
    commitAuthored(next as FormState);
    render();
  }

  function applyAuthoredPatch(
    pointer: string,
    value: unknown,
    op: "add" | "replace" | "remove" = "replace"
  ): void {
    const current = documents.getState();
    try {
      if (op === "remove") {
        documents.dispatch({ type: "patch", ops: [{ op: "remove", path: pointer }] });
      } else {
        try {
          documents.dispatch({
            type: "patch",
            ops: [{ op: "replace", path: pointer, value }],
          });
        } catch {
          documents.dispatch({
            type: "patch",
            ops: [{ op: "add", path: pointer, value }],
          });
        }
      }
    } catch {
      documents.dispatch({
        type: "replace",
        document: { ...current, authored: state.formState, dirty: true },
      });
    }
    const doc = documents.getState();
    state = {
      ...state,
      formState: asFormState(doc.authored) as FormState,
      dirty: doc.dirty,
      uiState: doc.uiState,
    };
  }

  function pullEvaluation(doc: SimulationDocument): void {
    state = {
      ...state,
      appId: doc.appId ?? state.appId,
      formState: asFormState(doc.authored) as FormState,
      dirty: doc.dirty,
      mesh: doc.mesh,
      uiState: doc.uiState,
    };
  }

  function commitAuthored(
    authored: FormState,
    extra: Partial<Pick<WorkflowAppState, "dirty" | "mesh" | "appId">> = {}
  ): void {
    documents.dispatch({
      type: "replace",
      document: {
        ...documents.getState(),
        authored,
        appId: extra.appId ?? state.appId,
        mesh: extra.mesh !== undefined ? extra.mesh : documents.getState().mesh,
        dirty: extra.dirty ?? true,
      },
    });
    const doc = documents.getState();
    state = {
      ...state,
      formState: asFormState(doc.authored) as FormState,
      dirty: doc.dirty,
      mesh: extra.mesh !== undefined ? extra.mesh : doc.mesh,
      uiState: doc.uiState,
    };
  }

  function rerenderOutputRunIfVisible(): void {
    if (!state.expertMode && state.currentStep === "output_run") render();
  }

  function setValidationState(
    validation: NoProfileValidationViewState,
    errorCount = 0,
    message?: string,
    warningCount = 0
  ): void {
    outputRunRuntime = {
      ...outputRunRuntime,
      validation,
      validationErrorCount: errorCount,
      validationMessage: message,
    };
    validationWarningCount = warningCount;
    syncValidationBadge();
    rerenderOutputRunIfVisible();
  }

  function setRunViewState(run: NoProfileRunViewState, detail?: { exitCode?: number }): void {
    outputRunRuntime = {
      ...outputRunRuntime,
      run,
      exitCode: detail?.exitCode,
    };
    syncRunBadge();
    rerenderOutputRunIfVisible();
  }

  function syncValidationBadge(): void {
    inspectorTabs.setBadge(
      "issues",
      validationBadge(
        outputRunRuntime.validation,
        outputRunRuntime.validationErrorCount,
        validationWarningCount
      )
    );
  }

  function syncRunBadge(): void {
    const badges: Partial<Record<NoProfileRunViewState, InspectorTabBadge | null>> = {
      idle: null,
      running: { text: "●", label: "run in progress", tone: "info" },
      done: { text: "✓", label: "run completed", tone: "success" },
      failed: { text: "!", label: "run failed", tone: "danger" },
      cancelled: { text: "×", label: "run cancelled", tone: "warning" },
    };
    inspectorTabs.setBadge("run", badges[outputRunRuntime.run] ?? null);
  }

  render();

  return {
    getState: () => state,
    selectEngine,
    pickWorkflow,
    selectStep,
    setExpertMode,
    setFormValue,
    setMesh,
    loadConfig,
    syncDocument,
    getDocument: () => documents.getState(),
    getRunPane: () => runTab.getPane(),
    setValidationState,
    setRunViewState,
    root,
  };
}

function materialId(material: Record<string, unknown>, index: number): string {
  const value = material["id"] ?? material["name"];
  if (typeof value === "string" && value.length > 0) return value;
  if (typeof value === "number") return `Material ${value}`;
  return `Material ${index}`;
}

/** Generic dotted-path writer; `materials[]` addresses index 0. */
function writeAuthoredPath(root: Record<string, unknown>, dottedPath: string, value: unknown): void {
  const parts = dottedPath.split(".");
  const isIndex = (segment: string): boolean => /^\d+$/.test(segment);
  let cur: Record<string, unknown> | unknown[] = root;
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i] as string;
    const isLast = i === parts.length - 1;
    const arrayMatch = /^([^[\]]+)\[\]$/.exec(part);
    if (arrayMatch) {
      const container = cur as Record<string, unknown>;
      const key = arrayMatch[1] as string;
      const existing = container[key];
      const arr: unknown[] = Array.isArray(existing) ? existing : [];
      if (!Array.isArray(existing)) container[key] = arr;
      let elem = arr[0];
      if (!elem || typeof elem !== "object" || Array.isArray(elem)) {
        elem = {};
        arr[0] = elem;
      }
      cur = elem as Record<string, unknown>;
      continue;
    }
    if (Array.isArray(cur) && isIndex(part)) {
      const idx = Number(part);
      if (isLast) {
        cur[idx] = value;
        return;
      }
      const wantArray = isIndex(parts[i + 1] as string);
      const child = cur[idx];
      if (child && typeof child === "object" && Array.isArray(child) === wantArray) {
        cur = child as Record<string, unknown> | unknown[];
      } else {
        const created: Record<string, unknown> | unknown[] = wantArray ? [] : {};
        cur[idx] = created;
        cur = created;
      }
      continue;
    }
    const container = cur as Record<string, unknown>;
    if (isLast) {
      container[part] = value;
      return;
    }
    const wantArray = isIndex(parts[i + 1] as string);
    const next = container[part];
    if (next && typeof next === "object" && Array.isArray(next) === wantArray) {
      cur = next as Record<string, unknown> | unknown[];
    } else {
      const created: Record<string, unknown> | unknown[] = wantArray ? [] : {};
      container[part] = created;
      cur = created;
    }
  }
}

function cssEscape(value: string): string {
  return value.replace(/["\\\]]/g, "\\$&");
}

function renderAuthoringFatal(message: string, widgetId?: string): HTMLElement {
  const banner = document.createElement("aside");
  banner.className = "authoring-fatal";
  banner.setAttribute("data-authoring-fatal", "");
  banner.setAttribute("role", "alert");
  if (widgetId) banner.setAttribute("data-widget-id", widgetId);
  banner.textContent = message;
  return banner;
}

function validationBadge(
  state: NoProfileValidationViewState,
  errorCount: number,
  warningCount: number
): InspectorTabBadge | null {
  if (state === "validating") {
    return { text: "…", label: "validation in progress", tone: "info" };
  }
  if (state === "failed") {
    return { text: "!", label: "validation request failed", tone: "danger" };
  }
  if (state === "invalid" && errorCount > 0) {
    return {
      text: String(errorCount),
      label: `${errorCount} blocking error${errorCount === 1 ? "" : "s"}`,
      tone: "danger",
    };
  }
  if (warningCount > 0) {
    return {
      text: String(warningCount),
      label: `${warningCount} warning${warningCount === 1 ? "" : "s"}`,
      tone: "warning",
    };
  }
  if (state === "valid") {
    return { text: "✓", label: "no blocking issues", tone: "success" };
  }
  return null;
}
