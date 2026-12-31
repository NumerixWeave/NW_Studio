/** What Studio shows without a running NumerixWeave: why, and the runs in the results folder. */

import type { RunsPage } from "./runs_page.ts";
import { createButton } from "../ui/components.ts";

export interface ResultsOnlyNotice {
  title: string;
  message: string;
  /** Choose a folder with NumerixWeave; null while it starts, when another choice would start it twice. */
  onLocate: (() => void) | null;
}

export interface ResultsOnlyOptions {
  mountRuns: (host: HTMLElement) => RunsPage;
  onSettings: () => void;
}

export interface ResultsOnlyPage {
  /** Say something else above the runs, and read the folder again unless NumerixWeave starts. */
  update(notice: ResultsOnlyNotice): void;
  destroy(): void;
}

export function mountResultsOnly(host: HTMLElement, options: ResultsOnlyOptions): ResultsOnlyPage {
  const root = document.createElement("div");
  root.className = "nw-results-only";
  const bar = document.createElement("section");
  bar.className = "nw-results-only__notice";
  bar.setAttribute("aria-label", "NumerixWeave");
  bar.setAttribute("data-boot-state", "");
  const text = document.createElement("div");
  text.setAttribute("role", "status");
  const title = document.createElement("strong");
  const message = document.createElement("small");
  const place = document.createElement("main");
  place.setAttribute("aria-label", "Runs");
  let onLocate: (() => void) | null = null;
  let waiting: HTMLButtonElement | null = null;
  const locate = createButton("Locate NumerixWeave…", { size: "small", onClick: () => onLocate?.() });
  locate.setAttribute("data-locate", "");
  const settings = createButton("Settings", { size: "small", variant: "quiet", onClick: options.onSettings });
  text.append(title, message);
  bar.append(text, locate, settings);
  root.append(bar, place);
  host.setAttribute("aria-busy", "false");
  host.replaceChildren(root);
  const runs = options.mountRuns(place);
  return {
    update(notice) {
      title.textContent = notice.title;
      message.textContent = notice.message;
      onLocate = notice.onLocate;
      const isStarting = onLocate === null;
      if (isStarting) waiting = [locate, settings].find((button) => button === document.activeElement) ?? null;
      locate.disabled = settings.disabled = isStarting;
      if (isStarting) return;
      // A disabled button loses the focus, so it gets it back, unless the user went on.
      if (document.activeElement === document.body) waiting?.focus();
      waiting = null;
      void runs.refresh();
    },
    destroy() {
      runs.destroy();
      root.remove();
    },
  };
}
