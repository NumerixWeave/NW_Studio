/**
 * Application boot and event wiring: wait for the sidecar, negotiate
 * `/api/healthz` + `/api/system`, load provider data through the capability
 * protocol, mount the workflow shell and register IPC listeners. Document
 * open/save uses protocol recognize/parse/evaluate/render.
 */

import { listen } from "@tauri-apps/api/event";
import {
  getBackend,
  getBackendReady,
  LaunchFailedError,
  restartBackend,
  ensureWorkspaceReady,
  selectWorkspace,
  selectPython,
  openMeshDialog,
  type WorkspaceStatus,
  agentShell,
  assistantShell,
  localServerShell,
  clusterShell,
  readableFoldersShell,
  readOpenFile,
  writeTextFile,
  FILE_CHANGED,
  resultsShell,
  pictureShell,
  blenderShell,
  analysisShell,
  resultShell,
  runHistoryShell,
  revealContainedPath,
} from "./tauri.ts";
import { open } from "@tauri-apps/plugin-dialog";
import type { FormBinding } from "./form_renderer.ts";
import { startGuiTelemetry } from "./telemetry.ts";
import { mountExpertEditor } from "./workflows/expert_editor_bridge.ts";
import {
  mountWorkflowShell,
  type EngineData,
  type WorkflowShellController,
  type WorkflowShellData,
} from "./workflows/workflow_shell.ts";
import { fetchEngines, isEngineLive } from "./workflows/engine_registry.ts";
import { initialAppId } from "./workflows/workflow_store.ts";
import type {
  EngineInfo,
} from "./workflows/workflow_types.ts";
import { createAppSession, type AppSession } from "./platform/app_session.ts";
import type { CatalogChoice } from "./authoring/authoring_types.ts";
import type { JsonSchema } from "./schema/schema_types.ts";
import {
  bindResourceController,
  createResourceController,
} from "./platform/resource_controller.ts";
import type { AppId } from "./platform/app_catalog.ts";
import {
  jsonEqual,
  asFormState,
  createDocumentStore,
  documentFromEnvelope,
  reduceDocument,
  toDocumentEnvelopeInput,
  type DocumentStore,
  type SimulationDocument,
} from "./platform/document_store.ts";
import {
  envelopeForService,
  defaultDocumentFileIo,
  defaultProtocolTransport,
  openDocument,
  saveDocument,
  type SaveDocumentResult,
  inputFolder,
} from "./platform/document_controller.ts";
import { createEvaluationController, type EvaluationController } from "./platform/evaluation_controller.ts";
import type {
  EvaluationResult,
  RecognitionCandidate,
  RecognitionResult,
} from "./platform/api.generated.ts";
import { refusalMessage,
  createRunOptionsController,
  getRunOptions,
  installRunOptions,
} from "./platform/run_options.ts";
import {
  createResultsController,
  installResults,
  resultsWarning,
} from "./platform/results_folder.ts";
import { parseWorkflows } from "./authoring/guided_questions.ts";
import { refusedFolder, serviceReadsFolders } from "./platform/readable_folders.ts";
import { createCaseCheckController, groupsOf, notesOf, serviceChecksCases } from "./platform/case_check.ts";
import { mountCheckPage } from "./workflows/check_page.ts";
import { mountAgentPanel, type AgentPanel } from "./workflows/agent_panel.ts";
import { createFileSync } from "./workflows/file_sync.ts";
import type { Answered } from "./workflows/analysis_given.ts";
import { mountResultView } from "./workflows/result_view.ts";
import { installClusters } from "./platform/cluster_client.ts";
import { mountResultsOnly, type ResultsOnlyPage } from "./workflows/results_only.ts";
import { mountRunsPage } from "./workflows/runs_page.ts";
import { createRunRecorder, startedText, type RunDetails, type RunRecorder } from "./platform/run_history.ts";
import { openSettingsDialog } from "./workflows/settings_dialog.ts";
import { askConfirmation } from "./ui/confirm_dialog.ts";
import { createRunController } from "./platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
  type RunState,
} from "./platform/run_store.ts";
import { renderRegionMatrix, type MaterialEntry } from "./region_matrix.ts";
import { applyRegionBindings } from "./region_binding.ts";
import type { ErrorEntry, FormSpec, FormState, MeshFacts, ValidateResponse } from "./types.ts";
import {
  getNegotiatedProtocol,
  capabilityRequest,
  negotiateCapabilityProtocol,
  ProtocolNegotiationError,
} from "./platform/capability_client.ts";

type UiStatus = "idle" | "loading" | "running" | "error";

let _status: UiStatus = "loading";
let _formBinding: FormBinding | null = null;
let _documents: DocumentStore = createDocumentStore();
let _session: AppSession | null = null;
const _resources = createResourceController();
installRunOptions(createRunOptionsController());
installClusters({
  shell: clusterShell,
  currentCase: () => ({ name: documentName(activeDocument()), path: activeDocument().sourcePath }),
});
const _results = createResultsController(resultsShell);
installResults(_results);
_results.subscribe(syncResultsBanner);
bindResourceController(_resources);
let _evaluation: EvaluationController | null = null;

// boot() reruns on Retry; DOM and IPC listeners register once behind `_wired`.
let _wired = false;

/** The mounted workflow shell; null before boot and in tests, where DocumentStore is used. */
let _shell: WorkflowShellController | null = null;

/** Bounded, serializable state projection for opt-in telemetry. */
function guiTelemetrySnapshot(): unknown {
  const document = activeDocument();
  if (_shell !== null) {
    const state = _shell.getState();
    return {
      surface: "workflow",
      status: _status,
      appId: state.appId,
      workflowId: state.workflowId,
      currentStep: state.currentStep,
      expertMode: state.expertMode,
      dirty: document.dirty,
      mesh: state.mesh,
      formState: state.formState,
      resources: _resources.snapshotForTelemetry(),
    };
  }
  return {
    surface: "boot-or-document",
    status: _status,
    mesh: document.mesh,
    sourcePath: document.sourcePath,
    formState: asFormState(document.authored),
    resources: _resources.snapshotForTelemetry(),
  };
}

function activeDocument(): SimulationDocument {
  return _shell ? _shell.getDocument() : _documents.getState();
}

/** The authored tree: the shell's document when mounted, else the module DocumentStore. */
function activeFormState(): FormState {
  return asFormState(activeDocument().authored) as FormState;
}

function setStatus(
  text: string,
  kind: "idle" | "loading" | "running" | "error" = "idle"
): void {
  const headerEl = document.getElementById("header-status");
  const footerEl = document.getElementById("footer-status");
  if (headerEl) {
    headerEl.textContent = text;
    headerEl.title = text;
    headerEl.dataset["status"] = kind;
  }
  if (footerEl) {
    footerEl.textContent = text;
    footerEl.dataset["status"] = kind;
  }
  _status = kind;
}

let _bannerOwner: "results" | null = null;

