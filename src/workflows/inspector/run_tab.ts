/** Persistent inspector Run tab bound to the process-wide run controller. */

import {
  getRunController,
  isActiveSnapshot,
  viewStateOf,
  type RunPane,
  type RunSnapshot,
  type RunStateListener,
} from "../../platform/run_store.ts";
import { getRunOptions } from "../../platform/run_options.ts";
import { getResults } from "../../platform/results_folder.ts";
import { mountResultsNotice } from "../results_notice.ts";
import { mountRunOptionsForm } from "../run_options_form.ts";
import type { InspectorTab } from "../inspector_tabs.ts";

export interface RunTabCallbacks {
  onState: RunStateListener;
}

export interface RunTabHandle {
  tab: InspectorTab;
  getPane: () => RunPane | null;
  destroy: () => void;
}

export function createRunTab(callbacks: RunTabCallbacks): RunTabHandle {
  let output: HTMLElement | null = null;
  let cancelBtn: HTMLButtonElement | null = null;
  let statusEl: HTMLElement | null = null;
  let progressEl: HTMLElement | null = null;
  let diagnosticsEl: HTMLElement | null = null;
  let artifactsEl: HTMLElement | null = null;
  let lastView: ReturnType<typeof viewStateOf> | null = null;
  let unsubscribe: (() => void) | null = null;
  let stopOptions: (() => void) | null = null;
  let stopNotice: (() => void) | null = null;
  const pane: RunPane = {
    async start() {
      await getRunController()?.requestStart();
    },
    async cancel() {
      await getRunController()?.cancel();
    },
    isRunning() {
      const snapshot = getRunController()?.store.getState();
      return snapshot ? isActiveSnapshot(snapshot) : false;
    },
  };

  const tab: InspectorTab = {
    id: "run",
    label: "Run",
    mount(container) {
      container.replaceChildren();

      const root = document.createElement("section");
      root.className = "inspector-run";
      root.setAttribute("data-run-inspector", "");

      stopNotice?.();
      const results = getResults();
      stopNotice = results ? mountResultsNotice(root, results) : null;

      stopOptions?.();
      const runOptions = getRunOptions();
      stopOptions = runOptions ? mountRunOptionsForm(root, runOptions, "run-tab-") : null;

      statusEl = document.createElement("p");
      statusEl.className = "inspector-run__status";
      statusEl.setAttribute("data-run-phase", "");
      statusEl.setAttribute("role", "status");
      root.appendChild(statusEl);

      progressEl = document.createElement("div");
      progressEl.className = "inspector-run__progress";
      progressEl.setAttribute("data-run-progress", "");
      progressEl.hidden = true;
      root.appendChild(progressEl);

      diagnosticsEl = document.createElement("ul");
      diagnosticsEl.className = "inspector-run__diagnostics";
      diagnosticsEl.setAttribute("data-run-diagnostics", "");
      root.appendChild(diagnosticsEl);

      artifactsEl = document.createElement("ul");
      artifactsEl.className = "inspector-run__artifacts";
      artifactsEl.setAttribute("data-run-artifacts", "");
      root.appendChild(artifactsEl);

      output = document.createElement("pre");
      output.setAttribute("data-run-output", "");
      output.className = "inspector-run__console";
      root.appendChild(output);

      cancelBtn = document.createElement("button");
      cancelBtn.type = "button";
      cancelBtn.textContent = "Cancel";
      cancelBtn.setAttribute("data-run-cancel", "");
      cancelBtn.disabled = true;
      cancelBtn.addEventListener("click", () => {
        void getRunController()?.cancel();
      });
      root.appendChild(cancelBtn);
      container.appendChild(root);

      const controller = getRunController();
      unsubscribe?.();
      unsubscribe = controller?.store.subscribe(() => paint(controller.store.getState())) ?? null;
      paint(controller?.store.getState() ?? null);
    },
  };

  function paint(snapshot: RunSnapshot | null): void {
    if (!output || !cancelBtn || !statusEl || !progressEl || !diagnosticsEl || !artifactsEl) {
      return;
    }
    if (!snapshot) {
      statusEl.textContent = "Idle";
      statusEl.dataset["phase"] = "idle";
      progressEl.hidden = true;
      diagnosticsEl.replaceChildren();
      artifactsEl.replaceChildren();
      output.textContent = "";
      cancelBtn.disabled = true;
      return;
    }
    statusEl.dataset["phase"] = snapshot.phase;
    statusEl.textContent = statusText(snapshot);
    paintProgress(progressEl, snapshot);
    paintDiagnostics(diagnosticsEl, snapshot);
    paintArtifacts(artifactsEl, snapshot);
    output.textContent = snapshot.console.map((entry) => `[${entry.kind}] ${entry.text}`).join("\n");
    if (output.textContent) output.textContent += "\n";
    output.scrollTop = output.scrollHeight;
    cancelBtn.disabled = !isActiveSnapshot(snapshot);
    const view = lifecycleView(snapshot);
    if (view !== lastView) {
      lastView = view;
      if (view !== "idle") {
        callbacks.onState(view, { exitCode: snapshot.exitCode ?? undefined });
      }
    }
  }

  return {
    tab,
    getPane: () => pane,
    destroy() {
      unsubscribe?.();
      stopOptions?.();
      stopNotice?.();
    },
  };
}

