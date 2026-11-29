/**
 * Open/Save uses protocol recognize/parse/evaluate/render, not yaml overlay.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  openYamlDialog,
  saveYamlDialog,
  getBackend,
  _resetBackendCache,
} from "../src/tauri.ts";
import {
  handleOpenDocument,
  handleSaveAs,
  getDocumentSnapshot,
  _resetWiredForTest,
} from "../src/main.ts";
import {
  _resetNegotiationForTest,
  CAPABILITY_SERVICE_NAME,
  negotiateCapabilityProtocol,
} from "../src/platform/capability_client.ts";

const mockInvoke = vi.mocked(invoke);
const mockOpen = vi.mocked(open);
const mockSave = vi.mocked(save);

const FIXED_BACKEND = { port: 54321, token: "tok" };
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

const AUTHORED = { name: "opened-demo", physics: { type: "elastic" } };
const RENDERED_TEXT = "name: from-provider\n";

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "Content-Type": "application/json" },
  });
}

describe("YAML dialog wrappers", () => {
  beforeEach(() => vi.clearAllMocks());

  it("openYamlDialog filters on .yaml/.yml", async () => {
    mockOpen.mockResolvedValue(null);
    await openYamlDialog();
    const args = mockOpen.mock.calls[0][0] as {
      filters: { name: string; extensions: string[] }[];
    };
    expect(args.filters[0].extensions).toEqual(["yaml", "yml"]);
  });

  it("saveYamlDialog passes defaultPath and .yaml/.yml filter", async () => {
    mockSave.mockResolvedValue(null);
    await saveYamlDialog("demo.yaml");
    const args = mockSave.mock.calls[0][0] as {
      defaultPath: string;
      filters: { name: string; extensions: string[] }[];
    };
    expect(args.defaultPath).toBe("demo.yaml");
    expect(args.filters[0].extensions).toEqual(["yaml", "yml"]);
  });
});

describe("handleOpenDocument / handleSaveAs", () => {
  let written: { path: string; contents: string } | null = null;

  beforeEach(async () => {
    vi.clearAllMocks();
    written = null;
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    document.body.innerHTML = `<span id="header-status"></span><span id="footer-status"></span>`;
    mockInvoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "get_backend") return FIXED_BACKEND;
      if (cmd === "read_text_file") return "name: opened-demo\n";
      if (cmd === "write_text_file") {
        written = { path: String(args?.path), contents: String(args?.contents) };
        return undefined;
      }
      return undefined;
    });
    await getBackend();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function stubProtocolFetch(): ReturnType<typeof vi.fn> {
    const mockFetch = vi.fn(async (url: string, init?: RequestInit) => {
      const path = new URL(url).pathname;
      if (path === "/api/healthz") return json(HEALTH);
      if (path === "/api/system") return json(SYSTEM);
      if (path === "/api/documents/recognize") {
        return json({
          ambiguity_threshold: 0.15,
          candidates: [
            {
              app_id: "mockapp",
              provider_id: "mockapp-provider",
              score: 0.9,
              confidence: "high",
              reasons: ["fixture"],
              schema_id: "mock.schema",
              schema_version: { major: 1, minor: 0, patch: 0 },
            },
          ],
        });
      }
      if (path === "/api/apps/mockapp/documents/parse") {
        const request = JSON.parse(String(init?.body)) as {
          source: { path: string };
        };
        return json({
          ok: true,
          diagnostics: [],
          document: {
            app_id: "mockapp",
            schema_id: "mock.schema",
            schema_version: { major: 1, minor: 0, patch: 0 },
            authored: AUTHORED,
            normalized: AUTHORED,
            provider_revision: "rev-1",
            source: { format: "yaml", path: request.source.path, byte_length: 1, sha256: "" },
          },
        });
      }
      if (path === "/api/apps/mockapp/documents/evaluate") {
        return json({
          valid: true,
          diagnostics: [],
          suggested_fixes: [],
          ui_state: [],
          document: {
            app_id: "mockapp",
            schema_id: "mock.schema",
            schema_version: { major: 1, minor: 0, patch: 0 },
            authored: { name: "should-not-win" },
            normalized: AUTHORED,
            provider_revision: "rev-1",
            source: null,
          },
        });
      }
      if (path === "/api/apps/mockapp/documents/render") {
        return json({
          format: "yaml",
          lossless: true,
          profile: "canonical",
          provider_revision: "rev-1",
          text: RENDERED_TEXT,
          warnings: [],
        });
      }
      throw new Error(`unexpected fetch to ${path}`);
    });
    vi.stubGlobal("fetch", mockFetch);
    return mockFetch;
  }

  it("loads via recognize/parse/evaluate and keeps authored", async () => {
    mockOpen.mockResolvedValue("/tmp/config.yaml");
    const mockFetch = stubProtocolFetch();
    await negotiateCapabilityProtocol();

    await handleOpenDocument();

    const paths = mockFetch.mock.calls.map(([url]) => new URL(String(url)).pathname);
    expect(paths).toContain("/api/documents/recognize");
    expect(paths).toContain("/api/apps/mockapp/documents/parse");
    expect(paths).toContain("/api/apps/mockapp/documents/evaluate");
    expect(paths.some((path) => path.includes("/api/yaml"))).toBe(false);
    expect(getDocumentSnapshot().authored).toEqual(AUTHORED);
    expect(getDocumentSnapshot().appId).toBe("mockapp");
    expect(getDocumentSnapshot().sourcePath).toBe("/tmp/config.yaml");
    expect(getDocumentSnapshot().source?.path).toBe("config.yaml");
  });

  it("does nothing when the user cancels the dialog", async () => {
    mockOpen.mockResolvedValue(null);
    const mockFetch = stubProtocolFetch();
    await negotiateCapabilityProtocol();
    mockFetch.mockClear();

    await handleOpenDocument();

    expect(mockFetch).not.toHaveBeenCalled();
  });

  it("saves by writing RenderResult.text from provider render", async () => {
    mockOpen.mockResolvedValue("/tmp/config.yaml");
    mockSave.mockResolvedValue("/tmp/out.yaml");
    const mockFetch = stubProtocolFetch();
    await negotiateCapabilityProtocol();
    await handleOpenDocument();
    mockFetch.mockClear();

    await handleSaveAs();

    const paths = mockFetch.mock.calls.map(([url]) => new URL(String(url)).pathname);
    expect(paths).toEqual(["/api/apps/mockapp/documents/render"]);
    expect(written?.path).toBe("/tmp/out.yaml");
    expect(written?.contents).toBe(RENDERED_TEXT);
    expect(getDocumentSnapshot().rendered).toBe(RENDERED_TEXT);
    expect(getDocumentSnapshot().dirty).toBe(false);
  });
});
