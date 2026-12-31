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
import { open } from "@tauri-apps/plugin-dialog";
import { boot, _resetWiredForTest } from "../src/main.ts";
import { _resetBackendCache, getBackend, restartBackend } from "../src/tauri.ts";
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
  <div id="app-body"><section data-boot-state></section></div>
`;

describe("boot pulls workspace state", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    _resetBackendCache();
    _resetNegotiationForTest();
    document.body.innerHTML = APP_SHELL;
  });

  const RUNS = { runs: [{ run_id: "r1", name: "plate", started_ms: 1, frozen: false, record: null }], problem: null };
  const DETAILS = { folder: "/r/r1", shown: "/r/r1", config: "/r/r1/config.yaml", has_setup: true, viewable: null, has_results: true, has_log: false };
  /** The shell without a service: `state` is what it says about the workspace. */
  const shellWith = (state: string, other: (command: string) => unknown = () => ""): void => {
    mockInvoke.mockImplementation(async (command) => {
      if (command === "ensure_workspace_ready") return state;
      if (command === "list_runs") return RUNS;
      if (command === "run_details") return DETAILS;
      return other(command);
    });
  };
  const notice = (): HTMLElement => document.querySelector<HTMLElement>("[data-boot-state]")!;

  it.each([
    ["needs_picker", "locate your checkout"],
    ["missing_python", ".venv"],
  ])("shows the runs and how to add NumerixWeave when the state is %s", async (state, words) => {
    shellWith(state);
    await boot();
    await settle();

    expect(notice().textContent).toContain("NumerixWeave is not set up");
    expect(notice().textContent).toContain(words);
    expect(notice().textContent).toContain("look at the runs");
    expect(document.querySelector("[data-run-id=r1]")!.textContent).toContain("plate");
    expect(document.querySelector("[data-run-action=results]")!.textContent).toBe("Show the results");
    // Its setup needs the forms, and nothing is wrong that a red line would have to say.
    expect(document.querySelector("[data-run-action=setup]")).toBeNull();
    expect(banner().dataset["visible"]).toBe("false");
    expect(document.body.dataset).toHaveProperty("resultsOnly");
    expect(mockInvoke).not.toHaveBeenCalledWith("get_backend");
  });

  it("keeps the open results when the notice comes a second time", async () => {
    shellWith("needs_picker", (command) => (command === "view_open" ? new Promise(() => undefined) : ""));
    await boot();
    await settle();
    document.querySelector<HTMLButtonElement>("[data-run-action=results]")!.click();
    await settle();
    const open = document.querySelector(".nw-results")!;
    expect(open).not.toBeNull();
    await boot();
    await settle();
    expect(document.querySelector(".nw-results")).toBe(open);
  });

  const banner = (): HTMLElement => document.getElementById("app-banner")!;
  const calls = (): string[] => mockInvoke.mock.calls.map(([command]) => command);
  const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));
  const locate = async (folder: string | null): Promise<void> => {
    vi.mocked(open).mockResolvedValue(folder);
    document.querySelector<HTMLButtonElement>("[data-locate]")!.click();
    await settle();
    await settle();
  };

  it("keeps asking when the folder dialog is cancelled, from the same button", async () => {
    shellWith("needs_picker");
    await boot();
    await locate(null);
    vi.mocked(open).mockClear();
    await locate(null);
    expect(open).toHaveBeenCalledOnce();
  });

  it("starts the service with the chosen folder before it waits for it", async () => {
    shellWith("needs_picker", (command) => {
      if (command === "get_backend") throw new Error("sidecar not ready");
      return "";
    });
    await boot();
    mockInvoke.mockClear();
    await locate("/nw");
    const starting = ["select_workspace", "restart_backend", "get_backend"];
    expect(calls().filter((command) => starting.includes(command)).slice(0, 3)).toEqual(starting);
    // The service did not start; an event says why, and nothing waits for it for ever.
    expect(calls()).not.toContain("ensure_workspace_ready");
  });

  it("starts one service at a time, and takes no other folder meanwhile", async () => {
    let started: () => void = () => undefined;
    shellWith("needs_picker", (command) => {
      if (command === "restart_backend") return new Promise<void>((resolve) => (started = resolve));
      if (command === "get_backend") throw new Error("sidecar not ready");
      return "";
    });
    await boot();
    await locate("/nw");
    expect(notice().textContent).toContain("Starting NumerixWeave");
    vi.mocked(open).mockClear();
    await locate("/nw");
    expect(open).not.toHaveBeenCalled();
    expect(calls().filter((command) => command === "restart_backend")).toHaveLength(1);
    started();
    await settle();
  });

  it("asks why there is no service, when the event came before the window listened", async () => {
    shellWith("ready", (command) => {
      if (command === "get_backend") throw new Error("sidecar not ready");
      return command === "launch_failure" ? { event: "sidecar://service-not-installed", message: "No module" } : "";
    });
    await boot();
    await settle();
    expect(notice().textContent).toContain("not installed");
    expect(notice().textContent).toContain("No module");
    expect(document.querySelector("[data-run-id=r1]")).not.toBeNull();
    mockInvoke.mockClear();
    await new Promise((resolve) => setTimeout(resolve, 1100));
    expect(calls()).not.toContain("get_backend");
  });

  it("does not keep the address that was asked for before a restart", async () => {
    let answer: (backend: { port: number; token: string }) => void = () => undefined;
    let port = 2;
    shellWith("ready", (command) => {
      if (command !== "get_backend") return undefined;
      return port === 2 ? new Promise((resolve) => (answer = resolve)) : { port, token: "t" };
    });
    const early = getBackend();
    port = 3;
    await restartBackend();
    answer({ port: 2, token: "t" });
    await early;
    expect((await getBackend()).port).toBe(3);
  });

  it("asks again when the chosen folder is refused", async () => {
    shellWith("missing_python", () => {
      throw "No .venv/bin/python found in: /x";
    });
    await boot();
    await locate("/x");
    expect(notice().textContent).toContain("No .venv/bin/python found");
    expect(document.querySelector<HTMLButtonElement>("[data-locate]")!.disabled).toBe(false);
    expect(calls()).not.toContain("restart_backend");
  });
});
