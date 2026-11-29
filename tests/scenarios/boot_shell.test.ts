// Drives the real boot() against a mocked capability inventory and provider
// authoring profile: boot() replaces the pre-boot status with one assembled
// shell, and the curated surface (not the expert editor) is primary.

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
import { boot, _resetWiredForTest } from "../../src/main.ts";
import { _resetBackendCache } from "../../src/tauri.ts";
import { _resetNegotiationForTest } from "../../src/platform/capability_client.ts";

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

const HEALTH_JSON = JSON.stringify({
  status: "ok",
  service: "NumerixWeave capability service",
  protocol_version: { major: 1, minor: 0, patch: 0 },
});

const SYSTEM_JSON = JSON.stringify({
  service: "NumerixWeave capability service",
  service_version: "0.1.0",
  protocol_version: { major: 1, minor: 0, patch: 0 },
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

function stubbedFetch(url: string): Response {
  const u = new URL(url);
  switch (u.pathname) {
    case "/api/healthz":
      return jsonResponse(HEALTH_JSON);
    case "/api/system":
      return jsonResponse(SYSTEM_JSON);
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
    <footer id="app-footer"><span id="footer-status"></span></footer>
  </div>
`;

describe("boot() mounts the workflow shell", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    document.body.innerHTML = APP_SHELL;
    mockInvoke.mockImplementation(async (cmd: string) => {
      if (cmd === "ensure_workspace_ready") return "ready";
      if (cmd === "get_backend") return { port: 1234, token: "tok" };
      return undefined;
    });
    vi.stubGlobal("fetch", vi.fn(async (url: string) => stubbedFetch(url)));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("replaces the boot status with the assembled shell and one inspector", async () => {
    await boot();

    const shell = document.querySelector("[data-workflow-shell]");
    expect(shell).not.toBeNull();
    const appBody = document.getElementById("app-body")!;
    expect(appBody.contains(shell)).toBe(true);
    expect(appBody.getAttribute("aria-busy")).toBe("false");
    expect(appBody.querySelector(".app-boot-state")).toBeNull();
    expect(document.querySelector("[data-shell-stepper]")).not.toBeNull();

    // Exactly one flowtrace trigger and one YAML inspector panel.
    expect(document.getElementById("btn-show-flowtrace")).toBeNull();
    expect(document.getElementById("mount-yaml-content")).toBeNull();
    expect(document.querySelectorAll("[data-flowtrace-trigger]").length).toBe(1);
    expect(document.querySelectorAll("[data-inspector-panel='yaml']").length).toBe(1);
  });

  it("shows provider-driven authoring, NOT form_renderer, as the primary surface", async () => {
    await boot();

    // The expert editor is not mounted until expert mode is toggled.
    expect(document.querySelector("[data-expert-editor]")).toBeNull();
    const stepHost = document.querySelector("[data-shell-step]")!;
    expect(stepHost.querySelector("[data-authoring-page='geometry']")).not.toBeNull();
    expect(stepHost.querySelector("[data-authoring-field='/mesh/path']")).not.toBeNull();
    const mockFetch = vi.mocked(fetch);
    const paths = mockFetch.mock.calls.map(([url]) => new URL(String(url)).pathname);
    expect(paths).toContain("/api/apps");
    expect(paths).toContain("/api/apps/tifem/presentation");
    expect(paths).not.toContain("/api/spec");
    expect(paths).not.toContain("/api/workflows");
    expect(paths).not.toContain("/api/constraints");
    expect(paths.some((path) => path.includes("/api/yaml"))).toBe(false);
  });

  it("shows recovery UI when overlay inventory is empty instead of inventing an application", async () => {
    vi.stubGlobal("fetch", vi.fn(async (url: string) => {
      const u = new URL(url);
      if (u.pathname === "/api/apps") {
        return jsonResponse(JSON.stringify({ apps: [] }));
      }
      return stubbedFetch(url);
    }));

    await boot();

    const recovery = document.querySelector("[data-empty-inventory]");
    expect(recovery).not.toBeNull();
    expect(recovery?.textContent?.toLowerCase()).toContain("no applications");
    expect(recovery?.textContent?.toLowerCase()).not.toContain("tifem");
    expect(document.querySelector("[data-workflow-card]")).toBeNull();
  });
});
