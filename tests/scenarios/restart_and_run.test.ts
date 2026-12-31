import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, resolve } from "node:path";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { boot, getDocumentSnapshot, handleSaveAs, handleValidate, showBanner, _resetWiredForTest } from "../../src/main.ts";
import { getResourceController } from "../../src/platform/resource_controller.ts";
import { getRunOptions } from "../../src/platform/run_options.ts";
import { open, save } from "@tauri-apps/plugin-dialog";
import { getRunController } from "../../src/platform/run_store.ts";
import { _resetBackendCache } from "../../src/tauri.ts";
import { _resetNegotiationForTest } from "../../src/platform/capability_client.ts";

import { completed, sse, started, streamFrom } from "../runs/helpers.ts";

const mockInvoke = vi.mocked(invoke);

const HERE = dirname(fileURLToPath(import.meta.url));
const PROFILE = JSON.parse(
  readFileSync(resolve(HERE, "../authoring/fixtures/authoring_profile.json"), "utf8")
) as Record<string, unknown>;
const SCHEMA_BUNDLE = readFileSync(
  resolve(HERE, "../schema/fixtures/schema_bundle.json"),
  "utf8"
);

const APPS_JSON = JSON.stringify({
  apps: [
    { app_id: "tifem", status: "ready", manifest: { title: "TiFEM" } },
    { app_id: "tifft", status: "ready", manifest: { title: "TiFFT" } },
    { app_id: "tipf", status: "ready", manifest: { title: "TiPF" } },
  ],
});

/** Minor version of the protocol that the service speaks. */
let minor = 1;
let caseCheck: Record<string, unknown> = {};
let checks = 0;

const healthJson = (): string => JSON.stringify({
  status: "ok",
  service: "NumerixWeave capability service",
  protocol_version: { major: 1, minor, patch: 0 },
});

const systemJson = (): string => JSON.stringify({
  service: "NumerixWeave capability service",
  service_version: "0.1.0",
  protocol_version: { major: 1, minor, patch: 0 },
  auth_header: "X-Auth-Token",
  openapi_path: "/api/openapi.json",
});