function showBanner(
  message: string,
  kind: "info" | "error" = "info",
  actionLabel?: string,
  onAction?: () => void
): void {
  const banner = document.getElementById("app-banner");
  const msgEl = document.getElementById("banner-message");
  const actionBtn = document.getElementById("btn-banner-action");
  if (!banner || !msgEl) return;

  _bannerOwner = null;
  msgEl.textContent = message;
  banner.dataset["kind"] = kind;
  banner.dataset["visible"] = "true";

  if (actionBtn) {
    if (actionLabel && onAction) {
      actionBtn.textContent = actionLabel;
      actionBtn.style.display = "";
      actionBtn.onclick = onAction;
    } else {
      actionBtn.style.display = "none";
    }
  }
}

function hideBanner(): void {
  const banner = document.getElementById("app-banner");
  if (banner) banner.dataset["visible"] = "false";
  // An action that hides a message usually shows the next one at once; that one comes first.
  queueMicrotask(syncResultsBanner);
}

/** Register DOM and IPC handlers on the first call only. */
async function wireOnce(): Promise<void> {
  if (_wired) return;

  document.getElementById("btn-banner-dismiss")?.addEventListener("click", hideBanner);

  document.getElementById("btn-agent")?.addEventListener("click", () => {
    void toggleAgentPanel();
  });
  document.getElementById("btn-save")?.addEventListener("click", () => {
    void handleSave();
  });
  document.getElementById("btn-run")?.addEventListener("click", () => {
    void handleRun();
  });

  // No-shell (test harness) path: write mesh.file onto the DocumentStore tree.
  document.addEventListener("nw:mesh-loaded", (e) => {
    const facts = (e as CustomEvent<MeshFacts>).detail;
    if (!facts) return;
    if (_shell) {
      return;
    }
    const current = _documents.getState();
    const authored = JSON.parse(JSON.stringify(asFormState(current.authored))) as FormState;
    const meshNode =
      authored["mesh"] && typeof authored["mesh"] === "object" && !Array.isArray(authored["mesh"])
        ? (authored["mesh"] as FormState)
        : ((authored["mesh"] = {}) as FormState);
    meshNode["file"] = facts.path;
    meshNode["element_type"] = facts.element_type;
    _documents.dispatch({
      type: "replace",
      document: { ...current, authored, mesh: facts, dirty: true },
    });
    const input = _formBinding?.pathIndex.get("mesh/file");
    if (input && "value" in input) {
      (input as HTMLInputElement).value = facts.path;
    }
    rerenderRegionMatrix();
    applyRegionBindings(facts, authored, () => _formBinding?.scheduleValidate());
    _formBinding?.scheduleValidate();
  });

  await registerEventListeners();

  // Set only after registration succeeds, so Retry can wire again.
  _wired = true;
}

/** Counts the boots. After a restart only the newest may build the page. */
let _boots = 0;

async function boot(): Promise<void> {
  const own = ++_boots;
  setStatus("loading…", "loading");

  await wireOnce();

  // Pull workspace state: the shell emits workspace://* during .setup(), which
  // can run before the webview listens, so the bundled app would miss the event.
  setStatus("checking workspace…", "loading");
  let ws: WorkspaceStatus = "ready";
  try {
    ws = await ensureWorkspaceReady();
  } catch (err) {
    // Best effort: the backend poll below has its own error/Retry path.
    console.error("[main] ensureWorkspaceReady failed:", err);
  }
  if (ws === "needs_picker") {
    await showWorkspacePicker();
    return;
  }
  if (ws === "missing_python") {
    showMissingPythonBanner();
    return;
  }

  setStatus("waiting for backend…", "loading");
  let backendReady = false;
  try {
    await getBackendReady({ intervalMs: 1000 });
    backendReady = true;
  } catch (err) {
    if (own !== _boots) return;
    console.error("[main] Backend did not become ready:", err);
    if (err instanceof LaunchFailedError) {
      showLaunchFailure(err.event, err.message);
      return;
    }
    setStatus("backend unavailable", "error");
    showBanner(
      "Sidecar backend is not responding. Check your NumerixWeave workspace.",
      "error",
      "Retry",
      () => {
        hideBanner();
        void boot();
      }
    );
    return;
  }

  if (!backendReady || own !== _boots) return;

  setStatus("negotiating protocol…", "loading");
  try {
    await negotiateCapabilityProtocol();
  } catch (err) {
    if (own !== _boots) return;
    console.error("[main] capability protocol negotiation failed:", err);
    showProtocolNegotiationFailure(err);
    return;
  }

  setStatus("loading workflows…", "loading");
  try {
    const data = await loadShellData();
    if (own !== _boots) return;
    mountWorkflowShellPrimary(data);
  } catch (err) {
    if (own !== _boots) return;
    console.error("[main] failed to load the workflow shell:", err);
    setStatus("workflow load error", "error");
    showBanner(
      "Failed to load the workflow catalogue from the backend.",
      "error",
      "Retry",
      () => {
        hideBanner();
        void boot();
      }
    );
    return;
  }

  setStatus("idle", "idle");
  void _results.refresh();
}

/**
 * Load the provider inventory and app authoring resources through the
 * capability protocol. Option and field state comes from provider evaluation;
 * a planned app with an empty catalogue renders the coming-soon state.
 */
async function loadShellData(): Promise<WorkflowShellData> {
  let engines: EngineInfo[] = [];
  try {
    engines = await fetchEngines();
  } catch (err) {
    console.error("[main] /api/apps failed; inventory is empty:", err);
    engines = [];
  }

  const engineData: Partial<Record<AppId, EngineData>> = {};
  for (const engine of engines) {
    engineData[engine.app] = {
      catalog: null,
      manifest: null,
      spec: null,
      authoringProfile: null,
      ...(await loadAuthoringData(engine.app)),
    };
  }
  return { engines, engineData };
}

async function loadAuthoringData(appId: AppId): Promise<
  Pick<EngineData, "authoringProfile" | "authoringCatalogs" | "authoringSchema" | "guidedWorkflows">
> {
  const session = createAppSession(appId);
  try {
    const [authoringProfile, catalogs, schemas, workflows] = await Promise.all([
      session.loadAuthoringProfile().catch(() => null),
      session.loadCatalogs().catch(() => []),
      session.loadSchemas().catch(() => []),
      session.loadWorkflows().catch((err: unknown) => {
        // The pages work without the questions.
        console.warn("[main] load workflows failed:", err);
        return [];
      }),
    ]);
    const authoringCatalogs: CatalogChoice[] = catalogs.map((catalog) => ({
      id: catalog.id,
      entries: catalog.entries.map((entry) => ({
        label: entry.label,
        value: entry.value,
        available: entry.available,
        experimental: entry["maturity"] === "experimental",
      })),
    }));
    return {
      guidedWorkflows: parseWorkflows(workflows),
      authoringProfile,
      authoringCatalogs,
      authoringSchema:
        (schemas.find((schema) => schema.schema_id === authoringProfile?.document_schema.schema_id)
          ?.root as JsonSchema | undefined) ??
        (schemas[0]?.root as JsonSchema | undefined) ??
        null,
    };
  } catch {
    return { authoringProfile: null, authoringCatalogs: [], authoringSchema: null };
  } finally {
    session.close();
  }
}

