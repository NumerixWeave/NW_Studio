/** Settings: the steps that connect an AI assistant to the case tools of NumerixWeave. */

import { messageOf } from "../platform/results_folder.ts";

export interface AssistantInfo {
  /** The case tools of the selected Python environment. */
  program: string;
  installed: boolean;
  python: string;
  /** The environment belongs to a NumerixWeave checkout. */
  checkout: boolean;
  folder_list: string;
}

/** Commands of the desktop shell. */
export interface AssistantShell {
  info(): Promise<AssistantInfo>;
  /** Make sure that the list of readable folders is there; returns the file. */
  folderList(): Promise<string>;
}

export interface AssistantSectionOptions {
  shell: AssistantShell;
  /** The open file; its folder is the first proposal. */
  casePath: () => string | null;
  pickFolder: () => Promise<string | null>;
  showFile: (path: string) => Promise<void>;
}

export function renderAssistantSection(options: AssistantSectionOptions): HTMLElement {
  const root = document.createElement("details");
  root.className = "nw-assistant";
  root.setAttribute("data-assistant-section", "");
  const summary = document.createElement("summary");
  summary.textContent = "AI assistant";
  const body = document.createElement("div");
  root.append(summary, body);
  let folder = folderOf(options.casePath() ?? "");
  let info: AssistantInfo | null = null;

  function paint(): void {
    const intro = paragraph(
      "The case tools of NumerixWeave let an assistant such as Claude Code write and check cases with you. They start no run. Studio shows what changes in the open file."
    );
    const other = paragraph(
      "To work with the assistant on the case that is open here, and to allow each change, you do not need this: open the Agent panel and choose “Agent from a terminal”."
    );
    const message = paragraph("");
    message.setAttribute("role", "alert");
    if (info === null) {
      body.replaceChildren(intro, other, message);
      message.textContent = "Looking at the Python environment…";
      return;
    }
    if (!info.installed) {
      const install = paragraph(
        `The case tools are not installed in this environment. ${info.checkout ? "In the NumerixWeave folder, run:" : "Run in a terminal:"}`
      );
      const line = info.checkout
        ? "uv sync --all-packages --extra server --extra mcp"
        : `${quoted(info.python)} -m pip install "nw-capabilities[mcp]"`;
      const older = paragraph("If they are still missing after this, the installed version of NumerixWeave is too old for them.");
      body.replaceChildren(intro, other, install, commandLine(line), older);
      return;
    }
    const steps = document.createElement("ol");
    const cases = step("Folder of your cases", "The case tools write only in this folder.");
    const chosen = paragraph(folder === "" ? "None chosen yet." : folder);
    chosen.setAttribute("data-assistant-folder", "");
    cases.append(chosen, button("Choose…", "assistant-folder", async () => {
      const picked = await options.pickFolder();
      if (picked === null) return;
      folder = picked;
      paint();
    }));
    const list = step(
      "What the case tools may read",
      "Only folders in this list, so the folder above has to be in it. You edit the list yourself, one path on each line. What they read can go to the cloud service of the assistant."
    );
    list.append(paragraph(info.folder_list), button("Show the list", "assistant-list", async () => {
      await options.showFile(await options.shell.folderList());
    }));
    const connect = step("Connect Claude Code", folder === "" ? "Choose the folder first." : "Run this once in a terminal. It then holds for all your projects:");
    if (folder !== "") {
      connect.appendChild(commandLine(["claude mcp add --scope user numerixweave --", quoted(info.program), "mcp --root", quoted(folder)].join(" ")));
    }
    steps.append(cases, list, connect);
    // The limits above are those of the tools, and an assistant often has more than these tools.
    const limits = paragraph(
      "These limits are for the case tools only. An assistant with its own terminal or file access, such as Claude Code, can still open other files and start a run. Keep confidential cases where it cannot read them. The NumerixWeave guide on AI assistants shows how to block runs."
    );
    body.replaceChildren(intro, other, steps, limits, message);

    function button(label: string, action: string, act: () => Promise<void>): HTMLButtonElement {
      const control = smallButton(label, action);
      control.addEventListener("click", () => {
        message.textContent = "";
        act().catch((error: unknown) => {
          message.textContent = messageOf(error);
        });
      });
      return control;
    }
  }

  // The look at the environment starts Python, so it waits until the user wants to know.
  root.addEventListener("toggle", () => {
    if (!root.open || info !== null) return;
    paint();
    options.shell.info().then(
      (next) => {
        info = next;
        paint();
      },
      (error: unknown) => body.replaceChildren(paragraph(messageOf(error)))
    );
  });
  return root;
}

/** A line for a terminal, with a button that copies it. */
export function commandLine(text: string): HTMLElement {
  const row = document.createElement("div");
  row.className = "nw-assistant__command";
  const code = document.createElement("pre");
  code.textContent = text;
  code.tabIndex = 0;
  const copy = smallButton("Copy", "assistant-copy");
  copy.addEventListener("click", () => {
    navigator.clipboard.writeText(text).then(
      () => (copy.textContent = "Copied"),
      () => (copy.textContent = "Select the text to copy it")
    );
  });
  row.append(code, copy);
  return row;
}

function step(title: string, text: string): HTMLLIElement {
  const item = document.createElement("li");
  const name = document.createElement("strong");
  name.textContent = title;
  item.append(name, paragraph(text));
  return item;
}

function paragraph(text: string): HTMLParagraphElement {
  const node = document.createElement("p");
  node.className = "nw-field__hint";
  node.textContent = text;
  return node;
}

function smallButton(label: string, action: string): HTMLButtonElement {
  const control = document.createElement("button");
  control.type = "button";
  control.className = "nw-button nw-button--secondary nw-button--small";
  control.textContent = label;
  control.setAttribute("data-settings-action", action);
  return control;
}

/** A path as one word of a command. */
export function quoted(path: string): string {
  if (/^[\w./:@%+,-]+$/.test(path)) return path;
  return path.includes("\\") ? `"${path}"` : `'${path.replace(/'/g, `'\\''`)}'`;
}

function folderOf(path: string): string {
  return path.slice(0, Math.max(0, path.search(/[\\/][^\\/]*$/)));
}