/** Route mocked capability-service requests to provider-owned resources. */
function jsonResponse(bodyText: string): Response {
  return new Response(bodyText, {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

const RUN = { run_id: "run-1", state: "running", active: true, terminal: null, exit_code: null };
const WARNING = { code: "w", message: "coarse mesh", pointer: "/mesh", severity: "warning", source: "provider", span: null, fixes: [] };
let manifestDelay: Record<string, number> = {};
let runs = false;
let parsesComments = false;
/** What the service was told about where a document is. */
let sentPaths: string[] = [];
let refusedFolder = "";
/** An input file of the document is there, so only the evaluation is refused. */
let refusedInput = "";
let renderSources: unknown[] = [];
/** Keeps a run going until it resolves. */
let holdRun: Promise<void> | null = null;
let runBodies: Array<Record<string, unknown>> = [];

async function stubbedFetch(url: string, init?: RequestInit): Promise<Response> {
  const u = new URL(url);
  const app = u.pathname.split("/")[3] ?? "";
  if (u.pathname.endsWith("/manifest")) {
    await new Promise((resolve) => setTimeout(resolve, manifestDelay[app] ?? 0));
    const capability = { id: "simulation.run.local", title: "Run", available: true, unavailable_reason: "", maturity: "stable" };
    return jsonResponse(JSON.stringify({ app_id: app, capabilities: [capability] }));
  }
  if (u.pathname.endsWith("/operations")) return jsonResponse("[]");
  if (u.pathname.endsWith("/run-options")) {
    return jsonResponse(JSON.stringify({ app_id: app, supported: true, options_schema: { type: "object", properties: {} }, defaults: { processes: 1 } }));
  }
  if (u.pathname.endsWith("/workflows")) return jsonResponse("[]");
  if (u.pathname.endsWith("/documents/check")) {
    checks += 1;
    return jsonResponse(JSON.stringify({ app_id: app, sha256: "", valid: true, ready: true, findings: [], inputs: [], ...caseCheck }));
  }
  if (u.pathname === "/api/documents/recognize") {
    return jsonResponse(JSON.stringify({ ambiguity_threshold: 0.1, candidates: [{ app_id: "tifem", score: 0.9, confidence: "high" }] }));
  }
  if (u.pathname.endsWith("/documents/parse")) {
    const { content, source } = JSON.parse(String(init?.body)) as { content: string; source: { path: string } };
    sentPaths.push(source.path);
    if (refusedFolder !== "") {
      const body = { code: "path_outside_allowed_root", message: "Outside.", details: { folder: refusedFolder } };
      return new Response(JSON.stringify(body), { status: 422, headers: { "Content-Type": "application/json" } });
    }
    const text = parsesComments ? content.replace(/ #.*/, "") : content;
    const document = { app_id: app, authored: JSON.parse(text) as unknown, schema_id: "s", schema_version: { major: 1, minor: 0, patch: 0 }, provider_revision: "r" };
    return jsonResponse(JSON.stringify({ ok: true, document, diagnostics: [] }));
  }
  if (u.pathname.endsWith("/documents/render")) {
    const { document } = JSON.parse(String(init?.body)) as { document: { authored: unknown; source: unknown } };
    renderSources.push(document.source);
    return jsonResponse(JSON.stringify({ format: "yaml", text: JSON.stringify(document.authored) }));
  }
  if (u.pathname.endsWith("/documents/evaluate") && refusedInput !== "") {
    const body = { code: "path_outside_allowed_root", message: "Outside.", details: { folder: refusedInput } };
    return new Response(JSON.stringify(body), { status: 422, headers: { "Content-Type": "application/json" } });
  }
  if (u.pathname.endsWith("/documents/evaluate")) {
    await new Promise((resolve) => setTimeout(resolve, 20));
    const { document } = JSON.parse(String(init?.body)) as { document: unknown };
    return jsonResponse(JSON.stringify({ valid: true, diagnostics: [WARNING], suggested_fixes: [], ui_state: [], document }));
  }
  if (u.pathname === "/api/runs") {
    runBodies.push(JSON.parse(String(init?.body)) as Record<string, unknown>);
    if (runs) return new Response(JSON.stringify(RUN), { status: 202, headers: { "Content-Type": "application/json" } });
    return new Response(JSON.stringify({ message: "refused" }), { status: 422 });
  }
  if (u.pathname === "/api/runs/run-1/events" && holdRun) await holdRun;
  if (u.pathname === "/api/runs/run-1/events") {
    return new Response(streamFrom([sse(started), sse(completed)]), { status: 200 });
  }
  if (u.pathname === "/api/runs/run-1") return new Response("{}", { status: 404 });
  switch (u.pathname) {
    case "/api/healthz":
      return jsonResponse(healthJson());
    case "/api/system":
      return jsonResponse(systemJson());
    case "/api/apps":
      return jsonResponse(APPS_JSON);
    default:
      if (/^\/api\/apps\/[^/]+\/presentation$/.test(u.pathname)) {
        const appId = u.pathname.split("/")[3] ?? "unknown";
        return jsonResponse(JSON.stringify({ ...PROFILE, app_id: appId }));
      }
      if (/^\/api\/apps\/[^/]+\/catalogs$/.test(u.pathname)) {
        return jsonResponse("[]");
      }
      if (/^\/api\/apps\/[^/]+\/schemas$/.test(u.pathname)) {
        return jsonResponse(`[${SCHEMA_BUNDLE}]`);
      }
      throw new Error(`unexpected fetch to ${u.pathname}`);
  }
}

// The shell chrome boot() needs; #app-body starts with the index.html boot
// status and is replaced after data loads.
const APP_SHELL = `
  <div id="app-shell">
    <header id="app-header">
      <button id="btn-agent"></button>
      <button id="btn-save"></button>
      <button id="btn-run"></button>
      <span id="header-status"></span>
    </header>
    <div id="app-banner" data-visible="false" data-kind="info">
      <span id="banner-message"></span>
      <button id="btn-banner-action"></button>
      <button id="btn-banner-dismiss"></button>
    </div>
    <div id="app-body" aria-busy="true">
      <section class="app-boot-state" role="status">Preparing configuration workspace</section>
    </div>
    <aside id="agent-panel" hidden></aside>
    <footer id="app-footer"><span id="footer-status"></span></footer>
  </div>
`;

async function bootShell(): Promise<void> {
  await boot();
}

const switchTo = (app: string): void =>
  document.querySelector<HTMLButtonElement>(`[data-shell-engine-switch] [data-engine-switch-option='${app}']`)!.click();

/** Wait for something to become true. A busy computer can take seconds for it. */
const soon = <T>(check: () => T | Promise<T>): Promise<T> => vi.waitFor(check, { timeout: 10_000 });
vi.setConfig({ testTimeout: 30_000 });

const wait = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

describe("the application of the open document", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    manifestDelay = {};
    runBodies = [];
    runs = false;
    parsesComments = false;
    sentPaths = [];
    refusedFolder = "";
    refusedInput = "";
    renderSources = [];
    holdRun = null;
    minor = 1;
    caseCheck = {};
    checks = 0;
    document.body.innerHTML = APP_SHELL;
    // Studio looks at the open file every few seconds, so a file that was saved must be there.
    const files = new Map<unknown, unknown>();
    mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
      const { path, contents } = (args ?? {}) as { path?: unknown; contents?: unknown };
      if (cmd === "write_text_file") files.set(path, contents);
      if (cmd === "read_open_file") return files.get(path);
      if (cmd === "ensure_workspace_ready") return "ready";
      if (cmd === "get_backend") return { port: 1234, token: "tok" };
      if (cmd === "pick_document") return open({});
      if (cmd === "pick_save_path") return save({});
      return undefined;
    });
    vi.stubGlobal("fetch", vi.fn(stubbedFetch));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("stays selected when the service is restarted, and its run options are sent", async () => {
    await bootShell();
    switchTo("tifft");
    await wait(50);
    getRunOptions()!.setValues({ processes: 2 });
    await boot();
    expect(getDocumentSnapshot().appId).toBe("tifft");
    expect(getRunOptions()!.getState().appId).toBe("tifft");
    const controller = getRunController()!;
    await Promise.all([controller.requestStart(), controller.requestStart()]);
    expect(runBodies).toHaveLength(1);
    expect(runBodies[0]).toMatchObject({ app_id: "tifft", options: { processes: 2 } });
  });

  it("keeps the forms and says it in the banner when NumerixWeave is gone after a restart", async () => {
    await bootShell();
    const [, gone] = vi.mocked(listen).mock.calls.find(([name]) => name === "workspace://missing-python")!;
    gone({ event: "", id: 0, payload: null });
    await wait(10);
    expect(document.querySelector("[data-shell-body]")).not.toBeNull();
    expect(document.querySelector("[data-runs-page]")).toBeNull();
    expect(document.getElementById("app-banner")!.dataset["visible"]).toBe("true");
    expect(document.getElementById("banner-message")!.textContent).toContain(".venv");
    expect(document.getElementById("btn-banner-action")!.textContent).toBe("Locate…");
  });

  it("takes the place of the runs, and closes open results, when NumerixWeave comes", async () => {
    const shell = mockInvoke.getMockImplementation()!;
    let state = "needs_picker";
    const calls: string[] = [];
    const run = { run_id: "r1", name: "plate", started_ms: 1, frozen: false, record: null };
    const details = { folder: "/r/r1", shown: "/r/r1", config: null, has_setup: false, viewable: null, has_results: true, has_log: false };
    mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
      calls.push(cmd);
      if (cmd === "ensure_workspace_ready") return state;
      if (cmd === "list_runs") return { runs: [run], problem: null };
      if (cmd === "run_details") return details;
      if (cmd === "view_open") return { version: "1", grid: null, elements: 0, nodes: 0, length_unit: null, steps: [], fields: {} };
      return shell(cmd, args as never);
    });
    await boot();
    await wait(10);
    press("[data-run-action=results]");
    await wait(10);
    expect(document.querySelector(".nw-results")).not.toBeNull();
    state = "ready";
    await boot();
    expect(document.querySelector("[data-shell-body]")).not.toBeNull();
    expect(document.querySelector(".nw-results-only, .nw-results")).toBeNull();
    expect(document.body.dataset).not.toHaveProperty("resultsOnly");
    expect(calls).toContain("view_close");
  });

  it("keeps its provider when a slower one answers later", async () => {
    manifestDelay = { tifem: 80 };
    await bootShell();
    switchTo("tipf");
    await wait(160);
    expect(getResourceController()!.store.getState().appId).toBe("tipf");
  });

  /** The results commands of the desktop shell, with a state that a test changes. */
  function resultsShell(info: Record<string, unknown> = {}) {
    const state = {
      info: { folder: "/r", default_folder: "/d", warn_above_gb: 20, temporary: false, problem: "", ...info } as Record<string, unknown>,
      bytes: 30e9,
      measured: Promise.resolve(),
      restarts: 0,
    };
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (cmd, args, options) => {
      if (cmd === "results_info") return { ...state.info };
      if (cmd === "results_usage") {
        await state.measured;
        return { bytes: state.bytes, files: 3, oldest_modified_ms: Date.UTC(2026, 0, 2, 12), unreadable: 0 };
      }
      if (cmd === "save_results_settings") {
        const { folder, warnAboveGb } = args as { folder: string; warnAboveGb: number };
        Object.assign(state.info, { folder, warn_above_gb: warnAboveGb });
        return undefined;
      }
      if (cmd === "restart_backend") {
        state.restarts += 1;
        Object.assign(state.info, { temporary: false, problem: "" });
        return undefined;
      }
      return other(cmd, args, options);
    });
    return state;
  }

  const banner = (): string => {
    const element = document.getElementById("app-banner")!;
    return element.dataset["visible"] === "true" ? document.getElementById("banner-message")!.textContent! : "";
  };
  const press = (selector: string): void => document.querySelector<HTMLButtonElement>(selector)!.click();
  const setLimit = (value: string): void => {
    const input = document.querySelector<HTMLInputElement>("[data-results-limit]")!;
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const saveLimit = async (value: string): Promise<void> => {
    press("[data-open-settings]");
    await wait(10);
    setLimit(value);
    press("[data-settings-action='save']");
    await wait(10);
  };
  const run = async (): Promise<void> => {
    runs = true;
    await getRunController()!.requestStart();
    expect(getRunController()!.store.getState().phase).toBe("completed");
  };

  it("warns about a large results folder, once for each limit", async () => {
    const state = resultsShell();
    await bootShell();
    await soon(() => expect(banner()).toContain("30.0 GB"));
    expect(banner()).toContain("2 January 2026");
    press("#btn-banner-dismiss");
    await boot();
    await wait(20);
    expect(banner()).toBe("");
    await saveLimit("10");
    expect(banner()).toContain("Your limit is 10 GB");
    await saveLimit("50");
    expect(banner()).toBe("");
    state.bytes = 60e9;
    await boot();
    await soon(() => expect(banner()).toContain("60.0 GB"));
  });

  it("does not take the place of an error, and follows it", async () => {
    const state = resultsShell();
    let finish: () => void = () => undefined;
    state.measured = new Promise((resolve) => (finish = resolve));
    await bootShell();
    showBanner("Could not open YAML", "error");
    press("[data-open-settings]");
    await wait(10);
    press("[data-settings-action='cancel']");
    finish();
    await wait(10);
    expect(banner()).toBe("Could not open YAML");
    press("#btn-banner-dismiss");
    await wait(10);
    expect(banner()).toContain("30.0 GB");
  });

  it("reports temporary results also after a warning about the size", async () => {
    const state = resultsShell();
    await bootShell();
    await soon(() => expect(banner()).toContain("30.0 GB"));
    press("#btn-banner-dismiss");
    Object.assign(state.info, { temporary: true, problem: "The drive is not connected." });
    await boot();
    await soon(() => expect(banner()).toContain("The drive is not connected."));
    Object.assign(state.info, { temporary: false, problem: "" });
    state.bytes = 1;
    await boot();
    await soon(() => expect(banner()).toBe(""));
  });

  it("changes the folder after a run and stays usable", async () => {
    const state = resultsShell();
    await bootShell();
    await run();
    press("[data-open-settings]");
    await wait(10);
    press("[data-settings-action='default']");
    press("[data-settings-action='save']");
    await soon(() => expect(state.restarts).toBe(1));
    await soon(() => expect(document.getElementById("header-status")!.textContent).toBe("idle"));
    expect(document.querySelector("[data-shell-step]")!.childElementCount).toBeGreaterThan(0);
    expect(document.querySelector("[data-confirm-dialog]")).toBeNull();
  });

  it("asks before a restart removes the results of this session", async () => {
    const state = resultsShell({ temporary: true, problem: "The drive is not connected." });
    await bootShell();
    await run();
    press("[data-open-settings]");
    press("[data-reload-sidecar]");
    await wait(10);
    expect(document.querySelector("[data-confirm-dialog]")!.textContent).toContain("temporary folder");
    press("[data-confirm-answer='cancel']");
    await wait(10);
    expect(state.restarts).toBe(0);
    press("[data-open-settings]");
    press("[data-reload-sidecar]");
    await wait(10);
    press("[data-confirm-answer='confirm']");
    await soon(() => expect(state.restarts).toBe(1));
  });

  it("notes a run and shows it on the page of runs, until another document is opened", async () => {
    resultsShell();
    const other = mockInvoke.getMockImplementation()!;
    const noted: unknown[] = [];
    mockInvoke.mockImplementation(async (cmd, args, options) => {
      if (cmd === "record_run") return void noted.push(args);
      if (cmd === "list_runs") return { problem: null, runs: [{ run_id: "run-1", name: "bar", started_ms: 1, record: { app_id: "tifem", state: "done" } }] };
      if (cmd === "run_details") return { folder: "/r/run-1", shown: "/r/run-1", config: null, has_setup: true, viewable: null, has_log: false };
      if (cmd === "run_setup") return (noted[0] as { setup: unknown }).setup;
      return other(cmd, args, options);
    });
    await bootShell();
    await run();
    await wait(10);
    expect(noted).toMatchObject([
      { runId: "run-1", record: { app_id: "tifem", state: "running" } },
      { runId: "run-1", record: { state: "done" } },
    ]);
    press("[data-shell-view='runs']");
    await wait(10);
    const setup = document.querySelector<HTMLElement>("[data-shell-body]")!;
    expect(setup.hidden).toBe(true);
    expect(document.querySelector("[data-runs-page]")!.textContent).toContain("TiFEM");
    press("[data-run-action='setup']");
    await wait(10);
    expect(setup.hidden).toBe(false);
    expect(document.querySelector("[data-expert-toggle]")!.getAttribute("aria-pressed")).toBe("false");
    press("[data-shell-view='runs']");
    press("[data-expert-toggle]");
    expect(setup.hidden).toBe(false);
    expect(document.querySelector("[data-expert-editor]")).not.toBeNull();
    press("[data-shell-view='runs']");
    switchTo("tipf");
    await wait(10);
    expect(setup.hidden).toBe(false);
  });

  it("does not restart from Settings while a change there is not saved", async () => {
    const state = resultsShell();
    await bootShell();
    press("[data-open-settings]");
    await wait(10);
    const limit = document.querySelector<HTMLInputElement>("[data-results-limit]")!;
    limit.value = "7";
    limit.dispatchEvent(new Event("input"));
    press("[data-reload-sidecar]");
    await wait(10);
    expect(document.querySelector("[data-settings-message]")!.textContent).toBe("Save or cancel your changes first.");
    expect(state.restarts).toBe(0);
  });

  it("keeps warnings in the list of issues after Validate", async () => {
    await bootShell();
    await handleValidate();
    expect(document.querySelector("[data-inspector-panel='issues']")!.textContent).toContain("coarse mesh");
  });

  it("checks the case before a run, and starts nothing when it cannot run", async () => {
    minor = 3;
    caseCheck = { ready: false, findings: [{ level: "block", code: "x", message: "no node set TOP", pointer: "/mesh", scope: "document" }] };
    await bootShell();
    await getRunController()!.requestStart();
    expect(runBodies).toHaveLength(0);
    expect(document.querySelector("[data-check-page]")!.textContent).toContain("no node set TOP");
    expect(document.querySelector<HTMLElement>("[data-shell-body]")!.hidden).toBe(true);
    press("[data-check-action='field']");
    expect(document.querySelector<HTMLElement>("[data-shell-body]")!.hidden).toBe(false);
    expect(checks).toBe(1);
  });

  it("starts a case with notes and keeps them with the run", async () => {
    minor = 3;
    runs = true;
    caseCheck = { findings: [{ level: "warn", code: "x", message: "nothing holds z", pointer: "", scope: "document" }] };
    await bootShell();
    await getRunController()!.requestStart();
    await wait(20);
    expect(runBodies).toHaveLength(1);
    const noted = mockInvoke.mock.calls.filter(([command]) => command === "record_run").map(([, args]) => args);
    expect(noted[0]).toMatchObject({ record: { notes: ["nothing holds z"] } });
  });

  it("shows a change made outside, and does not save over one that it has not shown", async () => {
    let file = '{"name":"a"}';
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command === "read_text_file" || command === "read_open_file") return file;
      if (command === "write_text_file") {
        const { contents, expected } = args as { contents: string; expected?: string };
        if (expected !== undefined && expected !== file) throw "The file was changed outside Studio.";
        file = contents;
        return undefined;
      }
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    vi.mocked(save).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "a" }));
    await wait(80);
    file = '{"name":"b"}';
    window.dispatchEvent(new Event("focus"));
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "b" }));
    const name = document.querySelector<HTMLInputElement>("[data-shell-name-input]")!;
    name.value = "mine";
    name.dispatchEvent(new Event("input"));
    file = '{"name":"c"}';
    document.querySelector<HTMLButtonElement>("#btn-save")!.click();
    await soon(() => expect(document.querySelector("[data-file-notice]")!.textContent).toContain("In Studio: mine"));
    expect(file).toBe('{"name":"c"}');
    press("[data-file-action='keep-mine']");
    document.querySelector<HTMLButtonElement>("#btn-save")!.click();
    await soon(() => expect(getDocumentSnapshot().dirty).toBe(false));
    expect(JSON.parse(file)).toEqual({ name: "mine" });
  });

  it("never writes an older version over a change that came while a name was chosen", async () => {
    let file = '{"name":"a"}';
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command === "read_text_file" || command === "read_open_file") return file;
      if (command === "write_text_file") {
        const { contents, expected } = args as { contents: string; expected?: string };
        if (expected !== undefined && expected !== file) throw "The file was changed outside Studio.";
        file = contents;
        return undefined;
      }
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await vi.waitFor(() => expect(getDocumentSnapshot().authored).toEqual({ name: "a" }), 5_000);
    vi.mocked(save).mockImplementation(async () => {
      file = '{"name":"b"}';
      window.dispatchEvent(new Event("focus"));
      await wait(60);
      return "/cases/a.yaml";
    });
    await handleSaveAs();
    await vi.waitFor(() => expect(getDocumentSnapshot().authored).toEqual({ name: "b" }), 5_000);
    expect(file).toBe('{"name":"b"}');
  });

  it("does not start a run, or lose an edit, when the case changes during the evaluation", async () => {
    await bootShell();
    const start = getRunController()!.requestStart();
    const name = document.querySelector<HTMLInputElement>("[data-shell-name-input]")!;
    name.value = "newer";
    name.dispatchEvent(new Event("input"));
    await start;
    expect(runBodies).toHaveLength(0);
    expect(getDocumentSnapshot().authored).toMatchObject({ name: "newer" });
  });

  it("shows the run while it goes on, and still watches the file", async () => {
    minor = 3;
    runs = true;
    let end = (): void => {};
    holdRun = new Promise((resolve) => (end = resolve));
    let file = '{"name":"a"}';
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command === "read_text_file" || command === "read_open_file") return file;
      if (command === "list_runs") return { runs: [], problem: null };
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await wait(80);
    press("[data-shell-view='check']");
    await soon(() => expect(document.querySelector("[data-check-action='run']")).not.toBeNull());
    press("[data-check-action='run']");
    await soon(() => expect(runBodies).toHaveLength(1));
    await soon(() => expect(document.querySelector("[data-shell-page='runs']")).not.toBeNull());
    expect(getRunController()!.isActive()).toBe(true);
    file = '{"name":"b"}';
    window.dispatchEvent(new Event("focus"));
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "b" }));
    end();
    await soon(() => expect(getRunController()!.isActive()).toBe(false));
  });

  it("keeps the file of a case that is saved while the run is prepared", async () => {
    vi.mocked(save).mockResolvedValue("/cases/new.yaml");
    await bootShell();
    const start = getRunController()!.requestStart();
    document.querySelector<HTMLButtonElement>("#btn-save")!.click();
    await start;
    await wait(40);
    window.dispatchEvent(new Event("focus"));
    await wait(40);
    expect(mockInvoke).toHaveBeenCalledWith("read_open_file", expect.anything());
    expect(getDocumentSnapshot()).toMatchObject({ sourcePath: "/cases/new.yaml", dirty: false });
  });

  it("asks to allow a folder that the service may not read, and then opens the case", async () => {
    minor = 4;
    refusedFolder = "/drive/cases";
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command === "read_text_file" || command === "read_open_file") return '{"name":"far"}';
      if (command === "add_readable_folder") {
        expect(args).toEqual({ folder: "/drive/cases" });
        refusedFolder = "";
        return undefined;
      }
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/drive/cases/far.yaml");
    await bootShell();
    press("[data-open-document]");
    const agree = await soon(() => {
      const button = [...document.querySelectorAll("dialog button")].find((item) => item.textContent === "Allow this folder");
      expect(button).toBeDefined();
      return button as HTMLButtonElement;
    });
    expect(document.querySelector("dialog")!.textContent).toContain("/drive/cases");
    agree.click();
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "far" }));
    expect(sentPaths).toEqual(["/drive/cases/far.yaml", "/drive/cases/far.yaml"]);
    expect(getDocumentSnapshot().sourcePath).toBe("/drive/cases/far.yaml");
  });

  it("tells an older service only the name of the file", async () => {
    minor = 3;
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) =>
      command === "read_text_file" || command === "read_open_file" ? '{"name":"a"}' : other(command, args, options)
    );
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await soon(() => expect(sentPaths).toEqual(["a.yaml"]));
  });

  /** A file in the shell, and the button of the question that is open. */
  function farFile(): void {
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) =>
      command === "read_text_file" || command === "read_open_file" ? '{"name":"far"}' : other(command, args, options)
    );
    vi.mocked(open).mockResolvedValue("/drive/cases/far.yaml");
  }
  const question = (label: string): Promise<HTMLButtonElement> =>
    soon(() => {
      const button = [...document.querySelectorAll<HTMLButtonElement>("dialog button")].find((item) => item.textContent === label);
      if (!button) throw new Error(`no button ${label}`);
      return button;
    });

  it("asks about unsaved changes before a folder is allowed for another file", async () => {
    minor = 4;
    refusedFolder = "/drive/cases";
    farFile();
    await bootShell();
    const name = document.querySelector<HTMLInputElement>("[data-shell-name-input]")!;
    name.value = "mine";
    name.dispatchEvent(new Event("input"));
    press("[data-open-document]");
    await question("Discard changes");
    press("dialog button");
    await wait(30);
    expect(getDocumentSnapshot().authored).toMatchObject({ name: "mine" });
    expect(mockInvoke.mock.calls.some(([command]) => command === "add_readable_folder")).toBe(false);
  });

  it("opens a case whose input is out of reach, so that its path can be corrected, and saves it", async () => {
    minor = 4;
    refusedInput = "/cluster/meshes";
    farFile();
    vi.mocked(save).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await question("Allow this folder");
    press("dialog button");
    expect(getDocumentSnapshot().authored).toEqual({ name: "far" });
    document.querySelector<HTMLButtonElement>("#btn-save")!.click();
    await soon(() => expect(renderSources).toEqual([null]));
  });

  it("saves to the open file without a dialog, and asks once before comments are lost", async () => {
    let file = '{"name":"a"} # my notes';
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command === "read_text_file" || command === "read_open_file") return file;
      if (command === "write_text_file") {
        file = (args as { contents: string }).contents;
        return undefined;
      }
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    parsesComments = true;
    press("[data-open-document]");
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "a" }));
    press("#btn-save");
    await question("Save without comments");
    press("dialog button");
    await wait(20);
    expect(file).toContain("# my notes");
    press("#btn-save");
    (await question("Save without comments")).click();
    await soon(() => expect(file).toBe('{"name":"a"}'));
    press("#btn-save");
    await wait(40);
    expect(document.querySelector("dialog")).toBeNull();
    expect(save).not.toHaveBeenCalled();
  });

  it("saves nothing when another file was opened during the question about comments", async () => {
    const files: Record<string, string> = { "/cases/a.yaml": '{"name":"a"} # notes', "/cases/b.yaml": '{"name":"b"}' };
    const before = { ...files };
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      const { path, contents } = (args ?? {}) as { path: string; contents: string };
      if (command === "read_text_file" || command === "read_open_file") return files[path];
      if (command === "write_text_file") return void (files[path] = contents);
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    parsesComments = true;
    press("[data-open-document]");
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "a" }));
    press("#btn-save");
    const agree = await question("Save without comments");
    vi.mocked(open).mockResolvedValue("/cases/b.yaml");
    press("[data-open-document]");
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "b" }));
    agree.click();
    await wait(60);
    expect(files).toEqual(before);
  });

  it("lets an agent change the open case only after a yes, and shows what the file has then", async () => {
    minor = 4;
    let file = '{"name":"a"}';
    const calls: string[] = [];
    let tell: (news: Record<string, unknown>) => void = () => undefined;
    vi.mocked(listen).mockImplementation(async (name, hear) => {
      if (name === "agent://event") tell = (news) => hear({ event: name, id: 1, payload: { conversation: "t", ...news } } as never);
      return () => undefined;
    });
    const other = mockInvoke.getMockImplementation()!;
    mockInvoke.mockImplementation(async (command, args, options) => {
      if (command.startsWith("agent_")) calls.push(command);
      if (command === "agent_list") return { agents: [{ id: "x", name: "Agent X", place: "Here", note: "", label: "", program: null }], hint: "" };
      if (command === "agent_start") return { id: "t", notice: "" };
      if (command === "agent_send" && (args as { shown: string }).shown !== file) throw new Error("The case was changed outside Studio.");
      if (command === "agent_answer") return true;
      if (command === "agent_text_before") return '{"name":"a"}';
      if (command === "read_text_file" || command === "read_open_file") return file;
      if (command === "write_text_file") {
        const { contents, expected } = args as { contents: string; expected?: string };
        if (expected !== undefined && expected !== file) throw new Error("The file was changed outside Studio.");
        file = contents;
        return undefined;
      }
      return other(command, args, options);
    });
    vi.mocked(open).mockResolvedValue("/cases/a.yaml");
    await bootShell();
    press("[data-open-document]");
    await soon(() => expect(getDocumentSnapshot().authored).toEqual({ name: "a" }));
    press("#btn-agent");
    await soon(() => press("[data-agent-action=use-x]"));
    await soon(() => expect(calls).toContain("agent_start"));
    await wait(20);
    document.querySelector<HTMLTextAreaElement>("#nw-agent-text")!.value = "go";
    press("[data-agent-action=send]");
    await soon(() => expect(calls).toContain("agent_send"));
    const locked = (): boolean => document.querySelector("[data-shell-step]")!.hasAttribute("inert");
    expect(locked()).toBe(true);
    expect(document.querySelector<HTMLButtonElement>("#btn-run")!.disabled).toBe(true);
    // The menu still works while the agent does.
    await handleSaveAs();
    expect(save).not.toHaveBeenCalled();
    const patch = { patch: [{ op: "replace", path: "/name", value: "b" }] };
    tell({ event: "card", id: "c", turn: 1, tool: "case_patch", file: "/cases/a.yaml", arguments: patch, preview: null, opens: [], text: file });
    await soon(() => expect(document.querySelector("[data-agent-card]")!.textContent).toContain("a → b"));
    // A new request takes no click at first.
    await wait(650);
    press("[data-agent-action=allow]");
    file = '{"name":"b"}';
    window.dispatchEvent(new Event("focus"));
    tell({ event: "card_closed", id: "c", how: "yes" });
    tell({ event: "outcome", id: "c", outcome: "written", files: [] });
    tell({ event: "turn_ended", turn: 1, end: "finished" });
    tell({ event: "ready" });
    await soon(() => expect(locked()).toBe(false));
    expect(getDocumentSnapshot()).toMatchObject({ authored: { name: "b" }, dirty: false });
    expect(document.querySelector("[data-file-notice]")).toBeNull();
    await soon(() => expect(document.querySelector("#agent-panel")!.textContent).toContain("Studio checked the case: it can run."));
    press("[data-agent-action=undo]");
    await soon(() => expect(getDocumentSnapshot()).toMatchObject({ authored: { name: "a" }, dirty: false }));
    expect(file).toBe('{"name":"a"}');
    vi.mocked(open).mockResolvedValue("/cases/other.yaml");
    press("[data-open-document]");
    await soon(() => expect(calls).toContain("agent_close"));
  });
});
