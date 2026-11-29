/**
 * Application boot and event wiring: wait for the sidecar, negotiate
 * `/api/healthz` + `/api/system`, load provider data through the capability
 * protocol, mount the workflow shell and register IPC listeners. Document
 * open/save uses protocol recognize/parse/evaluate/render.
 */

import { listen } from "@tauri-apps/api/event";
import {
  api,
  getBackendReady,
  restartBackend,
  ensureWorkspaceReady,
  selectWorkspace,
  selectPython,
  openMeshDialog,
  type WorkspaceStatus,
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
import { fetchEngines } from "./workflows/engine_registry.ts";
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
  asFormState,
  createDocumentStore,
  reduceDocument,
  toDocumentEnvelopeInput,
  type DocumentStore,
  type SimulationDocument,
} from "./platform/document_store.ts";
import {
  defaultProtocolTransport,
  openDocument,
  saveDocument,
} from "./platform/document_controller.ts";
import { createEvaluationController, type EvaluationController } from "./platform/evaluation_controller.ts";
import type {
  EvaluationResult,
  RecognitionCandidate,
  RecognitionResult,
} from "./platform/api.generated.ts";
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
    headerEl.dataset["status"] = kind;
  }
  if (footerEl) {
    footerEl.textContent = text;
    footerEl.dataset["status"] = kind;
  }
  _status = kind;
}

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
}

