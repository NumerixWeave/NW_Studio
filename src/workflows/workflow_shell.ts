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
import { closeTemplatePicker, openTemplatePicker, templateDocument } from "./template_picker.ts";
import type { SemanticVersion, Template } from "../platform/api.generated.ts";
import { mountExpertEditor } from "./expert_editor_bridge.ts";
import { renderExperimentalPanel } from "../schema/experimental_panel.ts";
import { ANY_TOKEN, OPT_IN_FIELD } from "../schema/experimental.ts";
import { formatPointer, parsePointer, pointerAncestors } from "../schema/schema_pointer.ts";
import {
  captureInteractionState,
  restoreInteractionState,
  type InteractionCheckpoint,
} from "./interaction_state.ts";
import { answersOf, applySetup, type GuidedWorkflow, type SeedValue } from "../authoring/guided_questions.ts";
import { fieldIndex } from "../schema/field_index.ts";
import { anyPosition } from "../authoring/page_fields.ts";
import { readable } from "../platform/value_summary.ts";
import { schemaAtPointer } from "../widgets/schema_at_pointer.ts";
import { changesOf, renderQuestionsPanel } from "./questions_panel.ts";
import { renderFileNotice, type FileNotice } from "./file_notice.ts";
import type { CheckPage, CheckPageTools } from "./check_page.ts";
import type { RunsPage } from "./runs_page.ts";
import { createRenderHold } from "./render_hold.ts";
import { createFieldSearch } from "./field_search.ts";
import { pageOf, pageStatus, pageSummary } from "../authoring/page_summary.ts";
import { askConfirmation } from "../ui/confirm_dialog.ts";
import type { AppId } from "../platform/app_catalog.ts";
import {
  asFormState,
  createDocumentStore,
  jsonEqual,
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
  /** Ready setups that the questions of a page lead to. */
  guidedWorkflows?: readonly GuidedWorkflow[];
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
  /** Example configurations of an application; renders a "New from example" button when set. */
  loadTemplates?: (appId: AppId) => Promise<readonly Template[]>;
  /** Fired by the Output/Run step's Run button; the shell owns no run pipeline. */
  onRun?: (state: WorkflowAppState) => void;
  onSave?: (state: WorkflowAppState) => void;
  onValidate?: (state: WorkflowAppState) => void;
  /** Forwarded to the inspector Run tab; fires on every run-state transition. */
  onRunState?: RunStateListener;
  /** Re-point the app at the folder containing the Python `.venv`; renders a "Locate venv" button when set. */
  onLocateVenv?: () => void;
  /** Open the settings of the desktop app; renders a "Settings" button when set. */
  onSettings?: () => void;
  /** Restart the capability service; renders a "Reload sidecar" button when set. */
  onReloadSidecar?: () => void;
  /** The application the shell starts on (first live catalog row when omitted). */
  initialAppId?: AppId | null;
  documentStore?: DocumentStore;
  /** Fill the "Runs" page; without it there is no such page. */
  mountRuns?: (host: HTMLElement) => RunsPage;
  /** Fill the "Check" page; without it there is no such page. */
  mountCheck?: (host: HTMLElement, tools: CheckPageTools) => CheckPage;
  /** Where the tools of the shell go; without it the shell shows its own header row. */
  headerHost?: HTMLElement | null;
  /** Confirm discarding a dirty document before an app switch; defaults to a dialog in the page. */
  confirmDiscard?: () => boolean | Promise<boolean>;
  onSessionClose?: () => void;
  /** The user switched to another application. */
  onAppSelected?: (appId: AppId) => void;
  knownWidgetIds?: Iterable<string>;
  /** Provider evaluation controller; patch/replace on the store schedules it. */
  evaluation?: EvaluationController;
}

export type ShellView = "setup" | "check" | "runs";