/** Mount the workflow shell into `#app-body`, with one inspector and one run pipeline. */
function mountWorkflowShellPrimary(data: WorkflowShellData): void {
  const host = document.getElementById("app-body");
  if (!host) {
    console.warn("[main] #app-body not found; cannot mount the workflow shell");
    return;
  }
  leaveResultsOnly();
  host.setAttribute("aria-busy", "false");
  host.replaceChildren();
  _shell?.destroy();
  if (data.engines.length === 0) {
    _shell = null;
    _evaluation?.dispose();
    _evaluation = null;
    renderEmptyInventory(host);
    return;
  }
  // The open document survives a restart of the service, and so does its application.
  const openApp = _documents.getState().appId;
  const stillThere = data.engines.some((engine) => engine.app === openApp && isEngineLive(engine));
  const startId = stillThere ? openApp : initialAppId(data.engines);
  if (startId) {
    _session?.close();
    _session = createAppSession(startId);
    void bindSessionResources(_session);
  } else {
    void bindSessionResources(null);
  }
  _evaluation?.dispose();
  _evaluation = createEvaluationController({
    store: _documents,
    transport: defaultProtocolTransport(),
    onError: (error) => {
      console.error("[main] evaluation failed:", error);
      _shell?.setValidationState("failed", 0, String(error));
    },
  });
  const runController = getRunController() ?? createRunController();
  runController.setStartHandler(() => handleRun());
  _recorder?.stop();
  _recorder = createRunRecorder(runController.store, runHistoryShell, () => _shell?.refreshRuns());
  void runController.resume();
  watchOpenFile();
  // Another service may give another answer.
  _check.reset();
  _shell = mountWorkflowShell(host, data, {
    documentStore: _documents,
    evaluation: _evaluation,
    headerHost: document.getElementById("app-shell-tools"),
    onOpen: () => {
      void handleOpenDocument();
    },
    loadTemplates: async (appId) => {
      if (_session?.appId === appId) return _session.loadTemplates();
      const session = createAppSession(appId);
      try {
        return await session.loadTemplates();
      } finally {
        session.close();
      }
    },
    onSave: () => {
      void handleSave();
    },
    onValidate: () => {
      void handleValidate();
    },
    onRun: () => {
      void handleRun();
    },
    onLocateVenv: () => {
      void handleLocateVenv();
    },
    onReloadSidecar: () => {
      void handleReloadSidecar();
    },
    onSettings: handleSettings,
    mountRuns: (host) =>
      mountRunsPage(host, {
        shell: runHistoryShell,
        runs: runController.store,
        currentCase: () => ({
          appId: activeDocument().appId,
          name: documentName(activeDocument()),
          path: activeDocument().sourcePath,
        }),
        appLabel: (appId) => data.engines.find((engine) => engine.app === appId)?.label ?? appId,
        showFolder: revealContainedPath,
        openSetup: openSetupOfRun,
        onCancel: () => void runController.cancel(),
        clusters: clusterShell,
        mountResults: showResults,
      }),
    mountCheck: serviceChecksCases()
      ? (host, tools) => mountCheckPage(host, { ...tools, controller: _check, onRun: () => void runFromCheck(), onAllowFolder: (folder) => void allowFolder(folder), isBesideCase })
      : undefined,
    onRunState,
    initialAppId: startId,
    onAppSelected: (appId) => {
      _session?.close();
      _session = createAppSession(appId);
      void bindSessionResources(_session);
    },
    onSessionClose: () => {
      _session?.close();
      _session = null;
      void bindSessionResources(null);
    },
  });
  _shell.setLocked(_agent?.isWorking() === true);
  void _file.repaint();
}

const _answered: Answered = new Map();

function showResults(place: HTMLElement, runId: string): () => void {
  return mountResultView(place, {
    shell: resultShell,
    pictures: pictureShell,
    blender: blenderShell,
    analysis: analysisShell,
    runId,
    others: () => otherRuns(runId),
    answered: _answered,
    // The library for drawing is large, so it is loaded with the first picture.
    draw: async (canvas) => (await import("./workflows/result_picture.ts")).createPicture(canvas),
  });
}

/** The runs of the list without the shown one. A name that several have gets the time of the start. */
async function otherRuns(runId: string): Promise<{ id: string; name: string }[]> {
  const { runs } = await runHistoryShell.list(activeDocument().sourcePath);
  return runs.filter((run) => run.run_id !== runId).map((run) => {
    const name = run.name || "Unnamed run";
    const isAlone = runs.filter((other) => (other.name || "Unnamed run") === name).length === 1;
    return { id: run.run_id, name: isAlone ? name : `${name}, ${startedText(run.started_ms)}` };
  });
}

let _resultsOnly: ResultsOnlyPage | null = null;

/**
 * Say why NumerixWeave is not there and how to add it. Without the service there are no forms and
 * no checks, but the runs can be looked at, so they are shown below the message. When the forms
 * are open already, they stay and the banner says it.
 */
function showMissingService(title: string, message: string, label: string, locate: () => Promise<void>): void {
  const host = document.getElementById("app-body");
  if (!host || _shell) {
    showBanner(message, "error", label, () => void locate());
    return;
  }
  hideBanner();
  _resultsOnly ??= mountResultsOnly(host, {
    onSettings: handleSettings,
    mountRuns: (place) =>
      mountRunsPage(place, {
        shell: runHistoryShell,
        runs: (getRunController() ?? createRunController()).store,
        currentCase: () => ({ appId: null, name: "", path: null }),
        appLabel: (appId) => appId,
        showFolder: revealContainedPath,
        onCancel: () => undefined,
        clusters: clusterShell,
        mountResults: showResults,
      }),
  });
  document.body.dataset["resultsOnly"] = "";
  _resultsOnly.update({
    title,
    message: `${message}\n\nYou can look at the runs in the results folder; setting up and running cases needs NumerixWeave.`,
    onLocate: () => void locate(),
  });
}

function leaveResultsOnly(): void {
  _resultsOnly?.destroy();
  _resultsOnly = null;
  delete document.body.dataset["resultsOnly"];
}

function renderEmptyInventory(host: HTMLElement): void {
  const panel = document.createElement("section");
  panel.className = "app-boot-state";
  panel.setAttribute("data-empty-inventory", "");
  panel.setAttribute("role", "status");
  const title = document.createElement("h2");
  title.textContent = "No applications available";
  const body = document.createElement("p");
  body.textContent =
    "No capability providers are installed in this Python environment. Locate a Python environment that includes NumerixWeave applications, then retry.";
  const action = document.createElement("button");
  action.type = "button";
  action.textContent = "Locate Python…";
  action.addEventListener("click", () => {
    void handleLocateVenv();
  });
  panel.append(title, body, action);
  host.appendChild(panel);
}

