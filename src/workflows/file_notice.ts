/** Tells the user that the open file was changed outside Studio, and what is different. */

import type { DocumentChange } from "../platform/document_changes.ts";
import { changeTexts } from "../platform/value_summary.ts";

const MAX_ROWS = 8;

export interface FileNotice {
  title: string;
  text: string;
  /** Name of the first column of values: what Studio has, or had. */
  ours: string;
  changes: readonly DocumentChange[];
  actions: readonly { id: string; label: string; act: () => void }[];
}

export function renderFileNotice(notice: FileNotice, labelOf: (pointer: string) => string): HTMLElement {
  const root = document.createElement("section");
  root.className = "nw-file-notice";
  root.setAttribute("data-file-notice", "");
  root.setAttribute("role", "status");
  const title = document.createElement("h2");
  title.textContent = notice.title;
  const text = document.createElement("p");
  text.textContent = notice.text;
  root.append(title, text);
  if (notice.changes.length > 0) {
    const list = document.createElement("ul");
    for (const change of notice.changes.slice(0, MAX_ROWS)) {
      const row = document.createElement("li");
      row.setAttribute("data-file-change", change.pointer);
      const name = document.createElement("strong");
      name.textContent = labelOf(change.pointer);
      const [before, after] = changeTexts(change.before, change.after);
      const old = document.createElement("span");
      old.textContent = `${notice.ours}: ${before}`;
      const now = document.createElement("span");
      now.textContent = `In the file now: ${after}`;
      row.append(name, old, now);
      list.appendChild(row);
    }
    if (notice.changes.length > MAX_ROWS) {
      const more = document.createElement("li");
      more.textContent = `and ${notice.changes.length - MAX_ROWS} more`;
      list.appendChild(more);
    }
    root.appendChild(list);
  }
  const actions = document.createElement("div");
  actions.className = "nw-file-notice__actions";
  for (const { id, label, act } of notice.actions) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "nw-button nw-button--secondary nw-button--small";
    button.textContent = label;
    button.setAttribute("data-file-action", id);
    button.addEventListener("click", act);
    actions.appendChild(button);
  }
  root.appendChild(actions);
  return root;
}
