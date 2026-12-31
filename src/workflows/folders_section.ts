/** Settings: the folders in which the service may read cases and their files. */

import type { ReadableFolders, ReadableFoldersShell } from "../platform/readable_folders.ts";
import { messageOf } from "../platform/results_folder.ts";

export interface FoldersSectionOptions {
  shell: ReadableFoldersShell;
  pickFolder: () => Promise<string | null>;
}

export function renderFoldersSection({ shell, pickFolder }: FoldersSectionOptions): HTMLElement {
  const root = document.createElement("section");
  root.className = "nw-folders";
  root.setAttribute("data-folders-section", "");
  const title = document.createElement("h3");
  title.textContent = "Folders with cases";
  const hint = document.createElement("p");
  hint.className = "nw-field__hint";
  hint.textContent =
    "Studio reads cases, meshes and other input files in your home folder and in the folders that you add here.";
  const list = document.createElement("ul");
  const message = document.createElement("p");
  message.className = "nw-field__hint";
  message.setAttribute("role", "status");
  const add = button("Add a folder…", "folder-add");
  root.append(title, hint, list, add, message);

  function paint({ home, added }: ReadableFolders): void {
    list.replaceChildren(row(home, null), ...added.map((folder) => row(folder, folder)));
  }

  function row(text: string, folder: string | null): HTMLElement {
    const item = document.createElement("li");
    const name = document.createElement("span");
    name.textContent = folder === null ? `${text} (your home folder)` : text;
    item.appendChild(name);
    if (folder !== null) {
      const remove = button("Remove", "folder-remove");
      remove.setAttribute("aria-label", `Remove ${folder}`);
      remove.addEventListener("click", () => change(() => shell.remove(folder)));
      item.appendChild(remove);
    }
    return item;
  }

  function change(act: () => Promise<void>): void {
    act()
      .then(async () => {
        paint(await shell.list());
        message.textContent = "The change counts after you press \"Restart the service\".";
        add.focus();
      })
      .catch((error: unknown) => {
        message.textContent = messageOf(error);
      });
  }

  add.addEventListener("click", () => {
    void pickFolder().then(
      (folder) => {
        if (folder !== null) change(() => shell.add(folder));
      },
      (error: unknown) => {
        message.textContent = messageOf(error);
      }
    );
  });
  shell.list().then(paint, (error: unknown) => {
    message.textContent = messageOf(error);
  });
  return root;
}

function button(label: string, action: string): HTMLButtonElement {
  const control = document.createElement("button");
  control.type = "button";
  control.className = "nw-button nw-button--secondary nw-button--small";
  control.textContent = label;
  control.setAttribute("data-settings-action", action);
  return control;
}
