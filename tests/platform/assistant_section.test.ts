import { afterEach, describe, expect, it, vi } from "vitest";
import { quoted, renderAssistantSection, type AssistantInfo } from "../../src/workflows/assistant_section.ts";

const INFO: AssistantInfo = { program: "/nw/.venv/bin/numerixweave-capabilities", installed: true, python: "/nw/.venv/bin/python", checkout: true, folder_list: "/cfg/case-folders.txt" };

async function section(info: Promise<AssistantInfo>, casePath: string | null = null) {
  const shell = { info: vi.fn(() => info), folderList: vi.fn(async () => INFO.folder_list) };
  const pickFolder = vi.fn(async (): Promise<string | null> => "/my cases");
  const showFile = vi.fn(async () => undefined);
  const root = renderAssistantSection({ shell, casePath: () => casePath, pickFolder, showFile }) as HTMLDetailsElement;
  document.body.appendChild(root);
  expect(shell.info).not.toHaveBeenCalled();
  root.open = true;
  root.dispatchEvent(new Event("toggle"));
  await vi.waitFor(() => expect(root.textContent).not.toContain("Looking at"));
  const press = (action: string): void => root.querySelector<HTMLButtonElement>(`[data-settings-action='${action}']`)!.click();
  return { root, shell, pickFolder, showFile, press };
}

afterEach(() => document.body.replaceChildren());

describe("the steps that connect an assistant", () => {
  it("gives the command for the folder of the open case", async () => {
    const { root } = await section(Promise.resolve(INFO), "/cases/plate.yaml");
    expect(root.querySelector("pre")!.textContent).toBe(
      "claude mcp add --scope user numerixweave -- /nw/.venv/bin/numerixweave-capabilities mcp --root /cases"
    );
  });

  it("asks for a folder first, and quotes one with a space", async () => {
    const { root, press } = await section(Promise.resolve(INFO));
    expect(root.querySelector("pre")).toBeNull();
    press("assistant-folder");
    await vi.waitFor(() => expect(root.querySelector("pre")!.textContent).toContain("--root '/my cases'"));
  });

  it("creates the list only when the user wants to see it, and says why that failed", async () => {
    const { root, shell, showFile, press } = await section(Promise.resolve(INFO));
    expect(shell.folderList).not.toHaveBeenCalled();
    press("assistant-list");
    await vi.waitFor(() => expect(showFile).toHaveBeenCalledWith("/cfg/case-folders.txt"));
    shell.folderList.mockRejectedValueOnce("no permission");
    press("assistant-list");
    await vi.waitFor(() => expect(root.querySelector("[role='alert']")!.textContent).toBe("no permission"));
  });

  it("says how to install the server, or what is wrong with the environment", async () => {
    const missing = await section(Promise.resolve({ ...INFO, installed: false }));
    expect(missing.root.querySelector("pre")!.textContent).toContain("--extra mcp");
    const plain = await section(Promise.resolve({ ...INFO, installed: false, checkout: false }));
    expect(plain.root.querySelector("pre")!.textContent).toBe('/nw/.venv/bin/python -m pip install "nw-capabilities[mcp]"');
    const failed = await section(Promise.reject("no environment"));
    expect(failed.root.textContent).toContain("no environment");
  });

  it("quotes for a shell", () => {
    expect(quoted("/a/b-1")).toBe("/a/b-1");
    expect(quoted("/it's")).toBe("'/it'\\''s'");
    expect(quoted("C:\\My cases")).toBe('"C:\\My cases"');
  });
});
