/**
 * engine_registry and workflow_store: GET /api/apps projects to string app ids,
 * an empty inventory stays empty, and the reducer defaults no application id.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
}));

import { invoke } from "@tauri-apps/api/core";
import { _resetBackendCache, getBackend } from "../src/tauri.ts";
import {
  describeEngineSwitch,
  fetchEngines,
  isEngineLive,
} from "../src/workflows/engine_registry.ts";
import type { EngineInfo } from "../src/workflows/workflow_types.ts";
import {
  canEnterStep,
  canSelectWorkflow,
  createInitialState,
  isEngineLive as isStoreEngineLive,
  reduce,
} from "../src/workflows/workflow_store.ts";
import {
  _resetNegotiationForTest,
  CAPABILITY_SERVICE_NAME,
} from "../src/platform/capability_client.ts";

const mockInvoke = vi.mocked(invoke);
const FIXED_BACKEND = { port: 45678, token: "engine-registry-token" };

const HEALTH = {
  status: "ok",
  service: CAPABILITY_SERVICE_NAME,
  protocol_version: { major: 1, minor: 0, patch: 0 },
};
const SYSTEM = {
  service: CAPABILITY_SERVICE_NAME,
  service_version: "0.1.0",
  protocol_version: { major: 1, minor: 0, patch: 0 },
  auth_header: "X-Auth-Token",
  openapi_path: "/api/openapi.json",
};

async function primeBackend(): Promise<void> {
  _resetBackendCache();
  mockInvoke.mockResolvedValue(FIXED_BACKEND);
  await getBackend();
}

const ENGINE_ROWS: EngineInfo[] = [
  { app: "tifem", status: "live", label: "TiFEM" },
  { app: "tifft", status: "planned", label: "TiFFT" },
  { app: "tipf", status: "planned", label: "TiPF" },
];

const APPS_RESPONSE = {
  apps: [
    { app_id: "tifem", status: "ready", manifest: { title: "TiFEM" } },
    { app_id: "tifft", status: "broken", manifest: { title: "TiFFT" } },
    { app_id: "tipf", status: "broken", manifest: { title: "TiPF" } },
  ],
};

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

describe("engine_registry + workflow_store", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    _resetNegotiationForTest();
    await primeBackend();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("engine switch lists protocol apps; unavailable rows are disabled with coming-soon", async () => {
    const mockFetch = vi.fn(async (url: string) => {
      const path = new URL(url).pathname;
      if (path === "/api/healthz") return json(HEALTH);
      if (path === "/api/system") return json(SYSTEM);
      if (path === "/api/apps") return json(APPS_RESPONSE);
      throw new Error(`unexpected ${path}`);
    });
    vi.stubGlobal("fetch", mockFetch);

    const { negotiateCapabilityProtocol } = await import("../src/platform/capability_client.ts");
    await negotiateCapabilityProtocol();
    const engines = await fetchEngines();

    expect(engines).toHaveLength(3);
    const switchEntries = describeEngineSwitch(engines);
    const byApp = Object.fromEntries(switchEntries.map((e) => [e.app, e]));

    expect(byApp.tifem.enabled).toBe(true);
    expect(byApp.tifem.reason).toBeNull();
    expect(byApp.tifft.enabled).toBe(false);
    expect(byApp.tifft.reason).toBe("coming soon");
    expect(byApp.tipf.enabled).toBe(false);

    expect(isEngineLive(engines[0])).toBe(true);
    expect(isEngineLive(engines[1])).toBe(false);
  });

  it("empty protocol inventory stays empty and does not invent an application", async () => {
    const mockFetch = vi.fn(async (url: string) => {
      const path = new URL(url).pathname;
      if (path === "/api/healthz") return json(HEALTH);
      if (path === "/api/system") return json(SYSTEM);
      if (path === "/api/apps") return json({ apps: [] });
      throw new Error(`unexpected ${path}`);
    });
    vi.stubGlobal("fetch", mockFetch);
    const { negotiateCapabilityProtocol } = await import("../src/platform/capability_client.ts");
    await negotiateCapabilityProtocol();

    const engines = await fetchEngines();
    expect(engines).toEqual([]);
    expect(describeEngineSwitch(engines)).toEqual([]);

    const state = createInitialState(engines);
    expect(state.appId).toBeNull();
    expect(isStoreEngineLive(state)).toBe(false);
  });

  it("store transitions engine/workflow/step correctly (dependency-free reducer)", () => {
    let state = createInitialState();
    expect(state.appId).toBeNull();
    state = reduce(state, { type: "SET_ENGINES", engines: ENGINE_ROWS });

    expect(state.appId).toBe("tifem");
    expect(isStoreEngineLive(state)).toBe(true);
    expect(canSelectWorkflow(state)).toBe(true);

    state = reduce(state, { type: "SELECT_WORKFLOW", workflowId: "elastic_mechanics" });
    expect(state.workflowId).toBe("elastic_mechanics");
    expect(state.currentStep).toBe("mesh");
    expect(state.dirty).toBe(true);

    state = reduce(state, { type: "SET_STEP", step: "physics" });
    expect(state.currentStep).toBe("physics");

    const noWorkflowState = { ...state, workflowId: null };
    const rejected = reduce(noWorkflowState, { type: "SET_STEP", step: "solver" });
    expect(rejected).toBe(noWorkflowState);
    const backToChoose = reduce(noWorkflowState, { type: "SET_STEP", step: "choose" });
    expect(backToChoose.currentStep).toBe("choose");

    state = reduce(state, { type: "SET_EXPERT_MODE", expertMode: true });
    expect(state.expertMode).toBe(true);

    state = reduce(state, { type: "SELECT_ENGINE", appId: "tifem" });
    expect(state.workflowId).toBe("elastic_mechanics");
    expect(state.currentStep).toBe("physics");
  });

  it("selecting a planned engine yields empty-state, not an error", () => {
    let state = createInitialState();
    state = reduce(state, { type: "SET_ENGINES", engines: ENGINE_ROWS });
    state = reduce(state, { type: "SELECT_WORKFLOW", workflowId: "elastic_mechanics" });
    expect(state.workflowId).toBe("elastic_mechanics");

    expect(() => {
      state = reduce(state, { type: "SELECT_ENGINE", appId: "tifft" });
    }).not.toThrow();

    expect(state.appId).toBe("tifft");
    expect(state.workflowId).toBeNull();
    expect(state.currentStep).toBe("choose");
    expect(state.formState).toEqual({});
    expect(state.mesh).toBeNull();
    expect(state.workflows).toBeNull();
    expect(isStoreEngineLive(state)).toBe(false);
    expect(canSelectWorkflow(state)).toBe(false);
    expect(canEnterStep(state, "choose")).toBe(true);
    expect(canEnterStep(state, "mesh")).toBe(false);

    const before = state;
    state = reduce(state, { type: "SELECT_WORKFLOW", workflowId: "anything" });
    expect(state).toBe(before);
    expect(state.workflowId).toBeNull();

    state = reduce(state, { type: "SET_STEP", step: "mesh" });
    expect(state.currentStep).toBe("choose");
  });
});