function lifecycleView(snapshot: RunSnapshot): ReturnType<typeof viewStateOf> {
  if (snapshot.phase === "protocol_error" && isActiveSnapshot(snapshot)) return "running";
  return viewStateOf(snapshot.phase);
}

function statusText(snapshot: RunSnapshot): string {
  if (snapshot.protocolError) return snapshot.protocolError;
  if (snapshot.gate && !snapshot.gate.ok && snapshot.phase === "gated") return snapshot.gate.message;
  if (snapshot.cancelError && snapshot.phase !== "cancelled") {
    return `Cancel failed: ${snapshot.cancelError}`;
  }
  const view = viewStateOf(snapshot.phase);
  if (view === "running") return snapshot.phase === "disconnected" ? "Disconnected" : "Running";
  if (view === "done") return "Completed";
  if (view === "failed" && snapshot.phase !== "protocol_error" && reachedEventLimit(snapshot)) {
    return "Stopped: the run reported more events than NumerixWeave keeps. This is a limit of the reporting, not a fault of the case. The results may be complete; see them in Runs.";
  }
  if (view === "failed") return snapshot.phase === "protocol_error" ? "Protocol error" : "Failed";
  if (view === "cancelled") return "Cancelled";
  return "Idle";
}

function reachedEventLimit(snapshot: RunSnapshot): boolean {
  return snapshot.diagnostics.some(({ code, severity }) => code === "run_event_limit_reached" && severity === "error");
}

function paintProgress(host: HTMLElement, snapshot: RunSnapshot): void {
  const progress = snapshot.progress;
  if (!progress) {
    host.hidden = true;
    host.textContent = "";
    return;
  }
  host.hidden = false;
  const fraction = progress.fraction;
  host.setAttribute("role", "progressbar");
  if (typeof fraction === "number") {
    host.setAttribute("aria-valuenow", String(Math.round(fraction * 100)));
    host.setAttribute("aria-valuemin", "0");
    host.setAttribute("aria-valuemax", "100");
  } else {
    host.removeAttribute("aria-valuenow");
  }
  const parts = [progress.stage, progress.message].filter((part) => part);
  if (typeof fraction === "number") parts.push(`${Math.round(fraction * 100)}%`);
  if (progress.step !== null && progress.total_steps !== null && progress.step !== undefined) {
    parts.push(`${progress.step}/${progress.total_steps}`);
  }
  host.textContent = parts.join(" ") || "progress";
}

function paintDiagnostics(host: HTMLElement, snapshot: RunSnapshot): void {
  host.replaceChildren();
  for (const diagnostic of snapshot.diagnostics) {
    const item = document.createElement("li");
    item.setAttribute("data-run-diagnostic", diagnostic.severity);
    const at = diagnostic.pointer ? ` (${diagnostic.pointer.slice(1).replace(/\//g, ".")})` : "";
    item.textContent = `${diagnostic.severity}: ${diagnostic.message}${at}`;
    host.appendChild(item);
  }
}

function paintArtifacts(host: HTMLElement, snapshot: RunSnapshot): void {
  host.replaceChildren();
  for (const artifact of snapshot.artifacts) {
    const item = document.createElement("li");
    item.setAttribute("data-run-artifact", artifact.name);
    const label = document.createElement("span");
    label.textContent = artifact.name;
    item.appendChild(label);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "nw-button nw-button--quiet nw-button--small";
    button.textContent = "Show in folder";
    button.setAttribute("data-run-artifact-open", artifact.name);
    const issued = typeof artifact.handle.handle === "string" && artifact.handle.handle.startsWith("artifact:");
    const finished = snapshot.phase === "completed";
    button.disabled = artifact.localPath === null && !(issued && finished);
    if (issued && !finished) button.title = "The service opens results after the run has completed.";
    const note = document.createElement("span");
    note.setAttribute("role", "status");
    button.addEventListener("click", () => {
      void getRunController()
        ?.openArtifact(artifact)
        .then((result) => {
          note.textContent = result.ok ? "" : ` ${result.message}`;
        });
    });
    item.append(button, note);
    host.appendChild(item);
  }
}

