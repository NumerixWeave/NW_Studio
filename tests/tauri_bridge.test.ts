/**
 * Unit tests for src/tauri.ts with invoke, the dialog plugin and fetch mocked.
 */

import { describe, it, expect, vi, beforeEach } from "vitest";

// Module mocks must be declared before the module under test is imported.

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn(),
}));

// main.ts subscribes to IPC events through `listen`; mock it to count calls.
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import {
  api,
  openMeshDialog,
  getBackend,
  getBackendReady,
  _resetBackendCache,
  ApiRequestError,
} from "../src/tauri.ts";
import { wireOnce, _resetWiredForTest } from "../src/main.ts";

const mockInvoke = vi.mocked(invoke);
const mockOpen = vi.mocked(open);
const mockListen = vi.mocked(listen);

const FIXED_BACKEND = { port: 54321, token: "test-token-abc" };

/** Prime the module-level backend cache with the fixed backend info. */
async function primeBackend(): Promise<void> {
  _resetBackendCache();
  mockInvoke.mockResolvedValueOnce(FIXED_BACKEND);
  await getBackend();
}

describe("api_token_header", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await primeBackend();
  });

  it("sends X-Auth-Token header and hits the correct URL", async () => {
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    vi.stubGlobal("fetch", mockFetch);

    await api<{ ok: boolean }>("/api/apps/mockapp/manifest");

    expect(mockFetch).toHaveBeenCalledOnce();
    const [calledUrl, calledInit] = mockFetch.mock.calls[0] as [
      string,
      RequestInit,
    ];

    expect(calledUrl).toBe(`http://127.0.0.1:${FIXED_BACKEND.port}/api/apps/mockapp/manifest`);

    const headers = calledInit.headers as Record<string, string>;
    expect(headers["X-Auth-Token"]).toBe(FIXED_BACKEND.token);

    vi.unstubAllGlobals();
  });
});

describe("api_throws_on_error", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await primeBackend();
  });

  it("throws ApiRequestError with parsed body on 401", async () => {
    const errorBody = { detail: "Unauthorized", code: 401 };
    // mockResolvedValue (not Once) so both awaits get the same response.
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify(errorBody), {
        status: 401,
        statusText: "Unauthorized",
        headers: { "Content-Type": "application/json" },
      })
    );
    vi.stubGlobal("fetch", mockFetch);

    let caughtError: unknown;
    try {
      await api("/api/apps/mockapp/manifest");
    } catch (err) {
      caughtError = err;
    }

    expect(caughtError).toBeInstanceOf(ApiRequestError);
    if (caughtError instanceof ApiRequestError) {
      expect(caughtError.status).toBe(401);
      expect(caughtError.body).toEqual(errorBody);
    }

    vi.unstubAllGlobals();
  });
});

describe("openMeshDialog_filters", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("calls plugin-dialog open with .inp/.msh/.vtu filter list", async () => {
    mockOpen.mockResolvedValue(null);

    const result = await openMeshDialog();

    expect(mockOpen).toHaveBeenCalledOnce();
    const callArgs = mockOpen.mock.calls[0][0] as {
      multiple: boolean;
      filters: { name: string; extensions: string[] }[];
    };

    expect(callArgs.multiple).toBe(false);
    expect(callArgs.filters).toHaveLength(1);
    expect(callArgs.filters[0].name).toBe("Mesh");
    expect(callArgs.filters[0].extensions).toEqual(
      expect.arrayContaining(["inp", "msh", "vtu"])
    );
    expect(callArgs.filters[0].extensions).toHaveLength(3);

    expect(result).toBeNull();
  });
});

describe("getBackendReady_rethrows_non_sidecar_errors", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetBackendCache();
  });

  it("re-throws a non-'sidecar not ready' error immediately (does not loop)", async () => {
    const poisonError = new Error("state poisoned: lock was acquired");
    mockInvoke.mockRejectedValueOnce(poisonError);

    let caughtError: unknown;
    try {
      await getBackendReady({ intervalMs: 10, maxAttempts: 5 });
    } catch (err) {
      caughtError = err;
    }

    // The mock holds one rejection, so a retry would resolve or throw a
    // different "not ready after N attempts" message.
    expect(caughtError).toBe(poisonError);
    expect(mockInvoke).toHaveBeenCalledTimes(1);
  });

  it("keeps polling when the rejection is the 'sidecar not ready' signal", async () => {
    const notReadyError = new Error("sidecar not ready");
    mockInvoke
      .mockRejectedValueOnce(notReadyError)
      .mockRejectedValueOnce(notReadyError)
      .mockResolvedValueOnce(FIXED_BACKEND);

    const result = await getBackendReady({ intervalMs: 0 });

    expect(result).toEqual(FIXED_BACKEND);
    expect(mockInvoke).toHaveBeenCalledTimes(3);
  });
});

describe("api_auth_header_not_clobberable", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    await primeBackend();
  });

  it("keeps the correct X-Auth-Token even when the caller passes a conflicting header", async () => {
    const mockFetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      })
    );
    vi.stubGlobal("fetch", mockFetch);

    await api<{ ok: boolean }>("/api/apps/mockapp/manifest", undefined, {
      headers: { "X-Auth-Token": "attacker-token" },
    });

    expect(mockFetch).toHaveBeenCalledOnce();
    const [, calledInit] = mockFetch.mock.calls[0] as [string, RequestInit];
    const headers = calledInit.headers as Record<string, string>;

    expect(headers["X-Auth-Token"]).toBe(FIXED_BACKEND.token);
    expect(headers["X-Auth-Token"]).not.toBe("attacker-token");

    vi.unstubAllGlobals();
  });
});

// boot() reruns on Retry; a second wireOnce() must not stack IPC listeners.

describe("wireOnce_is_idempotent", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
  });

  it("registers IPC listeners on the first call and not on subsequent calls", async () => {
    await wireOnce();
    const afterFirst = mockListen.mock.calls.length;
    // The shell wires the 6 documented events (workspace x3 + sidecar + 2 menu).
    expect(afterFirst).toBeGreaterThan(0);

    await wireOnce();
    expect(mockListen.mock.calls.length).toBe(afterFirst);
  });
});