/** Re-point the app at a Python `.venv` folder, restart the sidecar and re-boot. */
async function handleLocateVenv(): Promise<void> {
  try {
    const folder = await open({ directory: true, multiple: false });
    if (!folder || typeof folder !== "string" || !(await mayStopService())) return;
    setStatus("setting python…", "loading");
    await selectPython(folder);
    hideBanner();
    await startService();
  } catch (err) {
    console.error("[main] handleLocateVenv failed:", err);
    setStatus("python error", "error");
    showMissingService("NumerixWeave is not set up", `Could not use the selected path: ${err}`, "Locate Python…", handleLocateVenv);
  }
}

/** Restart the Python sidecar, then re-boot. */
async function handleReloadSidecar(): Promise<boolean> {
  if (!(await mayStopService())) {
    setStatus("not restarted; the new settings count from the next start on", "idle");
    return false;
  }
  try {
    setStatus("reloading sidecar…", "loading");
    await startService();
    return true;
  } catch (err) {
    console.error("[main] handleReloadSidecar failed:", err);
    setStatus("sidecar error", "error");
    showMissingService("NumerixWeave did not start", `Could not restart the backend: ${err}`, "Locate Python…", handleLocateVenv);
    return false;
  }
}

function handleSettings(): void {
  openSettingsDialog({
    results: _results,
    pickFolder: async () => {
      const picked = await open({ directory: true, multiple: false });
      return typeof picked === "string" ? picked : null;
    },
    showFolder: revealContainedPath,
    isRunActive: () => _startingRun || getRunController()?.isActive() === true,
    restartService: async () => void (await handleReloadSidecar()),
    locatePython: handleLocateVenv,
    // Also without a service: a folder in the list can be why it does not start.
    folders: serviceReadsFolders() || getNegotiatedProtocol() === null ? readableFoldersShell : undefined,
    clusters: clusterShell,
    localModels: localServerShell,
    assistant: { shell: assistantShell, casePath: () => activeDocument().sourcePath, showFile: revealContainedPath },
  });
}

/** A file named by a relative path is expected here. An example names no folder of the user. */
function isBesideCase(path: string): boolean {
  const { sourcePath } = activeDocument();
  if (sourcePath === null) return true;
  const folder = sourcePath.replace(/[^\\/]*$/, "");
  return path.startsWith(folder);
}

/**
 * Let the service read a folder, when the user agrees. The service gets its folders at the start,
 * so it restarts. True when it runs with the new folder.
 */
async function allowFolder(folder: string): Promise<boolean> {
  const running = getRunController()?.isActive() === true;
  const question =
    `The files are in ${folder}, which Studio may not read yet. Allow it to read this folder and everything below it?` +
    (running ? " The service restarts, and that ends the run." : "");
  if (!(await askConfirmation(question, "Allow this folder"))) return false;
  try {
    await readableFoldersShell.add(folder);
  } catch (error) {
    showBanner(`The folder was not added: ${error instanceof Error ? error.message : String(error)}`, "error");
    return false;
  }
  return handleReloadSidecar();
}

/** Whether a run has been started since the service was. */
let _ranInService = false;

/** The service removes its temporary folder when it stops, so the user decides about results in it. */
async function mayStopService(): Promise<boolean> {
  const temporary = _results.getState().info?.temporary === true;
  if (!temporary || !_ranInService) return true;
  return askConfirmation(
    "The results of this session are in a temporary folder and are removed when the service restarts. Copy them first if you need them. Restart now?",
    "Restart and remove results"
  );
}

/** Key of the results warning that the user has seen in the banner. */
let _seenResultsWarning: string | null = null;

/** Keep the banner in step with the results folder, without taking the place of another message. */
function syncResultsBanner(): void {
  const state = _results.getState();
  if (state.measuring) return;
  const warning = resultsWarning(state);
  const banner = document.getElementById("app-banner");
  const visible = banner?.dataset["visible"] === "true";
  const own = visible && _bannerOwner === "results";
  if (warning === null) {
    if (state.usage) _seenResultsWarning = null;
    if (own) hideBanner();
    return;
  }
  if (warning.key === _seenResultsWarning && !own) return;
  // Shown when the other message is dismissed.
  if (visible && !own) return;
  _seenResultsWarning = warning.key;
  showBanner(warning.text, "info", "Settings…", handleSettings);
  _bannerOwner = "results";
}

/** Materials from form state, labelled by `id`, then `name`, then `material_<index>`. */
function materialsFromState(): MaterialEntry[] {
  const raw = activeFormState()["materials"];
  if (!Array.isArray(raw)) return [];
  return raw.map((m, i) => {
    const mat = m as Record<string, unknown>;
    const id = legacyMaterialId(mat, i);
    const regions = Array.isArray(mat["regions"])
      ? (mat["regions"] as number[]).filter((r) => typeof r === "number")
      : [];
    return { id, regions };
  });
}

/** Re-render the region matrix from form-state materials and mesh volume tags. */
function rerenderRegionMatrix(): void {
  const matrixEl = document.getElementById("mount-region-matrix");
  if (!matrixEl) return;
  const volumeTags = activeDocument().mesh?.volume_tags ?? [];
  const materials = materialsFromState();
  renderRegionMatrix(materials, volumeTags, matrixEl, (_updated) => {
    const authored = activeFormState();
    const raw = authored["materials"];
    if (!Array.isArray(raw)) return;
    const updatedById = new Map(_updated.map((entry) => [entry.id, entry]));
    raw.forEach((value, index) => {
      if (value === null || typeof value !== "object" || Array.isArray(value)) return;
      const mat = value as Record<string, unknown>;
      const entry = updatedById.get(legacyMaterialId(mat, index));
      if (entry) mat["regions"] = entry.regions;
    });
    _documents.dispatch({
      type: "replace",
      document: { ...activeDocument(), authored, dirty: true },
    });
    _formBinding?.scheduleValidate();
  });
}

function legacyMaterialId(material: Record<string, unknown>, index: number): string {
  const value = material["id"] ?? material["name"];
  return typeof value === "string" && value.length > 0 ? value : `material_${index}`;
}

/** Stash the validated YAML and set the status badge (does not dispatch `nw:validated`). */
function handleValidated(response: ValidateResponse): void {

  // Errors plus warning/error lessons flip the badge; info does not.
  const hardErrors = response.errors?.length ?? 0;
  const hardLessons = (response.lessons_hits ?? []).filter(
    (l) => l.severity === "warning" || l.severity === "error"
  ).length;
  const issues = hardErrors + hardLessons;
  setStatus(
    issues === 0 ? "idle" : `${issues} issue(s)`,
    issues === 0 ? "idle" : "error"
  );
}

/**
 * Replace the form state with `config`, re-render form, region bindings and
 * matrix, then schedule a validate (renderForm does not validate on
 * construction). Headless File → Open harness only; production uses the shell.
 */
function loadConfigIntoForm(config: FormState, spec?: FormSpec): void {
  const formSpec = spec;
  const authored = JSON.parse(JSON.stringify(config)) as FormState;
  const current = _documents.getState();
  _documents.dispatch({
    type: "replace",
    document: { ...current, authored, dirty: true },
  });

  const mount = document.getElementById("mount-form-sections");
  if (mount && formSpec) {
    const { binding } = mountExpertEditor(formSpec, authored, mount, {
      onValidated: handleValidated,
      onStateChange: (path, value) => {
        _documents.dispatch({
          type: "patch",
          ops: [{ op: "replace", path: `/${path}`, value }],
        });
      },
    });
    _formBinding = binding;
    applyRegionBindings(current.mesh, authored, () => _formBinding?.scheduleValidate());
  }

  rerenderRegionMatrix();
  _formBinding?.scheduleValidate();
}

