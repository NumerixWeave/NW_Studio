/**
 * Mock-HTTP capability client: protocol negotiation before provider routes
 * or app selection. No NumerixWeave checkout is required.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { invoke } from "@tauri-apps/api/core";
import { boot, _resetWiredForTest } from "../../src/main.ts";
import {
  _resetNegotiationForTest,
  capabilityRequest,
  CAPABILITY_SERVICE_NAME,
  createCapabilityTransport,
  HEALTHZ_PATH,
  isCompatibleMinor,
  isIncompatibleMajor,
  negotiateCapabilityProtocol,
  ProtocolNegotiationError,
  protocolRangeContains,
  REQUIRED_PROTOCOL,
  SYSTEM_PATH,
  type CapabilityTransport,
  type HealthResponse,
  type SemanticVersion,
  type SystemMetadataResponse,
} from "../../src/platform/capability_client.ts";
import { _resetBackendCache } from "../../src/tauri.ts";

const mockInvoke = vi.mocked(invoke);

const HEALTH_MINOR: HealthResponse = {
  status: "ok",
  service: CAPABILITY_SERVICE_NAME,
  protocol_version: { major: 1, minor: 4, patch: 0 },
};

const SYSTEM_MINOR: SystemMetadataResponse = {
  service: CAPABILITY_SERVICE_NAME,
  service_version: "0.1.0",
  protocol_version: { major: 1, minor: 4, patch: 0 },
  auth_header: "X-Auth-Token",
  openapi_path: "/api/openapi.json",
};

function recordingTransport(
  handlers: Record<string, unknown>
): { transport: CapabilityTransport; calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    transport: {
      async request<T>(path: string): Promise<T> {
        calls.push(path);
        if (!(path in handlers)) {
          throw new Error(`unexpected ${path}`);
        }
        return handlers[path] as T;
      },
    },
  };
}

describe("protocol compatibility predicates", () => {
  it("accepts a compatible minor and rejects an incompatible major", () => {
    const providedMinor: SemanticVersion = { major: 1, minor: 4, patch: 0 };
    const providedMajor: SemanticVersion = { major: 2, minor: 0, patch: 0 };

    expect(isCompatibleMinor(providedMinor, REQUIRED_PROTOCOL)).toBe(true);
    expect(isIncompatibleMajor(providedMinor, REQUIRED_PROTOCOL)).toBe(false);
    expect(protocolRangeContains(providedMinor)).toBe(true);

    expect(isCompatibleMinor(providedMajor, REQUIRED_PROTOCOL)).toBe(false);
    expect(isIncompatibleMajor(providedMajor, REQUIRED_PROTOCOL)).toBe(true);
    expect(protocolRangeContains(providedMajor)).toBe(false);
  });
});

describe("negotiateCapabilityProtocol", () => {
  beforeEach(() => {
    _resetNegotiationForTest();
  });

  it("accepts a compatible minor after healthz + system and never calls overlay routes", async () => {
    const { transport, calls } = recordingTransport({
      [HEALTHZ_PATH]: HEALTH_MINOR,
      [SYSTEM_PATH]: SYSTEM_MINOR,
    });

    const result = await negotiateCapabilityProtocol(transport);

    expect(result.protocol).toMatchObject({ major: 1, minor: 4, patch: 0 });
    expect(calls).toEqual([HEALTHZ_PATH, SYSTEM_PATH]);
    expect(calls).not.toContain("/api/apps/mockapp/manifest");
    expect(calls).not.toContain("/api/apps");
  });

  it("fails an incompatible major on healthz before system, spec, or app selection", async () => {
    const { transport, calls } = recordingTransport({
      [HEALTHZ_PATH]: {
        status: "ok",
        service: CAPABILITY_SERVICE_NAME,
        protocol_version: { major: 2, minor: 0, patch: 0 },
      },
      [SYSTEM_PATH]: SYSTEM_MINOR,
      "/api/apps/mockapp/manifest": { app_id: "mockapp" },
      "/api/apps": { apps: [] },
    });

    await expect(negotiateCapabilityProtocol(transport)).rejects.toBeInstanceOf(
      ProtocolNegotiationError
    );
    expect(calls).toEqual([HEALTHZ_PATH]);
    expect(calls).not.toContain(SYSTEM_PATH);
    expect(calls).not.toContain("/api/apps/mockapp/manifest");
    expect(calls).not.toContain("/api/apps");
  });

  it("refuses overlay requests until negotiation succeeds", async () => {
    await expect(capabilityRequest("/api/apps/mockapp/manifest")).rejects.toBeInstanceOf(
      ProtocolNegotiationError
    );
  });
});

describe("authenticated default transport", () => {
  const backend = { port: 54321, token: "test-token-abc" };

  beforeEach(async () => {
    vi.clearAllMocks();
    _resetBackendCache();
    _resetNegotiationForTest();
    mockInvoke.mockResolvedValue(backend);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("sends X-Auth-Token on healthz and system using the sidecar cache", async () => {
    const mockFetch = vi.fn(async (url: string) => {
      const path = new URL(url).pathname;
      const body = path === HEALTHZ_PATH ? HEALTH_MINOR : SYSTEM_MINOR;
      return new Response(JSON.stringify(body), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    });
    vi.stubGlobal("fetch", mockFetch);

    await negotiateCapabilityProtocol(createCapabilityTransport());

    expect(mockFetch).toHaveBeenCalledTimes(2);
    const paths = mockFetch.mock.calls.map(([url]) => new URL(String(url)).pathname);
    expect(paths).toEqual([HEALTHZ_PATH, SYSTEM_PATH]);
    for (const [, init] of mockFetch.mock.calls as [string, RequestInit][]) {
      const headers = init.headers as Record<string, string>;
      expect(headers["X-Auth-Token"]).toBe(backend.token);
    }
  });
});

const APP_SHELL = `
  <div id="app-banner" data-visible="false" data-kind="info">
    <span id="banner-message"></span>
    <button id="btn-banner-action"></button>
    <button id="btn-banner-dismiss"></button>
  </div>
  <span id="header-status"></span>
  <span id="footer-status"></span>
  <div id="app-body"></div>
`;

describe("boot negotiation gate", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    document.body.innerHTML = APP_SHELL;
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === "ensure_workspace_ready") return "ready";
      if (cmd === "get_backend") return { port: 1234, token: "tok" };
      if (cmd === "list_runs") return { runs: [], problem: null };
      return undefined;
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("does not fetch provider routes when the protocol major is incompatible", async () => {
    const mockFetch = vi.fn(async (url: string) => {
      const path = new URL(url).pathname;
      if (path === HEALTHZ_PATH) {
        return new Response(
          JSON.stringify({
            status: "ok",
            service: CAPABILITY_SERVICE_NAME,
            protocol_version: { major: 2, minor: 0, patch: 0 },
          }),
          { status: 200, headers: { "Content-Type": "application/json" } }
        );
      }
      throw new Error(`unexpected fetch to ${path}`);
    });
    vi.stubGlobal("fetch", mockFetch);

    await boot();

    const paths = mockFetch.mock.calls.map(([url]) => new URL(String(url)).pathname);
    expect(paths).toEqual([HEALTHZ_PATH]);
    expect(paths).not.toContain("/api/apps/mockapp/manifest");
    expect(paths).not.toContain("/api/apps");
    const message = document.querySelector("[data-boot-state]")!.textContent ?? "";
    expect(message.toLowerCase()).toContain("protocol is incompatible");
    expect(message).not.toContain("TiFEM");
    expect(document.querySelector<HTMLButtonElement>("[data-locate]")!.disabled).toBe(false);
  });
});
