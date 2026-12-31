/** The "Runs" page: runs in the results folder on the left, the selected one on the right. */

import type { ClusterShell } from "../platform/cluster_client.ts";
import { messageOf } from "../platform/results_folder.ts";
import {
  optionsText,
  startedText,
  stateOf,
  withLiveState,
  type AddedFolder,
  type RunDetails,
  type RunEntry,
  type RunHistoryShell,
  type RunList,
} from "../platform/run_history.ts";
import { isActiveSnapshot, type RunStore } from "../platform/run_store.ts";
import { createButton, decorateControl } from "../ui/components.ts";
import { mountClusterJobs } from "./cluster_jobs.ts";
import { resultsOffer } from "./results_offer.ts";

const PAGE_SIZE = 100;

export interface RunsPageOptions {
  shell: RunHistoryShell;
  /** The run that is going on now. */
  runs: RunStore;
  /** Name of the case that is open; its runs come first. */
  currentCase: () => { appId: string | null; name: string; path: string | null };
  appLabel: (appId: string) => string;
  showFolder: (folder: string) => Promise<void>;
  /** Open the setup of a run on the setup page. Not there without the forms of NumerixWeave. */
  openSetup?: (runId: string, details: RunDetails) => Promise<void>;
  onCancel: () => void;
  /** Jobs on clusters are listed too. */
  clusters?: ClusterShell;
  /** Show the results of a run in `place`; gives back what closes them. */
  mountResults: (place: HTMLElement, runId: string) => () => void;
}

export interface RunsPage {
  /** Read the folder again. */
  refresh(): Promise<void>;
  destroy(): void;
}

function removeTitle(folder: string): string {
  return `Studio no longer lists the runs in ${folder}. The files stay where they are. What Studio keeps about their results, also regions and node sets of a chosen mesh file, is removed.`;
}