function setRunButtonsEnabled(enabled: boolean): void {
  const btn = document.getElementById("btn-run") as HTMLButtonElement | null;
  if (btn) btn.disabled = !enabled;
}

function onRunState(state: RunState, detail?: { exitCode?: number }): void {
  if (state === "running") {
    _ranInService = true;
    setStatus("running…", "running");
    return;
  }
  setRunButtonsEnabled(true);
  void _results.refresh();
  if (state === "done") {
    setStatus("run complete", "idle");
  } else if (state === "cancelled") {
    setStatus("run cancelled", "idle");
  } else {
    setStatus(
      detail?.exitCode !== undefined
        ? `run failed (exit ${detail.exitCode})`
        : "run failed",
      "error"
    );
  }
}

const _check = createCaseCheckController({
  document: activeDocument,
  options: async (appId) => getRunOptions()?.forRequest(appId),
  chosen: () => getRunOptions()?.getState().values,
});

let _startingRun = false;

/** The check page shows nothing of a run, so go on to the page that does. */
async function runFromCheck(): Promise<void> {
  const controller = getRunController();
  const follow = (): void => {
    if (controller?.isActive()) _shell?.showView("runs");
  };
  follow();
  const stop = controller?.store.subscribe(() => {
    if (!controller.isActive()) return;
    stop?.();
    follow();
  });
  try {
    await handleRun();
  } finally {
    stop?.();
  }
}

async function handleRun(): Promise<void> {
  if (agentHasCase()) return;
  // Evaluation and start take a while; a second click in that time means the same run.
  if (_startingRun) return;
  _startingRun = true;
  try {
    await startRun();
  } finally {
    _startingRun = false;
  }
}

function isUnchanged(document: SimulationDocument): boolean {
  const now = activeDocument();
  return now.appId === document.appId && jsonEqual(now.authored, document.authored);
}

async function startRun(): Promise<void> {
  const shell = _shell;
  const controller = getRunController();
  if (!shell || !controller || controller.isActive()) return;

  let document = activeDocument();
  const appId = document.appId;
  if (!appId) {
    setStatus("cannot run: no application is associated with this document", "error");
    return;
  }

  setRunButtonsEnabled(false);
  setStatus("evaluating…", "loading");
  shell.setValidationState("validating");

  let evaluation: EvaluationResult;
  try {
    evaluation = await capabilityRequest<EvaluationResult>(
      `/api/apps/${encodeURIComponent(appId)}/documents/evaluate`,
      { document: envelopeForService(document) }
    );
    if (!isUnchanged(document)) {
      setStatus("not started: the case was changed in the meantime", "error");
      setRunButtonsEnabled(true);
      return;
    }
    // The document as it is now: it may have been saved in the meantime.
    const next = reduceDocument(activeDocument(), { type: "evaluate", result: evaluation });
    adoptDocument(next);
    shell.syncDocument(next);
    document = activeDocument();
    projectEvaluation(evaluation);
    if (!evaluation.valid) {
      setStatus("fix evaluation errors before running", "error");
      shell.showView(serviceChecksCases() ? "check" : "setup");
      setRunButtonsEnabled(true);
      return;
    }
  } catch (err) {
    const folder = refusedFolder(err);
    if (folder !== "") {
      setStatus("not started", "idle");
      shell.setValidationState("failed", 0, refusalMessage(err));
      setRunButtonsEnabled(true);
      await allowFolder(folder);
      return;
    }
    console.error("[main] evaluate before run failed:", err);
    shell.setValidationState("failed", 0, String(err));
    setStatus("evaluate failed", "error");
    setRunButtonsEnabled(true);
    return;
  }

  if (!_session || _session.appId !== appId) {
    _session?.close();
    _session = createAppSession(appId);
  }
  let capabilities = _session.manifest?.capabilities ?? [];
  try {
    const manifest = await _session.loadManifest();
    capabilities = manifest.capabilities ?? [];
  } catch (err) {
    console.error("[main] load manifest before run failed:", err);
    setStatus("could not load run capabilities", "error");
    setRunButtonsEnabled(true);
    return;
  }

  // The service compares the case with its files and its mesh, which the evaluation does not.
  let notes: string[] | null = null;
  if (serviceChecksCases()) {
    setStatus("checking the case…", "loading");
    const check = await _check.ensure();
    if (!isUnchanged(document) || !_check.isCurrent()) {
      setStatus("not started: the case or its run options were changed during the check", "error");
      setRunButtonsEnabled(true);
      return;
    }
    if (check !== null && !check.ready) {
      setStatus("this case cannot run yet", "error");
      shell.showView("check");
      setRunButtonsEnabled(true);
      return;
    }
    // Without an answer, the start itself says what is wrong.
    notes = check === null ? null : notesOf(check);
  }

  let options: Record<string, unknown> | undefined;
  try {
    options = await getRunOptions()?.forRequest(appId);
  } catch (err) {
    setStatus(err instanceof Error ? err.message : String(err), "error");
    setRunButtonsEnabled(true);
    return;
  }

  const setup: SavedSetup = { document: toDocumentEnvelopeInput(document), source_path: document.sourcePath };
  _recorder?.expect(
    { app_id: appId, name: documentName(document) || null, options: options ?? null, notes },
    setup
  );
  // From here on the run itself is active, and the case can be edited, saved and compared again.
  _startingRun = false;
  const result = await controller.start({
    documentAppId: appId,
    document: envelopeForService(activeDocument()),
    evaluation,
    capabilities,
    options,
  });
  if (!result.ok) {
    setStatus(result.message, "error");
    setRunButtonsEnabled(true);
    // The reasons are listed there.
    shell.showView("setup");
  }
}

function projectEvaluation(evaluation: EvaluationResult): void {
  const errors: ErrorEntry[] = (evaluation.diagnostics ?? [])
    .filter((diagnostic) => diagnostic.severity === "error")
    .map((diagnostic) => ({
      loc: diagnostic.pointer.split("/").filter(Boolean),
      type: diagnostic.code,
      msg: diagnostic.message,
      input: null,
    }));
  const warnings = (evaluation.diagnostics ?? []).filter((diagnostic) => diagnostic.severity === "warning");
  handleValidated({ yaml: "", errors, lessons_hits: [], flowtrace: null });
  _shell?.setValidationState(evaluation.valid ? "valid" : "invalid", errors.length, undefined, warnings.length);
}

