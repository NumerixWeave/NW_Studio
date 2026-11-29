/**
 * boot() pulls workspace state through ensure_workspace_ready and shows the
 * picker or banner itself, without waiting for a workspace://* push event.
 */

import { describe, it, expect, vi, beforeEach } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { invoke } from "@tauri-apps/api/core";
import { boot, _resetWiredForTest } from "../src/main.ts";
import { _resetBackendCache } from "../src/tauri.ts";
import { _resetNegotiationForTest } from "../src/platform/capability_client.ts";

const mockInvoke = vi.mocked(invoke);

const APP_SHELL = `
  <div id="app-banner" data-visible="false" data-kind="info">
    <span id="banner-message"></span>
    <button id="btn-banner-action"></button>
    <button id="btn-banner-dismiss"></button>
  </div>
  <span id="header-status"></span>
  <span id="footer-status"></span>
`;

describe("boot pulls workspace state", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    document.body.innerHTML = APP_SHELL;
  });

  it("shows the Locate… picker when state is needs_picker — no event needed", async () => {
    mockInvoke.mockResolvedValue("needs_picker");

    await boot();

    const banner = document.getElementById("app-banner")!;
    const msg = document.getElementById("banner-message")!;
    const action = document.getElementById("btn-banner-action")!;

    expect(banner.dataset["visible"]).toBe("true");
    expect(msg.textContent?.toLowerCase()).toContain("locate your checkout");
    expect(action.textContent).toBe("Locate…");

    expect(mockInvoke).toHaveBeenCalledWith("ensure_workspace_ready");
    expect(mockInvoke).not.toHaveBeenCalledWith("get_backend");
  });
});