export function mountRunsPage(host: HTMLElement, options: RunsPageOptions): RunsPage {
  const { shell } = options;
  const root = document.createElement("section");
  root.className = "nw-runs";
  root.setAttribute("data-runs-page", "");
  const side = document.createElement("div");
  side.className = "nw-runs__side";
  const filterLabel = document.createElement("label");
  filterLabel.htmlFor = "nw-runs-filter";
  filterLabel.textContent = "Find a run";
  const filter = document.createElement("input");
  filter.id = "nw-runs-filter";
  filter.type = "search";
  decorateControl(filter);
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  status.className = "nw-runs__status";
  const lists = document.createElement("div");
  const add = createButton("Add runs from a folder…", { size: "small", onClick: () => void addFolder() });
  add.title = "Runs that lie elsewhere, for example fetched from a cluster. They are listed where they are and not copied.";
  add.setAttribute("data-add-runs", "");
  const folders = document.createElement("ul");
  folders.className = "nw-runs__folders";
  folders.setAttribute("aria-label", "Folders that you have added");
  folders.setAttribute("data-added-folders", "");
  side.append(filterLabel, filter, add, folders, status, lists);
  const detail = document.createElement("div");
  detail.className = "nw-runs__detail";
  detail.setAttribute("data-run-detail", "");
  root.append(side, detail);
  host.replaceChildren(root);

  let entries: RunEntry[] = [];
  let problem = "";
  let selected: string | null = null;
  let shown = PAGE_SIZE;
  let generation = 0;
  let detailGeneration = 0;
  let activeId = activeRun();
  /** Results on the screen. The page is painted anew when a run ends, and they stay. */
  let results: { runId: string; place: HTMLElement; close: () => void } | null = null;

  const jobs = options.clusters
    ? mountClusterJobs({
        shell: options.clusters,
        detail,
        currentCase: options.currentCase,
        onSelect: () => {
          selected = null;
          detailGeneration += 1;
          closeResults();
          paintLists();
        },
        openRun: (runId) => {
          filter.value = "";
          select(runId);
          // A run that was just fetched is not in the list yet.
          void refreshRuns();
        },
      })
    : null;
  if (jobs) side.insertBefore(jobs.element, filterLabel);

  function closeResults(): void {
    results?.close();
    results?.place.remove();
    results = null;
  }

  function activeRun(): string | null {
    const snapshot = options.runs.getState();
    return isActiveSnapshot(snapshot) ? snapshot.runId : null;
  }

  function isCurrentCase(entry: RunEntry): boolean {
    const { appId, name } = options.currentCase();
    const app = entry.record?.app_id;
    if (entry.frozen) return true;
    return name !== "" && entry.name === name && (!app || app === appId);
  }

  function paintLists(): void {
    const focused = document.activeElement?.getAttribute("data-run-id");
    lists.replaceChildren();
    const words = filter.value.toLowerCase().split(/\s+/).filter((word) => word !== "");
    const matching = entries.filter((entry) => {
      const app = entry.record?.app_id;
      const text = [entry.name, entry.run_id, app ? options.appLabel(app) : "", startedText(entry.started_ms), stateOf(entry, activeId).text];
      return words.every((word) => text.join(" ").toLowerCase().includes(word));
    });
    const own = matching.filter(isCurrentCase);
    const other = matching.filter((entry) => !own.includes(entry));
    if (own.length > 0) lists.appendChild(listOf("Runs of this case", own));
    if (other.length > 0) lists.appendChild(listOf(own.length > 0 ? "Other runs" : "Runs", other));
    if (entries.length > 0 && matching.length === 0) status.textContent = "No run matches.";
    else if (entries.length > 0) status.textContent = problem;
    if (focused) buttonOf(focused)?.focus({ preventScroll: true });
  }

  function buttonOf(runId: string): HTMLElement | undefined {
    return Array.from(lists.querySelectorAll<HTMLElement>("[data-run-id]")).find(
      (button) => button.getAttribute("data-run-id") === runId
    );
  }

  function listOf(titleText: string, items: readonly RunEntry[]): HTMLElement {
    const section = document.createElement("section");
    const title = document.createElement("h2");
    title.textContent = titleText;
    const list = document.createElement("ul");
    for (const entry of items.slice(0, shown)) {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.setAttribute("data-run-id", entry.run_id);
      button.setAttribute("aria-pressed", String(entry.run_id === selected));
      const name = document.createElement("strong");
      name.textContent = entry.name || "Unnamed run";
      const started = document.createElement("span");
      started.textContent = startedText(entry.started_ms);
      const state = stateOf(entry, activeId);
      const mark = document.createElement("span");
      mark.className = "nw-runs__state";
      mark.dataset["tone"] = state.tone;
      mark.textContent = state.text;
      button.append(name, started, mark);
      button.addEventListener("click", () => select(entry.run_id));
      item.appendChild(button);
      list.appendChild(item);
    }
    section.append(title, list);
    if (items.length > shown) {
      const more = document.createElement("button");
      more.type = "button";
      more.className = "nw-button nw-button--quiet nw-button--small";
      more.textContent = `Show ${Math.min(PAGE_SIZE, items.length - shown)} more of ${items.length}`;
      more.addEventListener("click", () => {
        shown += PAGE_SIZE;
        paintLists();
      });
      section.appendChild(more);
    }
    return section;
  }

  async function addFolder(): Promise<void> {
    add.disabled = true;
    try {
      const first = await shell.addFolder();
      if (first === null) return;
      jobs?.deselect();
      selected = first;
      filter.value = "";
      await refresh();
    } catch (error) {
      status.textContent = messageOf(error);
    } finally {
      add.disabled = false;
    }
  }

  async function removeFolder(folder: string): Promise<void> {
    await shell.removeFolder(folder);
    await refresh();
  }

  function paintFolders(added: readonly AddedFolder[]): void {
    folders.hidden = added.length === 0;
    folders.replaceChildren(
      ...added.map(({ folder, runs, problem }) => {
        const item = document.createElement("li");
        const text = document.createElement("span");
        const count = runs === 0 ? "No runs in it now." : `${runs} ${runs === 1 ? "run" : "runs"}.`;
        text.textContent = `${folder}: ${runs === 0 && problem ? problem : [count, problem].filter((part) => part).join(" ")}`;
        const remove = createButton("Take off the list", {
          size: "small",
          onClick: () => {
            remove.disabled = true;
            removeFolder(folder).catch((error: unknown) => {
              remove.disabled = false;
              status.textContent = messageOf(error);
            });
          },
        });
        remove.title = removeTitle(folder);
        remove.setAttribute("aria-label", `Take ${folder} off the list`);
        remove.setAttribute("data-remove-folder", folder);
        item.append(text, remove);
        return item;
      })
    );
  }

  function select(runId: string): void {
    jobs?.deselect();
    selected = runId;
    for (const button of lists.querySelectorAll("[data-run-id]")) {
      button.setAttribute("aria-pressed", String(button.getAttribute("data-run-id") === runId));
    }
    void paintDetail();
  }

  async function paintDetail(): Promise<void> {
    const token = ++detailGeneration;
    const entry = entries.find((item) => item.run_id === selected);
    if (results?.runId !== entry?.run_id) closeResults();
    // What is still shown may belong to another run, so its buttons rest until the new one is here.
    detail.toggleAttribute("inert", entry !== undefined);
    if (!entry) {
      detail.replaceChildren();
      return;
    }
    let details: RunDetails | null = null;
    let problem = "";
    try {
      details = await shell.details(entry.run_id);
    } catch (error) {
      problem = messageOf(error);
    }
    if (token !== detailGeneration) return;
    if (results?.runId !== entry.run_id) closeResults();
    detail.removeAttribute("inert");
    detail.replaceChildren(...detailOf(entry, details, problem));
    paintProgress();
  }

  function detailOf(entry: RunEntry, details: RunDetails | null, problem: string): HTMLElement[] {
    const active = entry.run_id === activeId;
    const title = document.createElement("h1");
    title.textContent = entry.name || "Unnamed run";
    const facts = document.createElement("dl");
    const fact = (name: string, value: string): void => {
      const term = document.createElement("dt");
      term.textContent = name;
      const text = document.createElement("dd");
      text.textContent = value;
      facts.append(term, text);
    };
    const app = entry.record?.app_id;
    fact("State", stateOf(entry, activeId).text);
    fact("Time", startedText(entry.started_ms));
    if (app) fact("Application", options.appLabel(app));
    if (entry.frozen) fact("Started", "In a terminal, from a frozen case");
    else if (entry.record) fact("Run with", optionsText(entry.record.options));
    if (details) fact("Folder", details.folder);
    if (entry.added) fact("Listed from", entry.added);
    const message = document.createElement("p");
    message.setAttribute("role", "status");
    message.className = "nw-runs__message";
    message.textContent = problem;
    const parts: HTMLElement[] = [title, facts];
    if (active) {
      const progress = document.createElement("p");
      progress.setAttribute("data-run-progress-text", "");
      parts.push(progress);
    }
    const actions = document.createElement("div");
    actions.className = "nw-runs__actions";
    parts.push(actions, message);
    const notes = entry.record?.notes ?? [];
    if (notes.length > 0) {
      const heading = document.createElement("h2");
      heading.textContent = "Good to know";
      const list = document.createElement("ul");
      list.setAttribute("data-run-notes", "");
      for (const note of notes) {
        const item = document.createElement("li");
        item.textContent = note;
        list.appendChild(item);
      }
      parts.push(heading, list);
    }
    const act = (label: string, id: string, work: () => Promise<void>, tone = "secondary"): HTMLButtonElement => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = `nw-button nw-button--${tone}`;
      button.textContent = label;
      button.setAttribute("data-run-action", id);
      button.addEventListener("click", () => {
        message.textContent = "";
        button.disabled = true;
        work()
          .catch((error: unknown) => {
            message.textContent = messageOf(error);
          })
          .finally(() => {
            button.disabled = false;
          });
      });
      actions.appendChild(button);
      return button;
    };
    if (active) act("Stop this run", "cancel", async () => options.onCancel(), "danger");
    if (!details) return parts;
    const canShow = details.has_results && !active;
    if (canShow) {
      const place = results?.place ?? document.createElement("div");
      const button = act("", "results", async () => {
        if (results) closeResults();
        else results = { runId: entry.run_id, place, close: options.mountResults(place, entry.run_id) };
        if (results) actions.after(place);
        label();
      }, "primary");
      const label = (): void => {
        button.textContent = results ? "Close the results" : "Show the results";
      };
      label();
      if (results) parts.splice(parts.indexOf(actions) + 1, 0, place);
    } else closeResults();
    if (details.viewable !== null) {
      const tone = canShow ? "secondary" : "primary";
      act("Open in ParaView", "paraview", () => shell.openInParaview(entry.run_id), tone).title = details.viewable;
    }
    act("Show in folder", "folder", () => options.showFolder(details.shown));
    const { openSetup } = options;
    if (openSetup && (details.has_setup || details.config !== null)) {
      act("Open its setup", "setup", () => openSetup(entry.run_id, details));
    }
    const { added } = entry;
    if (added) {
      const button = act("Take its folder off the list", "remove", () => removeFolder(added));
      button.title = removeTitle(added);
    }
    if ((details.can_index || details.can_renew) && !active) {
      const onDone = async (): Promise<void> => {
        if (selected !== entry.run_id) return;
        if (results?.runId === entry.run_id) {
          // What is on the screen was read with the old index.
          results.close();
          results.place.replaceChildren();
          results.close = options.mountResults(results.place, entry.run_id);
        }
        await paintDetail();
      };
      const offer = resultsOffer({ shell, runId: entry.run_id, isAgain: !details.can_index, onDone });
      if (details.can_index) parts.push(offer);
      else parts.splice(parts.indexOf(message), 0, offer);
    }
    if (active && details.has_results) {
      const note = document.createElement("p");
      note.className = "nw-field__hint";
      note.textContent = "The results can be shown when the run has ended.";
      parts.push(note);
    }
    if (details.viewable === null && !canShow) {
      const note = document.createElement("p");
      note.className = "nw-field__hint";
      note.textContent = active ? "There is no file for ParaView yet." : "This run wrote no file that ParaView opens.";
      parts.push(note);
    }
    if (!details.has_log && !active) {
      const note = document.createElement("p");
      note.className = "nw-field__hint";
      note.textContent = "No output was kept for this run.";
      parts.push(note);
    }
    if (details.has_log) {
      const log = document.createElement("pre");
      log.className = "nw-runs__log";
      log.setAttribute("data-run-log", "");
      log.tabIndex = 0;
      log.setAttribute("aria-label", "Log of the run");
      log.hidden = true;
      act("Read the log", "log", async () => {
        log.textContent = (await shell.log(entry.run_id)) || "The log is empty.";
        log.hidden = false;
        log.scrollTop = log.scrollHeight;
      });
      parts.push(log);
    }
    return parts;
  }

  function paintProgress(): void {
    const text = detail.querySelector("[data-run-progress-text]");
    if (!text) return;
    const { progress } = options.runs.getState();
    const step = progress?.step != null && progress.total_steps != null ? `step ${progress.step} of ${progress.total_steps}` : "";
    const share = typeof progress?.fraction === "number" ? `${Math.round(progress.fraction * 100)} %` : "";
    text.textContent = [progress?.stage, step, share, progress?.message].filter((part) => part).join(" · ") || "Started";
  }

  function refresh(): Promise<void> {
    void jobs?.refresh();
    return refreshRuns();
  }

  async function refreshRuns(): Promise<void> {
    const token = ++generation;
    if (entries.length === 0) status.textContent = "Reading the results folder…";
    let next: RunList;
    try {
      next = await shell.list(options.currentCase().path);
    } catch (error) {
      if (token !== generation) return;
      entries = [];
      paintLists();
      closeResults();
      if (!jobs?.isSelected()) detail.replaceChildren();
      status.textContent = messageOf(error);
      return;
    }
    if (token !== generation) return;
    problem = next.problem ?? "";
    paintFolders(next.folders ?? []);
    entries = next.runs.map((entry) => withLiveState(entry, options.runs.getState()));
    activeId = activeRun();
    if (!jobs?.isSelected() && !entries.some((entry) => entry.run_id === selected)) {
      selected = (entries.find((entry) => entry.run_id === activeId) ?? entries.find(isCurrentCase) ?? entries[0])?.run_id ?? null;
    }
    paintLists();
    if (entries.length === 0) status.textContent = problem || "There are no runs in the results folder yet.";
    if (!jobs?.isSelected()) await paintDetail();
  }

  filter.addEventListener("input", () => {
    shown = PAGE_SIZE;
    paintLists();
  });
  const stop = options.runs.subscribe(() => {
    const active = activeRun();
    if (active === activeId) {
      paintProgress();
      return;
    }
    activeId = active;
    if (active !== null) {
      jobs?.deselect();
      selected = active;
    }
    void refresh();
  });
  return {
    refresh,
    destroy() {
      stop();
      jobs?.destroy();
      generation += 1;
      detailGeneration += 1;
      closeResults();
      root.remove();
    },
  };
}