async function handleValidate(): Promise<void> {
  if (!_shell) return;
  if (serviceChecksCases()) {
    _shell.showView("check");
    return;
  }
  setRunButtonsEnabled(false);
  setStatus("validating…", "loading");
  _shell.setValidationState("validating");
  try {
    const snapshot = await _evaluation?.evaluateNow();
    if (!snapshot) throw new Error("the configuration could not be evaluated");
    const errorCount = snapshot.diagnostics.filter((item) => item.severity === "error").length;
    setStatus(
      errorCount === 0 ? "validation passed" : `${errorCount} validation error(s)`,
      errorCount === 0 ? "idle" : "error"
    );
  } catch (err) {
    console.error("[main] validation failed:", err);
    _shell.setValidationState("failed", 0, String(err));
    setStatus("validate failed", "error");
  } finally {
    setRunButtonsEnabled(true);
  }
}

async function mayDiscard(): Promise<boolean> {
  if (!activeDocument().dirty) return true;
  if (await askConfirmation("Discard unsaved changes and open this file?", "Discard changes")) return true;
  setStatus("idle", "idle");
  return false;
}

/** Open a configuration, chosen by the user unless `path` names it. True when it is open. */
async function handleOpenDocument(path?: string, allowed = false): Promise<boolean> {
  if (agentHasCase()) return false;
  setStatus("opening…", "loading");
  const io = defaultDocumentFileIo();
  let chosenPath: string | null = null;
  const pickOpenPath = async (): Promise<string | null> => {
    if (path !== undefined) return (chosenPath = path);
    chosenPath = await io.pickOpenPath();
    if (chosenPath !== null) _chosenFiles.add(chosenPath);
    return chosenPath;
  };
  const result = await openDocument({
    chooser: { chooseApp: promptApplicationChoice },
    io: { ...io, pickOpenPath },
  });
  if (!result.ok) {
    if (result.reason === "cancelled" || result.reason === "ambiguous-cancelled") {
      setStatus("idle", "idle");
      return false;
    }
    // Asked once only: the folder may stay out of reach after it was added.
    if (result.folder && chosenPath !== null && !allowed) {
      if (path === undefined && !(await mayDiscard())) return false;
      if (await allowFolder(result.folder)) return handleOpenDocument(chosenPath, true);
      setStatus("not opened", "idle");
      return false;
    }
    console.error("[main] open document failed:", result.message);
    setStatus(result.reason === "unrecognized" ? "unrecognized document" : "open failed", "error");
    showBanner(`Could not open YAML: ${result.message}`, "error");
    return false;
  }
  // A caller that names the file has asked already.
  if (path === undefined && !(await mayDiscard())) return false;
  hideBanner();
  if (_shell) {
    showOpened(result.document, result);
    if (result.folder) await allowFolder(result.folder);
    return true;
  }
  adoptDocument(result.document);
  loadConfigIntoForm(asFormState(result.document.authored) as FormState);
  setStatus("loaded", "idle");
  return true;
}

let _recorder: RunRecorder | null = null;

function documentName(document: SimulationDocument): string {
  const name = asFormState(document.authored)["name"];
  return typeof name === "string" ? name : "";
}

/** The setup as the user wrote it. The copy in the results has other paths in it. */
interface SavedSetup {
  document: ReturnType<typeof toDocumentEnvelopeInput>;
  source_path: string | null;
}

async function openSetupOfRun(runId: string, details: RunDetails): Promise<void> {
  if (agentHasCase()) return;
  const question = "Discard unsaved changes and open the setup of this run?";
  if (activeDocument().dirty && !(await askConfirmation(question, "Discard changes"))) return;
  if (!details.has_setup) {
    if (details.config !== null) await handleOpenDocument(details.config);
    return;
  }
  const saved = (await runHistoryShell.setup(runId)) as SavedSetup;
  hideBanner();
  const document = { ...saved.document, normalized: null, source: saved.document.source ?? null };
  showOpened(documentFromEnvelope(document, { sourcePath: saved.source_path }));
  // The case may have been changed since that run.
  if (saved.source_path !== null) await _file.compare(saved.source_path);
}

function showOpened(document: SimulationDocument, file?: { path: string; text: string }): void {
  // The shell first: it forgets the view of the document before when the content is another one.
  _shell?.syncDocument(document);
  adoptDocument(document);
  if (file) {
    _file.know(file.path, file.text);
  } else {
    _file.forget();
  }
  _shell?.presentDocument();
  setStatus("loaded", "idle");
}

/** The open file, which an AI assistant or an editor can change at the same time. */
const _file = createFileSync({
  read: readOpenFile,
  open: (path, text, appId) =>
    openDocument({
      io: { ...defaultDocumentFileIo(), pickOpenPath: async () => path, readText: async () => text },
      chooser: { chooseApp: async () => appId },
    }),
  current: activeDocument,
  show: (document) => {
    const view = _shell?.currentView() ?? "setup";
    _shell?.syncDocument(document, true);
    adoptDocument(document);
    _shell?.showView(view);
  },
  mark: (dirty) => {
    const document = activeDocument();
    if (document.dirty === dirty) return;
    if (_shell) _shell.syncDocument({ ...document, dirty });
    else adoptDocument({ ...document, dirty });
  },
  busy: () => _startingRun || _saving || _agent?.isWorking() === true || _shell?.isTyping() === true,
  notify: (notice) => _shell?.showFileNotice(notice),
  saveAs: () => handleSaveAs(),
  confirm: askConfirmation,
});

let _agent: AgentPanel | null = null;

async function toggleAgentPanel(): Promise<void> {
  const host = document.getElementById("agent-panel");
  if (!host) return;
  const show = host.hidden;
  host.hidden = !show;
  document.getElementById("btn-agent")?.setAttribute("aria-pressed", String(show));
  if (!show) return;
  _agent ??= mountAgentPanel(host, {
    shell: agentShell,
    current: () => {
      const { sourcePath, dirty, authored } = activeDocument();
      return { path: sourcePath, dirty: dirty || (sourcePath !== null && !_chosenFiles.has(sourcePath)), authored, text: sourcePath === null ? null : (_file.textOf(sourcePath) ?? null) };
    },
    save: saveCase,
    adopt: () => _file.adopt(),
    check: checkInWords,
    restore: restoreFile,
    lock: (locked) => {
      _shell?.setLocked(locked);
      if (locked || getRunController()?.isActive() !== true) setRunButtonsEnabled(!locked);
      const save = document.getElementById("btn-save") as HTMLButtonElement | null;
      if (save) save.disabled = locked;
    },
    look: () => void _file.look(),
    labelOf: (pointer) => _shell?.labelOf(pointer) ?? pointer,
    confirm: askConfirmation,
    onClose: () => void toggleAgentPanel(),
  });
  followCase();
  _shell?.collapseInspector();
  await _agent.open();
}

let _stopFollowing: () => void = () => undefined;

function followCase(): void {
  _stopFollowing();
  _stopFollowing = _documents.subscribe(() => {
    _agent?.caseChanged();
    _agent?.refresh();
  });
}

/** While an agent works, the case belongs to it. */
function agentHasCase(): boolean {
  if (_agent?.isWorking() !== true) return false;
  setStatus("the agent is working on this case; stop it first", "error");
  return true;
}

