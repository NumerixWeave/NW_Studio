import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import {
  createResultsController,
  describeUsage,
  formatBytes,
  installResults,
  sizeWarning,
  type FolderUsage,
  type ResultsInfo,
  type ResultsShell,
} from "../../src/platform/results_folder.ts";
import { createRunTab } from "../../src/workflows/inspector/run_tab.ts";
import { openSettingsDialog, type SettingsDialogOptions } from "../../src/workflows/settings_dialog.ts";

const INFO: ResultsInfo = {
  folder: "/data/runs",
  default_folder: "/default/nw-studio-results",
  warn_above_gb: 20,
  temporary: false,
  problem: "",
};
const USAGE: FolderUsage = { bytes: 25.3e9, files: 1200, oldest_modified_ms: Date.UTC(2026, 4, 3, 12), unreadable: 0 };

function shellOf(info: Partial<ResultsInfo> = {}, usage: Partial<FolderUsage> = {}) {
  return {
    info: vi.fn(async () => ({ ...INFO, ...info })),
    usage: vi.fn(async () => ({ ...USAGE, ...usage })),
    save: vi.fn(async () => undefined),
  } satisfies ResultsShell;
}

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 0));

async function dialogOf(shell: ReturnType<typeof shellOf>, options: Partial<SettingsDialogOptions> = {}) {
  const results = createResultsController(shell);
  const restartService = vi.fn(async () => undefined);
  openSettingsDialog({
    results,
    pickFolder: async () => "/mnt/big",
    showFolder: async () => undefined,
    isRunActive: () => false,
    restartService,
    ...options,
  });
  await settle();
  const find = <T extends HTMLElement>(selector: string): T => document.querySelector<T>(selector)!;
  return {
    results,
    restartService,
    find,
    text: () => find("[data-settings-dialog]")?.textContent ?? "",
    async click(action: string) {
      find<HTMLButtonElement>(`[data-settings-action='${action}']`).click();
      await settle();
    },
    limit(value: string) {
      const input = find<HTMLInputElement>("[data-results-limit]");
      input.value = value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    },
  };
}

afterEach(() => {
  installResults(null);
  document.body.replaceChildren();
});

describe("size of the results folder", () => {
  it("is written in decimal units", () => {
    expect([0, 999, 1500, 999_600, 25.3e9, 1.2e15].map(formatBytes)).toEqual([
      "0 bytes", "999 bytes", "1.5 kB", "1.0 MB", "25.3 GB", "1200 TB",
    ]);
  });

  it("warns only above the limit, with size and oldest file", async () => {
    const warning = async (info: Partial<ResultsInfo>, usage: Partial<FolderUsage> = {}) => {
      const controller = createResultsController(shellOf(info, usage));
      await controller.refresh();
      return sizeWarning(controller.getState());
    };
    const text = await warning({});
    expect(text).toContain("25.3 GB");
    expect(text).toContain("3 May 2026");
    expect(text).toContain("20 GB");
    expect(await warning({ warn_above_gb: 30 })).toBeNull();
    expect(await warning({ warn_above_gb: 0 })).toBeNull();
    expect(await warning({}, { bytes: 20e9 })).toBeNull();
  });

  it("says when some entries are missing, and has no date for an empty folder", () => {
    expect(describeUsage({ bytes: 0, files: 0, oldest_modified_ms: null, unreadable: 0 })).toBe("0 bytes in 0 files");
    expect(describeUsage({ ...USAGE, unreadable: 2 })).toContain("2 entries could not be read");
  });

  it("ignores a slow measurement of the folder used before", async () => {
    const shell = shellOf();
    let answer: (usage: FolderUsage) => void = () => undefined;
    shell.usage.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    const controller = createResultsController(shell);
    const first = controller.refresh();
    await settle();
    shell.info.mockResolvedValue({ ...INFO, folder: "/new" });
    shell.usage.mockResolvedValue({ ...USAGE, bytes: 5 });
    await controller.refresh();
    answer(USAGE);
    await first;
    expect(controller.getState()).toMatchObject({ usage: { bytes: 5 }, measuring: false });
  });
});