export interface WorkflowShellController {
  getState: () => WorkflowAppState;
  /** Switch the active application (confirms if dirty, then closes the previous document). */
  selectEngine: (appId: AppId) => void;
  /** Click a workflow card by id on the choose step (the real picker → reducer path). */
  pickWorkflow: (workflowId: string) => void;
  /** Switch between the setup of the case and its runs. */
  showView: (view: ShellView) => void;
  /** Read the results folder again when the runs are on screen. */
  refreshRuns: () => void;
  /** Tell the user about a change of the open file, above the page; null takes it away. */
  showFileNotice: (notice: FileNotice | null) => void;
  /** While something else works on the case, the user can look at it but not change it. */
  setLocked: (locked: boolean) => void;
  /** Make room beside the page. */
  collapseInspector: () => void;
  /** The name of a setting, as the pages show it. */
  labelOf: (pointer: string) => string;
  /** The page on screen. */
  currentView: () => ShellView;
  /** Show a document that was just opened, on its guided pages when there are any. */
  presentDocument: () => void;
  /** Move to a rail step; the reducer silently rejects unreachable steps. */
  selectStep: (step: WorkflowStepId) => void;
  setExpertMode: (on: boolean) => void;
  /** Write a value at a dotted path and re-render so dependent option states re-derive. */
  setFormValue: (path: string, value: FormStateValue) => void;
  /** Stash probed mesh facts as if the Mesh step's picker fired. */
  setMesh: (facts: MeshFacts) => void;
  /** Replace the whole `formState` with a loaded config (the only YAML-to-state transfer). */
  loadConfig: (config: FormState) => void;
  /** With `keepPlace`, another version of the document on screen does not move the user. */
  syncDocument: (document: SimulationDocument, keepPlace?: boolean) => void;
  /** The user is in the middle of typing or clicking. */
  isTyping: () => boolean;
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
  /** Stop following the stores; call it before another shell takes the place of this one. */
  destroy: () => void;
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
    state = { ...state, formState: { ...fixedValues(data.engineData[appId]?.authoringSchema), ...state.formState } };
    documents.dispatch({
      type: "replace",
      document: withSchemaIdentity({ ...initialDoc, appId, authored: state.formState }),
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
  let experimentalQuery = "";
  /** Answers to the questions of the pages; null until the user gives one. */
  let answers: Record<string, string> | null = null;
  /** Values that a ready setup filled in; another setup may take their place. */
  let seeded: readonly SeedValue[] = [];
  /** Union variants the user picked in the current document. */
  const variantChoices = new Map<string, number>();
  const interactionBySurface = new Map<string, InteractionCheckpoint>();
  let authoring: InterpretResult | null = null;
  let authoringRuntime: AuthoringRuntime | null = null;
  applyEngineData(state.appId);
  loadAuthoring(state.appId);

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

  const viewButtons = new Map<ShellView, HTMLButtonElement>();
  let runsPage: RunsPage | null = null;
  let checkPage: CheckPage | null = null;
  if (opts.mountRuns || opts.mountCheck) {
    const views = document.createElement("div");
    views.className = "engine-switch workflow-shell-views";
    views.setAttribute("role", "group");
    views.setAttribute("aria-label", "Page");
    for (const [view, text] of [["setup", "Set up"], ["check", "Check"], ["runs", "Runs"]] as const) {
      if (!hasView(view)) continue;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "engine-switch-option";
      button.setAttribute("data-shell-view", view);
      button.setAttribute("aria-pressed", String(view === "setup"));
      button.textContent = text;
      button.addEventListener("click", () => showView(view));
      viewButtons.set(view, button);
      views.appendChild(button);
    }
    header.appendChild(views);
  }

  const headerTools = document.createElement("div");
  headerTools.className = "workflow-shell-header-tools";

  if (opts.onOpen || opts.loadTemplates) {
    const documentTools = document.createElement("div");
    documentTools.className = "workflow-shell-document-tools";
    documentTools.setAttribute("data-shell-document-tools", "");
    if (opts.onOpen) {
      const open = document.createElement("button");
      open.type = "button";
      open.className = "workflow-shell-header-button";
      open.setAttribute("data-open-document", "");
      open.textContent = "Open";
      open.title = "Open an existing YAML configuration";
      open.addEventListener("click", () => opts.onOpen?.());
      documentTools.appendChild(open);
    }
    if (opts.loadTemplates) {
      const load = opts.loadTemplates;
      const example = document.createElement("button");
      example.type = "button";
      example.className = "workflow-shell-header-button";
      example.setAttribute("data-new-from-example", "");
      example.textContent = "Examples";
      example.title = "Start from an example configuration of this application";
      example.addEventListener("click", () => {
        const app = state.appId;
        if (app === null) return;
        openTemplatePicker(root, { load: () => load(app), onPick: (template) => startFromTemplate(app, template) });
      });
      documentTools.appendChild(example);
    }
    headerTools.appendChild(documentTools);
  }

  // With a settings dialog, the tools for the Python environment are in there.
  if (opts.onLocateVenv || opts.onReloadSidecar || opts.onSettings) {
    const envTools = document.createElement("div");
    envTools.className = "workflow-shell-env-tools";
    envTools.setAttribute("data-shell-env-tools", "");
    if (opts.onLocateVenv && !opts.onSettings) {
      const locate = document.createElement("button");
      locate.type = "button";
      locate.className = "workflow-shell-header-button";
      locate.setAttribute("data-locate-venv", "");
      locate.textContent = "Locate venv";
      locate.title = "Point the app at the folder containing your .venv";
      locate.addEventListener("click", () => opts.onLocateVenv?.());
      envTools.appendChild(locate);
    }
    if (opts.onReloadSidecar && !opts.onSettings) {
      const reload = document.createElement("button");
      reload.type = "button";
      reload.className = "workflow-shell-header-button";
      reload.setAttribute("data-reload-sidecar", "");
      reload.textContent = "Reload sidecar";
      reload.title = "Restart the Python backend";
      reload.addEventListener("click", () => opts.onReloadSidecar?.());
      envTools.appendChild(reload);
    }
    if (opts.onSettings) {
      const settings = document.createElement("button");
      settings.type = "button";
      settings.className = "workflow-shell-header-button";
      settings.setAttribute("data-open-settings", "");
      settings.textContent = "Settings";
      settings.title = "Results folder and Python environment";
      settings.addEventListener("click", () => opts.onSettings?.());
      envTools.appendChild(settings);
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
  expertToggle.addEventListener("click", () => {
    const hidden = currentView() !== "setup";
    showView("setup");
    if (!hidden || !state.expertMode) setExpertMode(!state.expertMode);
  });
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
  if (opts.headerHost) {
    opts.headerHost.replaceChildren(header);
    // It has to come before the tools it lets a keyboard user skip.
    opts.headerHost.closest("#app-shell")?.prepend(skipLink);
  }
  else root.appendChild(header);

  const body = document.createElement("div");
  body.className = "workflow-shell-body";
  body.setAttribute("data-shell-body", "");

  const stepperHost = document.createElement("nav");
  const rail = document.createElement("div");
  rail.className = "workflow-shell-rail";
  const fieldSearch = createFieldSearch({ schema: activeSchema, onPick: goToField });
  rail.append(fieldSearch.root, stepperHost);
  stepperHost.setAttribute("data-shell-stepper", "");
  stepperHost.setAttribute("aria-label", "Configuration workflow");
  body.appendChild(rail);

  const stepHost: StepHost = document.createElement("main");
  stepHost.className = "workflow-shell-step";
  stepHost.id = "workflow-main";
  stepHost.tabIndex = -1;
  stepHost.setAttribute("data-shell-step", "");
  stepHost.setAttribute("aria-label", "Workflow configuration");
  skipLink.addEventListener("click", () => {
    if (currentView() === "setup") stepHost.focus();
    else (currentView() === "runs" ? runsHost : checkHost).focus();
  });
  body.appendChild(stepHost);
  const redraw = createRenderHold(stepHost, () => render());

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

  const noticeHost = document.createElement("div");
  noticeHost.hidden = true;
  root.append(noticeHost, body);
  const runsHost = document.createElement("div");
  runsHost.className = "workflow-shell-runs";
  runsHost.hidden = true;
  runsHost.tabIndex = -1;
  runsHost.setAttribute("role", "main");
  runsHost.setAttribute("aria-label", "Runs");
  const checkHost = document.createElement("div");
  checkHost.className = "workflow-shell-runs";
  checkHost.hidden = true;
  checkHost.tabIndex = -1;
  checkHost.setAttribute("role", "main");
  checkHost.setAttribute("aria-label", "Check of the case");
  root.append(checkHost, runsHost);
  container.appendChild(root);

  // Inspector panes carry document listeners, so they mount exactly once.
  let inspectorTabs: ReturnType<typeof renderInspectorTabs> | null = null;
  const runTab = createRunTab({
    onState: (runState, detail) => {
      // The tab reports a run that is older than this shell while the tabs are being built.
      if (inspectorTabs === null) {
        outputRunRuntime = { ...outputRunRuntime, run: runState, exitCode: detail?.exitCode };
        return;
      }
      setRunViewState(runState, detail);
      opts.onRunState?.(runState, detail);
    },
  });
  inspectorTabs = renderInspectorTabs(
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
      onReveal: goToField,
    });
  }
  if (yamlPanel) {
    mountDocumentInspector(yamlPanel, {
      getDocument: () => documents.getState(),
    });
  }
  const stopResources = getResourceController()?.store.subscribe(() => {
    if (authoringRuntime) redraw.request();
  });
  const stopOutdated = opts.evaluation?.onOutdated(() => {
    clearStatus();
    checkPage?.changed();
  });
  const stopEvaluation = opts.evaluation?.subscribe((snapshot) => {
    pullEvaluation(snapshot.document);
    const errorCount = snapshot.diagnostics.filter((item) => item.severity === "error").length;
    const warningCount = snapshot.diagnostics.filter((item) => item.severity === "warning").length;
    setValidationState(
      errorCount === 0 ? "valid" : "invalid",
      errorCount,
      undefined,
      warningCount
    );
    redraw.request();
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
    authoringRuntime?.destroy();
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
      variantChoices,
      compact: true,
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
    redraw.drawn();
    // Guided fields write to the document store only.
    if (authoring) pullEvaluation(documents.getState());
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
        eyebrow: authoring.ok ? "" : "Complete configuration",
        title: authoring.ok ? authoring.view.title : "Profile unavailable",
        detail: authoring.ok ? undefined : authoring.fatal.message,
        activeId: authoring.ok ? authoring.view.id : "",
        statusOf: statusOfPage,
      });
    } else {
      renderStepper(state, stepperHost, (step) => selectStep(step));
    }

    expertToggle.setAttribute("aria-pressed", String(state.expertMode));
    fieldSearch.root.hidden = activeSchema() === null;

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

  function activeSchema(): JsonSchema | null {
    return state.appId == null ? null : data.engineData[state.appId]?.authoringSchema ?? null;
  }

  function providerPage(id: string) {
    return authoring?.ok ? authoring.view.pages.find((page) => page.id === id) : undefined;
  }

  function statusOfPage(id: string) {
    const page = providerPage(id);
    return authoring?.ok && page ? pageStatus(authoring.view.pages, page, documents.getState()) : null;
  }

  /** The other pages as one line each, around the open page, so that the whole setup is in view. */
  function renderClosedPages(host: HTMLElement): void {
    const pages = authoringNavPages().filter((page) => page.kind === "provider" && page.reachable);
    const open = pages.findIndex((page) => page.id === state.currentStep);
    if (open < 0) return;
    const rows = pages.map((page) => closedPage(page.id, page.title));
    host.prepend(...rows.slice(0, open));
    host.append(...rows.slice(open + 1));
  }

  function closedPage(id: string, titleText: string): HTMLElement {
    const page = providerPage(id);
    const row = document.createElement("section");
    row.className = "authoring-closed-page";
    row.setAttribute("data-closed-page", id);
    const title = document.createElement("h2");
    title.textContent = titleText;
    const summary = document.createElement("p");
    if (page) summary.textContent = pageSummary(page, documents.getState().authored, activeSchema() ?? undefined);
    const change = document.createElement("button");
    change.type = "button";
    change.className = "nw-button nw-button--quiet nw-button--small";
    change.textContent = "Change";
    change.setAttribute("aria-label", `Change ${titleText}`);
    change.addEventListener("click", () => {
      selectStep(id);
      stepHost.querySelector<HTMLElement>("[data-authoring-page]")?.scrollIntoView?.({ block: "start" });
      stepHost.focus({ preventScroll: true });
    });
    row.append(title, summary);
    const status = statusOfPage(id);
    const mark = document.createElement("span");
    mark.className = "authoring-closed-page__status";
    if (status) mark.setAttribute("data-page-status", status.tone);
    mark.textContent = status?.text ?? "";
    row.append(mark, change);
    return row;
  }

  /** An edit makes the shown states out of date before the page is drawn again. */
  function clearStatus(): void {
    for (const item of root.querySelectorAll<HTMLElement>("[data-page-status]")) item.removeAttribute("data-page-status");
    for (const text of root.querySelectorAll(".authoring-closed-page__status, .workflow-stepper-status")) {
      text.textContent = "";
    }
    for (const item of stepperHost.querySelectorAll<HTMLElement>("[data-page-kind='provider']")) {
      if (item.getAttribute("data-step-state") === "completed") item.setAttribute("data-step-state", "available");
      const number = item.querySelector(".workflow-stepper-number");
      if (number) number.textContent = String(Array.from(item.parentElement?.children ?? []).indexOf(item) + 1);
      const button = item.querySelector("button");
      const title = item.querySelector(".workflow-stepper-label > span")?.textContent ?? "";
      if (button && !button.disabled) {
        button.setAttribute("aria-label", item.hasAttribute("data-current") ? `${title}, current step` : title);
      }
    }
  }

  /** Go to a field on its guided page, or in the complete editor when no page shows it. */
  function goToField(pointer: string): void {
    const concrete = concretePointer(pointer);
    const page = authoring?.ok ? pageOf(authoring.view.pages, concrete) : undefined;
    const reachable = page && authoringNavPages().some((item) => item.id === page.id && item.reachable);
    if (page && reachable) {
      if (state.expertMode || state.currentStep !== page.id) selectStep(page.id);
      if (focusField(stepHost, concrete, true)) return;
      const whole = Array.from(stepHost.querySelectorAll<HTMLElement>("[data-authoring-field]")).find(
        (field) => field.getAttribute("data-authoring-field") === concrete
      );
      if (whole) {
        whole.scrollIntoView?.({ block: "start" });
        const button = whole.querySelector<HTMLElement>("[data-toggle-card]:not([hidden]), input, select, [data-add-card]");
        button?.focus({ preventScroll: true });
        return;
      }
    }
    revealField(pointer);
  }

  function concretePointer(pointer: string): string {
    return formatPointer(parsePointer(pointer).map((token) => (token === ANY_TOKEN ? "0" : token)));
  }

  function renderQuestions(host: HTMLElement, outdated = false): void {
    const page = providerPage(state.currentStep);
    const workflows = state.appId === null ? [] : data.engineData[state.appId]?.guidedWorkflows ?? [];
    const header = host.querySelector(".authoring-page-header");
    if (!page || page.questions.length === 0 || workflows.length === 0 || !header) return;
    const authored = documents.getState().authored;
    const current = answers ?? answersOf(authored, workflows, defaultAt);
    host.querySelector("[data-guided-questions]")?.remove();
    header.after(
      renderQuestionsPanel({
        questions: page.questions,
        workflows,
        unmatched: page.questions_unmatched,
        answers: current,
        document: authored,
        defaultAt,
        earlier: seeded,
        outdated,
        labelOf: fieldName,
        onAnswer: (question, option) => {
          answers = { ...current, [question]: option };
          render();
        },
        onApply: (workflow, changes) => {
          answers = current;
          applyGuidedSetup(host, workflow, changes);
        },
      })
    );
  }

  /** The user may have edited fields after the panel was drawn; those edits must not get lost. */
  function applyGuidedSetup(host: HTMLElement, workflow: GuidedWorkflow, changes: string): void {
    let result: ReturnType<typeof applySetup> | null = null;
    try {
      result = applySetup(documents.getState().authored, workflow, defaultAt, seeded);
    } catch {
      /* The panel says why when it is drawn again. */
    }
    if (result === null || changesOf(result) !== changes) {
      renderQuestions(host, true);
    } else {
      seeded = result.seeded;
      // Fields that the setup fills in come into view.
      authoringRuntime?.resetCompactView();
      commitAuthored(result.document as FormState);
      render();
    }
    stepHost.querySelector<HTMLElement>("[data-question-outcome]")?.focus();
  }

  function defaultAt(pointer: string): unknown {
    const schema = activeSchema();
    if (schema === null) return undefined;
    try {
      const at = schemaAtPointer(schema, pointer);
      return typeof at === "object" ? at.default : undefined;
    } catch {
      return undefined;
    }
  }

  const checkTools: CheckPageTools = {
    placeOf(pointer) {
      const page = authoring?.ok ? pageOf(authoring.view.pages, pointer) : undefined;
      return page ? `${page.title}: ${fieldName(pointer)}` : fieldName(pointer);
    },
    goToField(pointer) {
      showView("setup");
      goToField(pointer);
    },
    showRunOptions() {
      showView("setup");
      if (root.getAttribute("data-inspector-collapsed") === "true") inspectorToggle.click();
      inspectorTabs?.select("run");
      inspectorHost.querySelector<HTMLElement>("[data-run-options] select, [data-run-options] input")?.focus();
    },
    patch(ops) {
      documents.dispatch({ type: "patch", ops });
      pullEvaluation(documents.getState());
      render();
    },
  };

  function fieldName(pointer: string): string {
    const position = /^(.+)\/(\d+)$/.exec(pointer);
    if (position) return `${fieldName(position[1]!)} ${Number(position[2]) + 1}`;
    const wanted = anyPosition(pointer);
    const entry = fieldIndex(activeSchema() ?? {}).find((item) => anyPosition(item.pointer) === wanted);
    const tokens = parsePointer(pointer);
    const name = entry?.label ?? readable(tokens[tokens.length - 1] ?? "");
    const block = tokens[tokens.length - 2];
    return block === undefined ? name : `${name} (${readable(block)})`;
  }

  function appendExperimentalPanel(host: HTMLElement): void {
    const schema = activeSchema();
    if (schema === null) return;
    const panel = renderExperimentalPanel({
      schema,
      document: documents.getState().authored,
      query: experimentalQuery,
      onQuery: (query) => {
        experimentalQuery = query;
      },
      onAllow: (allowed) => {
        applyAuthoredPatch(`/${OPT_IN_FIELD}`, allowed ? true : undefined, allowed ? "replace" : "remove");
        render();
      },
      onShow: revealField,
    });
    if (panel) host.appendChild(panel);
  }

  /** Open the complete editor at a field, or at the closest block around it that is present. */
  function revealField(pointer: string): void {
    expertSearchQuery = "";
    setExpertMode(true);
    const form = stepHost.querySelector<HTMLElement>("[data-expert-form]");
    if (form) focusField(form, concretePointer(pointer));
  }

  /** Focus a field, or the closest block around it unless `exact`, and open the sections it is in. */
  function focusField(form: HTMLElement, concrete: string, exact = false): boolean {
    const controls = Array.from(form.querySelectorAll<HTMLElement>("[data-pointer]"));
    for (const candidate of exact ? [concrete] : pointerAncestors(concrete)) {
      const found = controls.find((control) => control.getAttribute("data-pointer") === candidate);
      if (candidate === "" || !found) continue;
      for (let node: HTMLElement | null = found; node && node !== form; node = node.parentElement) {
        if (node.hidden && node.matches(".nw-widget-cards__content")) {
          node.parentElement?.querySelector<HTMLElement>(":scope > header [data-toggle-card]")?.click();
        }
        node.hidden = false;
        if (node instanceof HTMLDetailsElement) node.open = true;
      }
      const target = found.matches("input, select, textarea, button")
        ? found
        : found.querySelector<HTMLElement>("input, select, textarea") ?? found;
      if (target === found && !found.hasAttribute("tabindex") && found.matches("fieldset")) found.tabIndex = -1;
      found.scrollIntoView?.({ block: "center" });
      target.focus({ preventScroll: true });
      return true;
    }
    return false;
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
    appendExperimentalPanel(wrap);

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
      variantChoices,
      onPatch: (ops) => {
        documents.dispatch({ type: "patch", ops });
        pullEvaluation(documents.getState());
      },
    });
    decorateExpertPaths(formHost);