async function checkInWords(): Promise<string> {
  if (!serviceChecksCases()) return "";
  const check = await _check.run();
  if (check === null) return "Studio could not check the case.";
  const known = groupsOf(check).flatMap((group) => group.findings);
  const notes = known.length === 0 ? "" : ` See ${known.length === 1 ? "one note" : `${known.length} notes`} under Check.`;
  return `Studio checked the case: it ${check.ready ? "can run" : "cannot run yet"}.${notes} No simulation was started.`;
}

/** Undo what an agent did: the text from before goes back as it was, with its comments. */
async function restoreFile(text: string): Promise<void> {
  const path = activeDocument().sourcePath;
  const now = path === null ? undefined : _file.textOf(path);
  if (path === null || now === undefined) throw new Error("The case is not open any more.");
  await writeTextFile(path, text, now);
  await _file.adopt();
}

const FILE_LOOK_MS = 3000;
let _lookingAtFile = false;

function watchOpenFile(): void {
  if (_lookingAtFile) return;
  _lookingAtFile = true;
  window.addEventListener("focus", () => void _file.look());
  window.setInterval(() => void _file.look(), FILE_LOOK_MS);
}

let _saving = false;

/** Fields take over a value when they lose the focus, which a menu shortcut does not cause. */
function commitTyping(): void {
  const active = window.document.activeElement;
  if (!(active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement)) return;
  active.blur();
  if (active.isConnected) active.focus({ preventScroll: true });
}

/**
 * Save to the open file, or ask for a name when there is none that Studio may write to. True when
 * the case is saved.
 */
async function handleSave(): Promise<boolean> {
  return agentHasCase() ? false : saveCase();
}

async function saveCase(): Promise<boolean> {
  commitTyping();
  const { appId, sourcePath } = activeDocument();
  const known = sourcePath === null ? undefined : _file.textOf(sourcePath);
  // The setup of an earlier run names a file that the user has not chosen in this session.
  if (sourcePath === null || known === undefined || !_chosenFiles.has(sourcePath)) return saveTo(null);
  // YAML comments start a line or follow a space.
  if (/(^|\s)#/m.test(known) && known !== _written) {
    const question = "This file has comments. Studio writes the file anew when it saves, and the comments are lost.";
    if (!(await askConfirmation(question, "Save without comments"))) return false;
    // The answer is about the file that was open when the question appeared.
    const now = activeDocument();
    if (now.sourcePath !== sourcePath || now.appId !== appId) return false;
  }
  return saveTo(sourcePath);
}

async function handleSaveAs(): Promise<void> {
  if (agentHasCase()) return;
  commitTyping();
  await saveTo(null);
}

/** Files that the user has chosen in a dialog of this session; the shell writes to no other. */
const _chosenFiles = new Set<string>();
/** The text of the last save. A file that still has it holds nothing which a save would lose. */
let _written: string | null = null;

/** Save to `target`, or to a file that the user chooses. */
async function saveTo(target: string | null): Promise<boolean> {
  const document = activeDocument();
  if (!document.appId) {
    setStatus("cannot save: no application is associated with this document", "error");
    return false;
  }
  if (_saving) return false;
  setStatus("saving…", "loading");
  const io = defaultDocumentFileIo();
  // The text that belongs to this version; the file may change while the user picks a name.
  const expected = document.sourcePath === null ? undefined : _file.textOf(document.sourcePath);
  let result: SaveDocumentResult;
  _saving = true;
  try {
    result = await saveDocument(document, {
      io: {
        ...io,
        ...(target === null ? {} : { pickSavePath: async () => target }),
        writeText: (path, text) => writeTextFile(path, text, path === document.sourcePath ? expected : undefined),
      },
    });
  } finally {
    _saving = false;
  }
  if (!result.ok) {
    if (result.reason === "cancelled") {
      setStatus("idle", "idle");
      return false;
    }
    if (result.message.includes(FILE_CHANGED)) {
      setStatus("not saved: the file was changed outside Studio", "error");
      await _file.look();
      return false;
    }
    console.error("[main] save document failed:", result.message);
    setStatus("save failed", "error");
    showBanner(`Could not save the configuration: ${result.message}`, "error");
    return false;
  }
  _chosenFiles.add(result.path);
  _written = result.text;
  hideBanner();
  const now = activeDocument();
  if (now.appId !== document.appId || now.sourcePath !== document.sourcePath) {
    // Another document was opened in the meantime.
    setStatus("saved", "idle");
    return true;
  }
  // What the user changed during the save is still to be saved.
  const edited = !jsonEqual(now.authored, document.authored);
  const saved = edited ? { ...now, sourcePath: result.path, source: result.document.source, dirty: true } : result.document;
  adoptDocument(saved);
  _shell?.syncDocument(saved);
  _file.saved(result.path, result.text, document.authored);
  const folder = inputFolder(result.document);
  setStatus(folder ? `saved; its input files are still read from ${folder}` : "saved", "idle");
  return true;
}

function adoptDocument(document: SimulationDocument): void {
  _documents.dispatch({ type: "replace", document });
  const appId = document.appId;
  if (_session && _session.appId !== appId) {
    _session.close();
    _session = null;
  }
  if (appId && _session == null) {
    _session = createAppSession(appId);
    void bindSessionResources(_session);
  } else if (!appId) {
    void bindSessionResources(null);
  }
}

async function bindSessionResources(session: AppSession | null): Promise<void> {
  void getRunOptions()?.load(session?.appId ?? null);
  if (!session) {
    _resources.clearProvider();
    bindResourceController(_resources);
    return;
  }
  try {
    const manifest = await session.loadManifest();
    const operations = await session.loadOperations().catch(() => []);
    const catalogs = await session.loadCatalogs().catch(() => []);
    // A slow answer must not replace the provider of the application chosen since.
    if (session !== _session) return;
    _resources.bindProvider({
      appId: session.appId,
      operations,
      capabilities: manifest.capabilities ?? [],
      catalogs,
    });
  } catch {
    if (session !== _session) return;
    _resources.bindProvider({
      appId: session.appId,
      operations: [],
      capabilities: [],
      catalogs: [],
    });
  }
  bindResourceController(_resources);
}

function promptApplicationChoice(
  candidates: RecognitionCandidate[],
  _result: RecognitionResult
): Promise<AppId | null> {
  return new Promise((resolve) => {
    const existing = document.querySelector("[data-app-choice]");
    existing?.remove();
    const dialog = document.createElement("div");
    dialog.setAttribute("data-app-choice", "");
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-label", "Choose application");
    const title = document.createElement("p");
    title.textContent =
      "This document matches multiple applications. Choose one — Studio will not guess.";
    dialog.appendChild(title);
    for (const candidate of candidates) {
      const button = document.createElement("button");
      button.type = "button";
      button.setAttribute("data-app-choice-id", candidate.app_id);
      button.textContent = `${candidate.app_id} (${candidate.score.toFixed(2)})`;
      button.addEventListener("click", () => {
        dialog.remove();
        resolve(candidate.app_id);
      });
      dialog.appendChild(button);
    }
    const cancel = document.createElement("button");
    cancel.type = "button";
    cancel.textContent = "Cancel";
    cancel.addEventListener("click", () => {
      dialog.remove();
      resolve(null);
    });
    dialog.appendChild(cancel);
    document.body.appendChild(dialog);
  });
}