/** Register DOM and IPC handlers on the first call only. */
async function wireOnce(): Promise<void> {
  if (_wired) return;

  document.getElementById("btn-banner-dismiss")?.addEventListener("click", hideBanner);

  document.getElementById("btn-save")?.addEventListener("click", () => {
    void handleSaveAs();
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

async function boot(): Promise<void> {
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
    console.error("[main] Backend did not become ready:", err);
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

  if (!backendReady) return;

  setStatus("negotiating protocol…", "loading");
  try {
    await negotiateCapabilityProtocol();
  } catch (err) {
    console.error("[main] capability protocol negotiation failed:", err);
    showProtocolNegotiationFailure(err);
    return;
  }

  setStatus("loading workflows…", "loading");
  try {
    const data = await loadShellData();
    mountWorkflowShellPrimary(data);
  } catch (err) {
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
  Pick<EngineData, "authoringProfile" | "authoringCatalogs" | "authoringSchema">
> {
  const session = createAppSession(appId);
  try {
    const [authoringProfile, catalogs, schemas] = await Promise.all([
      session.loadAuthoringProfile().catch(() => null),
      session.loadCatalogs().catch(() => []),
      session.loadSchemas().catch(() => []),
    ]);
    const authoringCatalogs: CatalogChoice[] = catalogs.map((catalog) => ({
      id: catalog.id,
      entries: catalog.entries.map((entry) => ({
        label: entry.label,
        value: entry.value,
        available: entry.available,
      })),
    }));
    return {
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
  host.setAttribute("aria-busy", "false");
  host.replaceChildren();
  if (data.engines.length === 0) {
    _shell = null;
    _evaluation?.dispose();
    _evaluation = null;
    renderEmptyInventory(host);
    return;
  }
  const startId = initialAppId(data.engines);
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
  });
  const runController = getRunController() ?? createRunController();
  runController.setStartHandler(() => handleRun());
  _shell = mountWorkflowShell(host, data, {
    documentStore: _documents,
    evaluation: _evaluation,
    onOpen: () => {
      void handleOpenDocument();
    },
    onSave: () => {
      void handleSaveAs();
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
    onRunState,
    initialAppId: startId,
    onSessionClose: () => {
      _session?.close();
      _session = null;
      void bindSessionResources(null);
    },
  });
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
  const folder = await open({ directory: true, multiple: false });
  if (!folder || typeof folder !== "string") return;
  try {
    setStatus("setting python…", "loading");
    await selectPython(folder);
    await restartBackend();
    void boot();
  } catch (err) {
    console.error("[main] handleLocateVenv failed:", err);
    setStatus("python error", "error");
    showBanner(`Could not use the selected path: ${err}`, "error");
  }
}

/** Restart the Python sidecar, then re-boot. */
async function handleReloadSidecar(): Promise<void> {
  try {
    setStatus("reloading sidecar…", "loading");
    await restartBackend();
    void boot();
  } catch (err) {
    console.error("[main] handleReloadSidecar failed:", err);
    setStatus("sidecar error", "error");
    showBanner(`Could not restart the backend: ${err}`, "error");
  }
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

/**
 * Dispatch `nw:validated` for the panes. The expert-editor bridge dispatches it
 * on the form-edit path, so only `handleRun` calls this: one dispatch per path.
 */
function emitValidated(response: ValidateResponse): void {
  document.dispatchEvent(
    new CustomEvent<ValidateResponse>("nw:validated", { detail: response })
  );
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
    setStatus("running…", "running");
    return;
  }
  setRunButtonsEnabled(true);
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

async function handleRun(): Promise<void> {
  const shell = _shell;
  const controller = getRunController();
  if (!shell || !controller || controller.isActive()) return;

  const document = activeDocument();
  if (!document.appId) {
    setStatus("cannot run: no application is associated with this document", "error");
    return;
  }

  setRunButtonsEnabled(false);
  setStatus("evaluating…", "loading");
  shell.setValidationState("validating");

  let evaluation: EvaluationResult;
  try {
    evaluation = await capabilityRequest<EvaluationResult>(
      `/api/apps/${encodeURIComponent(document.appId)}/documents/evaluate`,
      { document: toDocumentEnvelopeInput(document) }
    );
    const next = reduceDocument(document, { type: "evaluate", result: evaluation });
    adoptDocument(next);
    shell.syncDocument(next);
    projectEvaluation(evaluation);
    if (!evaluation.valid) {
      setStatus("fix evaluation errors before running", "error");
      setRunButtonsEnabled(true);
      return;
    }
  } catch (err) {
    console.error("[main] evaluate before run failed:", err);
    shell.setValidationState("failed", 0, String(err));
    setStatus("evaluate failed", "error");
    setRunButtonsEnabled(true);
    return;
  }

  if (!_session || _session.appId !== document.appId) {
    _session?.close();
    _session = createAppSession(document.appId);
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

  const result = await controller.start({
    documentAppId: document.appId,
    document: toDocumentEnvelopeInput(activeDocument()),
    evaluation,
    capabilities,
  });
  if (!result.ok) {
    setStatus(result.message, "error");
    setRunButtonsEnabled(true);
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
  const response: ValidateResponse = {
    yaml: "",
    errors,
    lessons_hits: [],
    flowtrace: null,
  };
  handleValidated(response);
  emitValidated(response);
  _shell?.setValidationState(
    evaluation.valid ? "valid" : "invalid",
    errors.length
  );
}

/** Validate one snapshot and project the response into Issues/YAML and the Output/Run summary. */
async function validateActiveConfig(config: FormState): Promise<ValidateResponse> {
  const response = await api<ValidateResponse>("/api/validate", { config });
  handleValidated(response);
  emitValidated(response);
  const errorCount = response.errors?.length ?? 0;
  const warningCount = response.lessons_hits?.filter(
    (lesson) => lesson.severity === "warning"
  ).length ?? 0;
  _shell?.setValidationState(
    errorCount === 0 ? "valid" : "invalid",
    errorCount,
    undefined,
    warningCount
  );
  return response;
}

async function handleValidate(): Promise<void> {
  if (!_shell) return;
  setRunButtonsEnabled(false);
  setStatus("validating…", "loading");
  _shell.setValidationState("validating");
  try {
    const response = await validateActiveConfig(activeFormState());
    const errorCount = response.errors?.length ?? 0;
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

async function handleOpenDocument(): Promise<void> {
  setStatus("opening…", "loading");
  const result = await openDocument({
    chooser: { chooseApp: promptApplicationChoice },
  });
  if (!result.ok) {
    if (result.reason === "cancelled" || result.reason === "ambiguous-cancelled") {
      setStatus("idle", "idle");
      return;
    }
    console.error("[main] open document failed:", result.message);
    setStatus(result.reason === "unrecognized" ? "unrecognized document" : "open failed", "error");
    showBanner(`Could not open YAML: ${result.message}`, "error");
    return;
  }
  hideBanner();
  adoptDocument(result.document);
  if (_shell) {
    _shell.syncDocument(result.document);
    _shell.setExpertMode(true);
  } else {
    loadConfigIntoForm(asFormState(result.document.authored) as FormState);
  }
  setStatus("loaded", "idle");
}

async function handleSaveAs(): Promise<void> {
  const document = activeDocument();
  if (!document.appId) {
    setStatus("cannot save: no application is associated with this document", "error");
    return;
  }
  setStatus("saving…", "loading");
  const result = await saveDocument(document);
  if (!result.ok) {
    if (result.reason === "cancelled") {
      setStatus("idle", "idle");
      return;
    }
    console.error("[main] save document failed:", result.message);
    setStatus("save failed", "error");
    return;
  }
  adoptDocument(result.document);
  _shell?.syncDocument(result.document);
  setStatus("saved", "idle");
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
  if (!session) {
    _resources.clearProvider();
    bindResourceController(_resources);
    return;
  }
  try {
    const manifest = await session.loadManifest();
    const operations = await session.loadOperations().catch(() => []);
    const catalogs = await session.loadCatalogs().catch(() => []);
    _resources.bindProvider({
      appId: session.appId,
      operations,
      capabilities: manifest.capabilities ?? [],
      catalogs,
    });
  } catch {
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
  setStatus("workspace not found", "error");
  showBanner(
    "NumerixWeave workspace not found. Please locate your checkout.",
    "error",
    "Locate…",
    async () => {
      hideBanner();
      const folder = await open({ directory: true, multiple: false });
      if (folder && typeof folder === "string") {
        try {
          await selectWorkspace(folder);
          setStatus("workspace set, retrying…", "loading");
          void boot();
        } catch (err) {
          console.error("[main] selectWorkspace failed:", err);
          setStatus("workspace error", "error");
        }
      }
    }
  );
}

function showMissingPythonBanner(): void {
  setStatus("Python not found", "error");
  showBanner(
    "Python venv not found. Please locate the folder containing your .venv directory.",
    "error",
    "Locate…",
    async () => {
      hideBanner();
      const folder = await open({ directory: true, multiple: false });
      if (folder && typeof folder === "string") {
        try {
          await selectPython(folder);
          setStatus("python set, retrying…", "loading");
          void boot();
        } catch (err) {
          console.error("[main] selectPython failed:", err);
          setStatus("python error", "error");
          showBanner(
            `Could not use the selected path: ${err}`,
            "error",
            "Try Again…",
            () => {
              hideBanner();
              showMissingPythonBanner();
            }
          );
        }
      }
    }
  );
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
    showBanner(message, "error", "Locate Python…", () => {
      hideBanner();
      void handleLocateVenv();
    });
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

async function registerEventListeners(): Promise<void> {
  // Secondary signal: boot() already pulls this state via ensure_workspace_ready.
  await listen("workspace://needs-picker", () => {
    console.log("[main] workspace://needs-picker received");
    void showWorkspacePicker();
  });

  await listen("workspace://missing-python", () => {
    console.log("[main] workspace://missing-python received");
    showMissingPythonBanner();
  });

  await listen<string>("sidecar://unhealthy", (event) => {
    console.log("[main] sidecar://unhealthy received:", event.payload);
    setStatus("sidecar unhealthy", "error");
    const errorDetail = event.payload || "The simulation backend may be down.";
    showBanner(
      `Backend Error: ${errorDetail}\n\nPlease verify your Python environment path.`,
      "error",
      "Locate Python / Restart…",
      async () => {
        hideBanner();
        const folder = await open({ directory: true, multiple: false });
        if (folder && typeof folder === "string") {
          try {
            await selectPython(folder);
            setStatus("restarting sidecar…", "loading");
            await restartBackend();
            void boot();
          } catch (err) {
            console.error("[main] selectPython or restartBackend failed:", err);
            setStatus("restart error", "error");
            showBanner(
              `Failed to restart sidecar: ${err}`,
              "error"
            );
          }
        }
      }
    );
  });

  // Capability-service launch failures stay provider-neutral and distinct.
  for (const failure of CAPABILITY_BACKEND_FAILURES) {
    await listen<string>(failure.event, (event) => {
      console.log(`[main] ${failure.event} received:`, event.payload);
      showCapabilityBackendFailure(failure, event.payload || "");
    });
  }

  await listen("menu://open", () => {
    console.log("[main] menu://open received");
    void handleOpenDocument();
  });

  await listen("menu://save_as", () => {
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
  _formBinding = null;
  _documents = createDocumentStore();
  _session?.close();
  _session = null;
  _resources.clearProvider();
  bindResourceController(_resources);
  _status = "idle";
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