    const applySearch = (): void => {
      expertSearchQuery = search.value.trim().toLowerCase();
      const sections = searchableSections(formHost);
      let visible = 0;
      for (const section of sections) {
        const haystack = [
          section.getAttribute("data-group-path") ?? "",
          ...Array.from(section.querySelectorAll("[data-pointer]"), (control) =>
            (control.getAttribute("data-pointer") ?? "").slice(1).replace(/\//g, ".")
          ),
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

  /** The top-level entries of the form; the schema editor wraps them in one root block. */
  function searchableSections(formHost: HTMLElement): HTMLElement[] {
    const root = formHost.querySelector<HTMLElement>(":scope > fieldset[data-schema-kind='object']");
    return Array.from((root ?? formHost).children).filter(
      (child): child is HTMLElement => child instanceof HTMLElement && child.tagName !== "LEGEND"
    );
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
      renderQuestions(host);
      renderClosedPages(host);
      appendExperimentalPanel(host);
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

  /** A document needs the provider's schema identity before it can be evaluated, saved or run. */
  function withSchemaIdentity(document: SimulationDocument): SimulationDocument {
    if (document.appId === null || document.schemaId !== "") return document;
    const profile = data.engineData[document.appId]?.authoringProfile as
      | { document_schema?: { schema_id?: unknown; version?: unknown } }
      | null
      | undefined;
    const identity = profile?.document_schema;
    if (typeof identity?.schema_id !== "string") return document;
    return {
      ...document,
      schemaId: identity.schema_id,
      schemaVersion: (identity.version as SemanticVersion | undefined) ?? document.schemaVersion,
    };
  }

  /** Go on at once when nothing would be lost, otherwise after the user has agreed. */
  function whenDiscardable(question: string, proceed: () => void): void {
    if (!state.dirty && !documents.getState().dirty) {
      proceed();
      return;
    }
    const answer = opts.confirmDiscard ? opts.confirmDiscard() : askConfirmation(question, "Discard changes");
    if (typeof answer === "boolean") {
      if (answer) proceed();
      return;
    }
    const asked = documents.getState();
    void answer.then((agreed) => {
      // The answer is about the document that was open when the question appeared.
      const now = documents.getState();
      if (agreed && now.appId === asked.appId && jsonEqual(now.authored, asked.authored)) proceed();
    });
  }

  /** Forget what belongs to the values on screen, but not where the user is. */
  function keepPlaceOnly(): void {
    const place = captureInteractionState(stepHost);
    // The control shows the new value, not the text typed for the old one.
    if (place.focus) place.focus.text = null;
    variantChoices.clear();
    answers = null;
    seeded = [];
    interactionBySurface.clear();
    renderedSurfaceKey = null;
    interactionBySurface.set(surfaceKey(), place);
  }

  /** Forget what belongs to the document on screen: typed text, focus, filters and chosen variants. */
  function forgetDocumentView(): void {
    variantChoices.clear();
    interactionBySurface.clear();
    renderedSurfaceKey = null;
    expertSearchQuery = "";
    experimentalQuery = "";
    answers = null;
    seeded = [];
    showFileNotice(null);
    authoringRuntime?.resetCompactView();
    fieldSearch.reset();
    // Another document is there to be looked at.
    showView("setup");
  }

  function startFromTemplate(id: AppId, template: Template): void {
    // The list of examples can stay open while the user switches to another application.
    if (state.appId !== id || templateDocument(template) === undefined) return;
    whenDiscardable("Discard unsaved changes and start from the example?", () => openTemplate(id, template));
  }

  function openTemplate(id: AppId, template: Template): void {
    documents.dispatch({ type: "close" });
    // The first is where the file is; the second is its name in a checkout of NumerixWeave.
    const path = template["source_file"] ?? template["source_path"];
    syncDocument(
      withSchemaIdentity({
        ...documents.getState(),
        appId: id,
        authored: templateDocument(template),
        // Files that the example names are found relative to where it is kept.
        source: typeof path === "string" ? { format: "yaml", path, sha256: "", byte_length: null } : null,
      })
    );
  }

  function selectEngine(id: AppId): void {
    if (id === state.appId) return;
    whenDiscardable("Discard unsaved changes and switch application?", () => openApplication(id));
  }

  function openApplication(id: AppId): void {
    forgetDocumentView();
    closeTemplatePicker(root);
    documents.dispatch({ type: "close" });
    opts.onSessionClose?.();
    state = reduce(state, { type: "SELECT_ENGINE", appId: id });
    applyEngineData(id);
    state = { ...state, formState: fixedValues(data.engineData[id]?.authoringSchema) };
    documents.dispatch({
      type: "replace",
      document: withSchemaIdentity({ ...documents.getState(), appId: id, authored: state.formState }),
    });
    loadAuthoring(id);
    opts.onAppSelected?.(id);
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

  function showFileNotice(notice: FileNotice | null): void {
    noticeHost.replaceChildren(...(notice ? [renderFileNotice(notice, fieldName)] : []));
    noticeHost.hidden = notice === null;
  }

  function showView(view: ShellView): void {
    if (!hasView(view)) return;
    body.hidden = view !== "setup";
    runsHost.hidden = view !== "runs";
    checkHost.hidden = view !== "check";
    root.setAttribute("data-shell-page", view);
    for (const [name, button] of viewButtons) button.setAttribute("aria-pressed", String(name === view));
    if (view === "runs" && opts.mountRuns) {
      runsPage ??= opts.mountRuns(runsHost);
      void runsPage.refresh();
    } else if (view === "check" && opts.mountCheck) {
      checkPage ??= opts.mountCheck(checkHost, checkTools);
      checkPage.refresh();
    }
  }

  function hasView(view: ShellView): boolean {
    return view === "setup" || (view === "runs" ? opts.mountRuns : opts.mountCheck) !== undefined;
  }

  function currentView(): ShellView {
    if (!runsHost.hidden) return "runs";
    return checkHost.hidden ? "setup" : "check";
  }

  function selectStep(step: WorkflowStepId): void {
    if (authoring && authoringRuntime) {
      const nav = authoringNavPages().find((item) => item.id === step);
      if (!nav || !nav.reachable) return;
      if (!authoringRuntime.selectPage(step)) return;
      if (step !== state.currentStep) authoringRuntime.resetCompactView();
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
    authoringRuntime?.resetCompactView();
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
    forgetDocumentView();
    commitAuthored(next, { dirty: true });
    render();
  }

  function syncDocument(document: SimulationDocument, keepPlace = false): void {
    const previousAppId = state.appId;
    // Save and Run hand back the same content, and the user goes on where they were.
    const shown = documents.getState();
    if (document.appId !== shown.appId || !jsonEqual(document.authored, shown.authored)) {
      if (keepPlace && document.appId === shown.appId) keepPlaceOnly();
      else forgetDocumentView();
    }
    documents.dispatch({ type: "replace", document });
    const doc = documents.getState();
    if (doc.appId && doc.appId !== previousAppId) {
      closeTemplatePicker(root);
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
    inspectorTabs?.setBadge(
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
    inspectorTabs?.setBadge("run", badges[outputRunRuntime.run] ?? null);
  }

  syncRunBadge();
  render();

  return {
    getState: () => state,
    selectEngine,
    pickWorkflow,
    showView,
    setLocked(locked) {
      const tools = headerTools.querySelector("[data-shell-document-tools]");
      for (const part of [context, tools, engineSwitchHost, noticeHost, stepHost, inspectorHost, checkHost]) {
        part?.toggleAttribute("inert", locked);
      }
      // The list of examples stays open beside the page, and an example replaces the case.
      if (locked) closeTemplatePicker(root);
    },
    collapseInspector() {
      if (root.getAttribute("data-inspector-collapsed") !== "true") inspectorToggle.click();
    },
    labelOf: fieldName,
    refreshRuns: () => {
      if (!runsHost.hidden) void runsPage?.refresh();
    },
    showFileNotice,
    currentView,
    presentDocument() {
      const guided = authoring !== null ? authoring.ok : (state.workflows?.workflows.length ?? 0) > 0;
      setExpertMode(!guided);
      showView("setup");
    },
    selectStep,
    setExpertMode,
    setFormValue,
    setMesh,
    loadConfig,
    syncDocument,
    isTyping: () => redraw.held(),
    getDocument: () => documents.getState(),
    getRunPane: () => runTab.getPane(),
    setValidationState,
    setRunViewState,
    destroy: () => {
      redraw.destroy();
      stopResources?.();
      stopEvaluation?.();
      stopOutdated?.();
      runTab.destroy();
      header.remove();
      skipLink.remove();
      runsPage?.destroy();
      checkPage?.destroy();
      authoringRuntime?.destroy();
    },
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

/**
 * What a new configuration starts with: the top-level fields that allow one value only, such as
 * the version of the format. An application can demand them, and the user has nothing to choose.
 */
function fixedValues(schema: JsonSchema | null | undefined): FormState {
  if (schema === null || typeof schema !== "object" || !schema.properties) return {};
  const fixed = Object.entries(schema.properties).filter(([, field]) => typeof field === "object" && "const" in field);
  return Object.fromEntries(fixed.map(([name, field]) => [name, (field as { const: unknown }).const])) as FormState;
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
