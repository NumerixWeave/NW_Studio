/** Settings of the desktop app: where results are kept and when to warn about their size. */

import {
  describeUsage,
  messageOf,
  resultsWarning,
  type ResultsController,
} from "../platform/results_folder.ts";
import { createField, decorateControl } from "../ui/components.ts";
import type { ClusterShell } from "../platform/cluster_client.ts";
import type { ReadableFoldersShell } from "../platform/readable_folders.ts";
import { renderClusterSection } from "./cluster_section.ts";
import { renderFoldersSection } from "./folders_section.ts";
import { renderAssistantSection, type AssistantSectionOptions } from "./assistant_section.ts";
import { renderLocalModelsSection, type LocalServerShell } from "./local_models_section.ts";
import { askConfirmation } from "../ui/confirm_dialog.ts";

export interface SettingsDialogOptions {
  results: ResultsController;
  /** Native folder dialog; null when the user cancels it. */
  pickFolder: () => Promise<string | null>;
  showFolder: (folder: string) => Promise<void>;
  /** Another folder needs a restart of the service, which ends a run. */
  isRunActive: () => boolean;
  restartService: () => Promise<void>;
  /** Choose the folder that holds the Python environment. */
  locatePython?: () => Promise<void>;
  folders?: ReadableFoldersShell;
  clusters?: ClusterShell;
  localModels?: LocalServerShell;
  assistant?: Omit<AssistantSectionOptions, "pickFolder">;
}

