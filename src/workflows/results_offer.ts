/** The offer to make the results of a run readable, or to make the index of them again. */

import { messageOf } from "../platform/results_folder.ts";
import type { ResultsOffer, RunHistoryShell } from "../platform/run_history.ts";
import { createButton } from "../ui/components.ts";

export interface ResultsOfferOptions {
  shell: Pick<RunHistoryShell, "offer" | "makeReadable" | "chooseMesh">;
  runId: string;
  /** The run has an index of Studio. Then nothing is shown unless there is something to add. */
  isAgain: boolean;
  onDone: () => Promise<void>;
}

/** What would be shown and what is missing, and the buttons. Nothing is written before the click. */
export function resultsOffer({ shell, runId, isAgain, onDone }: ResultsOfferOptions): HTMLElement {
  const root = document.createElement("section");
  root.className = "nw-runs__offer";
  root.setAttribute("data-results-offer", "");
  root.hidden = isAgain;
  const title = document.createElement("h2");
  title.textContent = "Show these results in Studio";
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  status.className = "nw-field__hint";
  status.textContent = "Looking at the files of this run…";
  const body = document.createElement("div");
  body.className = "nw-runs__offer";
  root.append(title, status, body);

  // Results that are shown already need no message when there can be no other list of them.
  shell.offer(runId).then(show, (error: unknown) => {
    status.textContent = messageOf(error);
  });

  function show(offer: ResultsOffer): void {
    const isNews = !isAgain || offer.is_news === true;
    const reason = offer.choose_mesh ?? null;
    root.hidden = !isNews && reason === null;
    if (isAgain) title.textContent = isNews ? "Update the list of these results" : "Regions and node sets";
    status.textContent = isNews ? aboutNews(offer) : "";
    const buttons: HTMLButtonElement[] = [];
    const button = (label: string, name: string, variant: "primary" | "secondary", busy: string, work: () => Promise<void>): void => {
      const made = createButton(label, { variant, onClick: () => void run(busy, work) });
      made.setAttribute(name, "");
      buttons.push(made);
    };
    if (isNews) {
      button(isAgain ? "Update the list" : "Make these results readable", "data-make-readable", "primary", "Making the list…", async () => {
        await shell.makeReadable(runId);
        await onDone();
      });
    }
    const about = document.createElement("p");
    if (reason !== null) {
      about.className = "nw-field__hint";
      about.textContent = `${reason} Studio only reads the file that you choose, and uses it only when its nodes and elements are those of the run.`;
      button("Choose the mesh file…", "data-choose-mesh", "secondary", "Reading the mesh file…", async () => {
        const next = await shell.chooseMesh(runId);
        if (!next) {
          status.textContent = before;
          return;
        }
        show(next);
        // The button with the focus is gone.
        body.querySelector("button")?.focus();
      });
    }
    const lists = isNews ? [...listOf("What you will see", offer.shown), ...listOf("What is missing or not certain", offer.missing)] : [];
    body.replaceChildren(...lists, ...(reason === null ? [] : [about]), ...buttons);
    const before = status.textContent;

    async function run(busy: string, work: () => Promise<void>): Promise<void> {
      for (const one of buttons) one.disabled = true;
      status.textContent = busy;
      try {
        await work();
      } catch (error) {
        status.textContent = messageOf(error);
      } finally {
        for (const one of buttons) one.disabled = false;
      }
    }
  }

  function aboutNews(offer: ResultsOffer): string {
    if (isAgain) {
      const had = offer.before ? ` (${offer.before})` : "";
      return `The files of this run say more or something else now than the list that Studio made of them${had}. Studio can replace its list. No other file of the run is changed. Results that are open are shown again from the start.`;
    }
    const place = offer.is_beside
      ? "Studio adds one file, view.json, beside the results."
      : "Studio keeps the list in a folder of its own.";
    return `This run has no list of its results that Studio can read, but Studio knows its files and can make one. ${place} No file of the run is changed.`;
  }
  return root;
}

function listOf(name: string, items: readonly string[]): HTMLElement[] {
  if (items.length === 0) return [];
  const title = document.createElement("h3");
  title.textContent = name;
  const list = document.createElement("ul");
  for (const text of items) {
    const item = document.createElement("li");
    item.textContent = text;
    list.appendChild(item);
  }
  return [title, list];
}