const handleOpenYaml = handleOpenDocument;

async function showWorkspacePicker(): Promise<void> {
  askForFolder(
    "workspace not found",
    "Studio found no NumerixWeave on this computer. Please locate your checkout.",
    selectWorkspace
  );
}

function showMissingPythonBanner(): void {
  askForFolder(
    "Python not found",
    "Studio found no Python environment for NumerixWeave. Please locate the folder containing your .venv directory.",
    selectPython
  );
}

/** Setting up and running needs this folder, so the question stays until a folder works. */
function askForFolder(status: string, message: string, select: (folder: string) => Promise<unknown>): void {
  const locate = async (): Promise<void> => {
    try {
      const folder = await open({ directory: true, multiple: false });
      if (typeof folder !== "string") return;
      await select(folder);
    } catch (err) {
      console.error("[main] the chosen folder was refused:", err);
      askForFolder(status, `This folder cannot be used: ${err}`, select);
      return;
    }
    hideBanner();
    setStatus("starting the service…", "loading");
    try {
      await startService();
    } catch (err) {
      console.error("[main] starting the service failed:", err);
      askForFolder("service not started", `The service could not be started: ${err}`, select);
    }
  };
  setStatus(status, "error");
  showMissingService("NumerixWeave is not set up", message, "Locate…", locate);
}

/** Start the service with the present settings. When that fails, an event says why. */
async function startService(): Promise<void> {
  // What an earlier start still waits for no longer counts; the shell starts one after the other.
  const own = ++_boots;
  _resultsOnly?.update({ title: "Starting NumerixWeave…", message: "You can go on looking at the runs.", onLocate: null });
  await restartBackend();
  _ranInService = false;
  // The results folder was looked at anew, also when there is no service.
  void _results.refresh();
  if (own !== _boots) return;
  try {
    await getBackend();
  } catch {
    return;
  }
  await boot();
}

const CAPABILITY_BACKEND_FAILURES = [
  {
    event: "sidecar://service-not-installed",
    status: "capability service not installed",
    message:
      "The capability service is not installed in the selected Python environment.",
    recover: "locate-python",
  },
  {
    event: "sidecar://missing-server-dependencies",
    status: "capability server dependencies missing",
    message:
      "The capability service is installed, but its server dependencies are missing.",
    recover: "locate-python",
  },
  {
    event: "sidecar://incompatible-protocol",
    status: "capability protocol incompatible",
    message:
      "The installed capability service protocol is incompatible with this desktop shell.",
    recover: "locate-python",
  },
  {
    event: "sidecar://no-providers",
    status: "no capability providers",
    message: "No NumerixWeave capability providers are installed.",
    recover: "locate-python",
  },
  {
    event: "sidecar://broken-providers",
    status: "capability providers unavailable",
    message: "One or more capability providers could not be loaded.",
    recover: "locate-python",
  },
  {
    event: "sidecar://probe-failed",
    status: "capability preflight failed",
    message: "The capability service preflight failed unexpectedly.",
    recover: "locate-python",
  },
] as const;

function showCapabilityBackendFailure(
  failure: (typeof CAPABILITY_BACKEND_FAILURES)[number],
  detail: string
): void {
  setStatus(failure.status, "error");
  const message = detail ? `${failure.message}\n\nDetails: ${detail}` : failure.message;
  if ("recover" in failure && failure.recover === "locate-python") {
    // It stays when no folder is chosen.
    showMissingService("NumerixWeave did not start", message, "Locate Python…", handleLocateVenv);
    return;
  }
  showBanner(message, "error");
}

function showProtocolNegotiationFailure(err: unknown): void {
  const detail = err instanceof Error ? err.message : String(err);
  const incompatible =
    err instanceof ProtocolNegotiationError &&
    err.envelope.code === "incompatible_protocol";
  const event = incompatible
    ? "sidecar://incompatible-protocol"
    : "sidecar://probe-failed";
  const failure = CAPABILITY_BACKEND_FAILURES.find((item) => item.event === event);
  if (!failure) return;
  showCapabilityBackendFailure(failure, detail);
}

const LAUNCH_FAILURES = [
  "workspace://needs-picker",
  "workspace://missing-python",
  "sidecar://unhealthy",
  ...CAPABILITY_BACKEND_FAILURES.map((failure) => failure.event),
];

/** Say why there is no service, by the name of the event that the shell sends. */
function showLaunchFailure(event: string, detail: string): void {
  if (event === "workspace://needs-picker") {
    void showWorkspacePicker();
    return;
  }
  if (event === "workspace://missing-python") {
    showMissingPythonBanner();
    return;
  }
  const failure = CAPABILITY_BACKEND_FAILURES.find((known) => known.event === event);
  if (failure) {
    showCapabilityBackendFailure(failure, detail);
    return;
  }
  setStatus("sidecar unhealthy", "error");
  showMissingService(
    "NumerixWeave did not start",
    `Backend Error: ${detail || "The simulation backend may be down."}\n\nPlease verify your Python environment path.`,
    "Locate Python / Restart…",
    handleLocateVenv
  );
}

async function registerEventListeners(): Promise<void> {
  // boot() asks for the same, because an event before this is lost.
  for (const event of LAUNCH_FAILURES) {
    await listen<string>(event, ({ payload }) => {
      console.log(`[main] ${event} received:`, payload);
      showLaunchFailure(event, payload || "");
    });
  }

  await listen("menu://open", () => {
    if (_resultsOnly) return setStatus("this needs NumerixWeave", "error");
    console.log("[main] menu://open received");
    void handleOpenDocument();
  });

  await listen("menu://save", () => {
    if (_resultsOnly) return setStatus("this needs NumerixWeave", "error");
    void handleSave();
  });

  await listen("menu://save_as", () => {
    if (_resultsOnly) return setStatus("this needs NumerixWeave", "error");
    console.log("[main] menu://save_as received");
    void handleSaveAs();
  });
}

window.addEventListener("DOMContentLoaded", () => {
  // Start before boot so a debugging session also sees initialization.
  void startGuiTelemetry(guiTelemetrySnapshot).finally(() => {
    void boot();
  });
});

/** @internal Reset the one-time wiring guard. */
export function _resetWiredForTest(): void {
  _wired = false;
  _shell = null;
  leaveResultsOnly();
  _agent?.destroy();
  _agent = null;
  _stopFollowing();
  _formBinding = null;
  _documents = createDocumentStore();
  _session?.close();
  _session = null;
  _resources.clearProvider();
  bindResourceController(_resources);
  _status = "idle";
  _seenResultsWarning = null;
  _bannerOwner = null;
  _ranInService = false;
  _resetRunControllerForTest();
}

export function getDocumentSnapshot(): SimulationDocument {
  return activeDocument();
}

export {
  boot,
  setStatus,
  showBanner,
  hideBanner,
  openMeshDialog,
  ensureWorkspaceReady,
  wireOnce,
  handleOpenYaml,
  handleOpenDocument,
  handleSaveAs,
  handleValidate,
};