export function openSettingsDialog(options: SettingsDialogOptions): void {
  if (document.querySelector("[data-settings-dialog]")) return;
  const { results } = options;
  const returnFocus = document.activeElement;
  const dialog = document.createElement("dialog");
  dialog.className = "nw-settings-dialog";
  dialog.setAttribute("data-settings-dialog", "");
  dialog.setAttribute("aria-labelledby", "nw-settings-title");
  const title = document.createElement("h2");
  title.id = "nw-settings-title";
  title.textContent = "Settings";

  const folder = document.createElement("input");
  folder.type = "text";
  folder.id = "nw-settings-folder";
  folder.readOnly = true;
  folder.setAttribute("data-results-folder", "");
  decorateControl(folder);
  const choose = button("Choose…", "choose");
  const useDefault = button("Use default folder", "default");
  const show = button("Show in folder", "show");
  const folderActions = document.createElement("div");
  folderActions.className = "nw-settings-dialog__actions";
  folderActions.append(choose, useDefault, show);

  const limit = document.createElement("input");
  limit.type = "number";
  limit.id = "nw-settings-limit";
  limit.min = "0";
  limit.step = "any";
  limit.setAttribute("data-results-limit", "");
  decorateControl(limit);

  const usage = document.createElement("p");
  usage.setAttribute("data-results-usage", "");
  usage.setAttribute("role", "status");
  const measure = button("Measure again", "measure");
  const retry = button("Try this folder again", "retry");
  const message = document.createElement("p");
  message.className = "nw-settings-dialog__message";
  message.setAttribute("data-settings-message", "");
  message.setAttribute("role", "alert");
  const cancel = button("Cancel", "cancel");
  const save = button("Save", "save", "primary");
  const actions = document.createElement("div");
  actions.className = "nw-settings-dialog__actions nw-settings-dialog__actions--end";
  actions.append(cancel, save);

  dialog.append(
    title,
    createField(folder, {
      label: "Results folder",
      hint: "Each run gets its own folder here. Results of earlier runs stay where they are when you choose another folder. Studio never deletes results.",
    }),
    folderActions,
    usage,
    measure,
    retry,
    createField(limit, {
      label: "Warn when the folder is larger than (GB)",
      hint: "The warning shows the size and the date of the oldest file. 0 turns it off.",
    }),
    ...pythonSection(),
    ...(options.folders ? [renderFoldersSection({ shell: options.folders, pickFolder: options.pickFolder })] : []),
    ...(options.clusters ? [renderClusterSection(options.clusters)] : []),
    ...(options.localModels ? [renderLocalModelsSection(options.localModels)] : []),
    ...(options.assistant ? [renderAssistantSection({ ...options.assistant, pickFolder: options.pickFolder })] : []),
    message,
    actions
  );
  document.body.appendChild(dialog);

  function pythonSection(): HTMLElement[] {
    if (!options.locatePython) return [];
    const heading = document.createElement("h3");
    heading.textContent = "Python environment";
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = "Studio runs simulations with the NumerixWeave packages of this environment.";
    const locate = button("Choose another environment…", "locate-python");
    locate.setAttribute("data-locate-venv", "");
    const restart = button("Restart the service", "restart-service");
    restart.setAttribute("data-reload-sidecar", "");
    for (const [control, act] of [[locate, options.locatePython], [restart, options.restartService]] as const) {
      control.addEventListener("click", () => {
        if (busy) return;
        const info = results.getState().info;
        if (info && (folder.value !== info.folder || Number(limit.value) !== info.warn_above_gb)) {
          message.textContent = "Save or cancel your changes first.";
          return;
        }
        close();
        void (async () => {
          const question = "A run is active, and it ends when the service restarts. Go on?";
          if (options.isRunActive() && !(await askConfirmation(question, "End the run"))) return;
          await act();
        })();
      });
    }
    const row = document.createElement("div");
    row.className = "nw-settings-dialog__actions";
    row.append(locate, restart);
    return [heading, hint, row];
  }

  let edited = false;
  let busy = false;

  function paint(): void {
    const state = results.getState();
    const { info } = state;
    if (info && !edited) {
      folder.value = info.folder;
      limit.value = String(info.warn_above_gb);
    }
    folder.title = folder.value;
    for (const control of [choose, useDefault, save, limit]) control.disabled = busy || info === null;
    show.disabled = busy || info === null || info.temporary || folder.value !== info.folder;
    measure.disabled = busy || state.measuring || info === null;
    measure.hidden = info?.temporary === true;
    retry.hidden = !measure.hidden;
    retry.disabled = busy || folder.value !== info?.folder;
    const warning = resultsWarning(state);
    usage.dataset["tone"] = warning ? "warning" : "plain";
    if (state.error) usage.textContent = state.error;
    else if (warning) usage.textContent = warning.text;
    else if (state.usage) usage.textContent = `The folder holds ${describeUsage(state.usage)}.`;
    else usage.textContent = state.measuring ? "Measuring the folder…" : "";
  }

  function close(): void {
    stop();
    dialog.remove();
    if (returnFocus instanceof HTMLElement && returnFocus.isConnected) returnFocus.focus();
  }

  async function submit(): Promise<void> {
    const info = results.getState().info;
    if (info === null || busy) return;
    const warnAbove = Number(limit.value);
    if (limit.value.trim() === "" || !Number.isFinite(warnAbove) || warnAbove < 0) {
      message.textContent = "Enter a size in GB, or 0 for no warning.";
      limit.setAttribute("aria-invalid", "true");
      return;
    }
    limit.removeAttribute("aria-invalid");
    if (folder.value !== info.folder && options.isRunActive()) {
      message.textContent = "A run is active. Choose another folder when it has ended.";
      return;
    }
    busy = true;
    message.textContent = "";
    paint();
    try {
      const needsRestart = await results.save(folder.value, warnAbove);
      close();
      if (needsRestart) await options.restartService();
    } catch (error) {
      busy = false;
      message.textContent = messageOf(error);
      paint();
    }
  }

  choose.addEventListener("click", () => {
    void options.pickFolder().then(
      (picked) => {
        if (picked === null) return;
        edited = true;
        folder.value = picked;
        message.textContent = "";
        paint();
      },
      (error: unknown) => {
        message.textContent = messageOf(error);
      }
    );
  });
  useDefault.addEventListener("click", () => {
    const info = results.getState().info;
    if (!info) return;
    edited = true;
    folder.value = info.default_folder;
    paint();
  });
  show.addEventListener("click", () => {
    options.showFolder(folder.value).catch((error: unknown) => {
      message.textContent = `The folder could not be shown: ${messageOf(error)}`;
    });
  });
  measure.addEventListener("click", () => void results.refresh());
  retry.addEventListener("click", () => {
    if (options.isRunActive()) {
      message.textContent = "A run is active. Try again when it has ended.";
      return;
    }
    close();
    void options.restartService();
  });
  limit.addEventListener("input", () => {
    edited = true;
  });
  cancel.addEventListener("click", close);
  save.addEventListener("click", () => void submit());
  // The Escape key.
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    if (!busy) close();
  });

  const stop = results.subscribe(paint);
  paint();
  if (typeof dialog.showModal === "function") dialog.showModal();
  else dialog.setAttribute("open", "");
  void results.refresh();
}

function button(label: string, action: string, tone: "primary" | "secondary" = "secondary"): HTMLButtonElement {
  const element = document.createElement("button");
  element.type = "button";
  element.className = `nw-button nw-button--${tone} nw-button--small`;
  element.textContent = label;
  element.setAttribute("data-settings-action", action);
  return element;
}