describe("the Run tab", () => {
  it("shows the warning while it applies, and why results are temporary", async () => {
    const shell = shellOf();
    const controller = createResultsController(shell);
    installResults(controller);
    const host = document.createElement("div");
    createRunTab({ onState: () => undefined }).tab.mount(host);
    const notice = host.querySelector<HTMLElement>("[data-results-notice]")!;
    expect(notice.hidden).toBe(true);
    await controller.refresh();
    expect(notice.textContent).toContain("25.3 GB");
    shell.usage.mockResolvedValue({ ...USAGE, bytes: 10 });
    await controller.refresh();
    expect(notice.hidden).toBe(true);
    shell.info.mockResolvedValue({ ...INFO, temporary: true, problem: "The drive is missing." });
    await controller.refresh();
    expect(notice.textContent).toContain("The drive is missing.");
    expect(notice.textContent).toContain("removed when Studio closes");
  });
});

describe("the settings dialog", () => {
  it("saves a new limit without a restart", async () => {
    const shell = shellOf();
    const view = await dialogOf(shell);
    expect(view.find<HTMLInputElement>("[data-results-folder]").value).toBe("/data/runs");
    expect(view.text()).toContain("25.3 GB");
    view.limit("50.5");
    await view.click("save");
    expect(shell.save).toHaveBeenCalledWith("/data/runs", 50.5);
    expect(view.restartService).not.toHaveBeenCalled();
    expect(view.find("[data-settings-dialog]")).toBeNull();
    expect(sizeWarning(view.results.getState())).toBeNull();
  });

  it("restarts the service for another folder", async () => {
    const shell = shellOf();
    const view = await dialogOf(shell);
    await view.click("choose");
    expect(shell.save).not.toHaveBeenCalled();
    await view.click("save");
    expect(shell.save).toHaveBeenCalledWith("/mnt/big", 20);
    expect(view.restartService).toHaveBeenCalledTimes(1);
  });

  it("does not end a run to change the folder", async () => {
    const shell = shellOf();
    const view = await dialogOf(shell, { isRunActive: () => true });
    await view.click("default");
    await view.click("save");
    expect(shell.save).not.toHaveBeenCalled();
    expect(view.text()).toContain("A run is active");
    view.find<HTMLInputElement>("[data-results-folder]").value = "/data/runs";
    view.limit("1");
    await view.click("save");
    expect(shell.save).toHaveBeenCalledWith("/data/runs", 1);
    expect(view.restartService).not.toHaveBeenCalled();
  });

  it("stays open with the reason when the shell refuses the folder", async () => {
    const shell = shellOf();
    shell.save.mockRejectedValueOnce("Choose a folder that holds only results, not the home folder.");
    const view = await dialogOf(shell);
    await view.click("choose");
    await view.click("save");
    expect(view.text()).toContain("not the home folder");
    expect(view.restartService).not.toHaveBeenCalled();
    await view.click("save");
    expect(view.restartService).toHaveBeenCalledTimes(1);
  });

  it("saves only the limit without a restart when results are temporary", async () => {
    const shell = shellOf({ temporary: true, problem: "The drive is not connected." });
    const view = await dialogOf(shell);
    expect(view.text()).toContain("The drive is not connected.");
    view.limit("50");
    await view.click("save");
    expect(shell.save).toHaveBeenCalledWith("/data/runs", 50);
    expect(view.restartService).not.toHaveBeenCalled();
  });

  it("tries the same folder again when its drive is back", async () => {
    const view = await dialogOf(shellOf({ temporary: true, problem: "The drive is not connected." }));
    expect(view.find<HTMLButtonElement>("[data-settings-action='measure']").hidden).toBe(true);
    await view.click("retry");
    expect(view.restartService).toHaveBeenCalledTimes(1);
  });

  it("does not show the size of the old folder for the new one", async () => {
    const shell = shellOf();
    const controller = createResultsController(shell);
    await controller.refresh();
    expect(await controller.save("/new", 20)).toBe(true);
    expect(sizeWarning(controller.getState())).toBeNull();
    shell.info.mockResolvedValue({ ...INFO, folder: "/new" });
    shell.usage.mockRejectedValue(new Error("cannot be read"));
    await controller.refresh();
    expect(controller.getState()).toMatchObject({ usage: null, measuring: false, error: "cannot be read" });
  });

  it("keeps what is typed while the folder is measured, and refuses no number", async () => {
    const shell = shellOf();
    const view = await dialogOf(shell);
    view.limit("7");
    await view.results.refresh();
    expect(view.find<HTMLInputElement>("[data-results-limit]").value).toBe("7");
    for (const wrong of ["", "-1"]) {
      view.limit(wrong);
      await view.click("save");
    }
    expect(shell.save).not.toHaveBeenCalled();
    await view.click("cancel");
    expect(view.find("[data-settings-dialog]")).toBeNull();
  });
});
