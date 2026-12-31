/**
 * Run-panel chrome bound to the process-wide run controller when present.
 * It does not own an event stream.
 */

import { getRunOptions } from "../../platform/run_options.ts";
import { mountRunOptionsForm } from "../../workflows/run_options_form.ts";
import { mountWhereToRun } from "../../workflows/where_to_run.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraBoolean, extraString } from "../widget_contract.ts";
import { widgetControlId, setEnabled } from "../widget_host.ts";
import {
  getRunController,
  isActiveSnapshot,
  viewStateOf,
  type RunSnapshot,
} from "../../platform/run_store.ts";

export const runPanelFactory: WidgetFactory = {
  name: "run-panel",
  major: 1,
  minor: 0,
  acceptedOptions: ["runLabel", "cancelLabel", "status", "runCapability", "ephemeral"],
  mount(host, context) {
    return mountRunPanel(host, context);
  },
};

export function mountRunPanel(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const section = document.createElement("section");
  section.className = "nw-widget-run";
  section.setAttribute("aria-label", context.profile.label || "Run");
  const heading = document.createElement("h3");
  heading.id = widgetControlId(context, "run-title");
  heading.textContent = context.profile.label || "Run";
  section.setAttribute("aria-labelledby", heading.id);
  section.appendChild(heading);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    section.appendChild(hint);
  }
  const status = document.createElement("p");
  status.className = "nw-widget-run__status";
  status.setAttribute("data-run-status", "");
  status.setAttribute("role", "status");
  status.id = widgetControlId(context, "run-status");
  section.appendChild(status);
  const runOptions = getRunOptions();
  const optionsPlace = document.createElement("div");
  context.lifecycle.onDestroy(
    mountWhereToRun(section, widgetControlId(context, "where"), (isHere) => {
      // The options and the button are those of this computer.
      optionsPlace.hidden = !isHere;
      run.hidden = !isHere;
    })
  );
  section.appendChild(optionsPlace);
  if (runOptions) context.lifecycle.onDestroy(mountRunOptionsForm(optionsPlace, runOptions, `${widgetControlId(context)}-`));
  const actions = document.createElement("div");
  actions.className = "nw-widget-run__actions";
  const runLabel = extraString(context.profile.extras, "runLabel") ?? "Run";
  const cancelLabel = extraString(context.profile.extras, "cancelLabel") ?? "Cancel";
  const run = document.createElement("button");
  run.type = "button";
  run.className = "nw-button nw-button--primary";
  run.textContent = runLabel;
  run.setAttribute("data-run-action", "run");
  run.setAttribute("data-run-trigger", "");
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.className = "nw-button nw-button--secondary";
  cancel.textContent = cancelLabel;
  cancel.setAttribute("data-run-action", "cancel");
  cancel.setAttribute("data-cancel-trigger", "");
  actions.append(run, cancel);
  section.appendChild(actions);
  host.appendChild(section);

  const controller = getRunController();
  const selectedCapability = extraString(context.profile.extras, "runCapability");
  if (controller && selectedCapability) {
    controller.setSelectedCapability(selectedCapability);
  }

  function paintStatus(value: unknown, snapshot: RunSnapshot | null): void {
    if (snapshot && snapshot.phase !== "idle") {
      if (snapshot.gate && !snapshot.gate.ok && snapshot.phase === "gated") {
        status.textContent = snapshot.gate.message;
        return;
      }
      if (snapshot.protocolError) {
        status.textContent = snapshot.protocolError;
        return;
      }
      if (snapshot.cancelError && snapshot.phase !== "cancelled") {
        status.textContent = `Cancel failed: ${snapshot.cancelError}`;
        return;
      }
      status.textContent = viewLabel(snapshot);
      return;
    }
    const fromValue = readStatus(value);
    const fromExtras = extraString(context.profile.extras, "status");
    status.textContent = fromValue || fromExtras || "Idle";
  }

  function paintButtons(snapshot: RunSnapshot | null): void {
    setEnabled(section, context.field.enabled, context.field.readOnly);
    if (!context.field.enabled || context.field.readOnly || !snapshot) return;
    const active = isActiveSnapshot(snapshot);
    run.disabled = active || snapshot.phase === "starting";
    cancel.disabled = !active;
  }

  function emit(actionId: string): void {
    const ephemeral = extraBoolean(context.profile.extras, "ephemeral") === true;
    if (!ephemeral) {
      const next = mergeAction(context.value, actionId);
      context.onPatch([{ op: "replace", path: "", value: next }]);
      context.value = next;
    }
    // The controller owns runs; the page action would start the same run a second time.
    if (!controller) context.onAction?.(actionId);
    else if (actionId === "run") void controller.requestStart();
    else if (actionId === "cancel") void controller.cancel();
    paintStatus(context.value, controller?.store.getState() ?? null);
    paintButtons(controller?.store.getState() ?? null);
  }

  context.lifecycle.addListener(run, "click", () => emit("run"));
  context.lifecycle.addListener(cancel, "click", () => emit("cancel"));
  const unsubscribe = controller?.store.subscribe(() => {
    const snapshot = controller.store.getState();
    paintStatus(context.value, snapshot);
    paintButtons(snapshot);
  });
  if (unsubscribe) context.lifecycle.onDestroy(unsubscribe);
  paintStatus(context.value, controller?.store.getState() ?? null);
  paintButtons(controller?.store.getState() ?? null);

  return {
    update(next) {
      if (next.value !== undefined) {
        context.value = next.value;
        paintStatus(next.value, controller?.store.getState() ?? null);
      }
      if (next.field) {
        context.field = next.field;
        paintButtons(controller?.store.getState() ?? null);
      }
    },
    destroy() {
      section.replaceChildren();
      section.remove();
    },
  };
}

function viewLabel(snapshot: RunSnapshot): string {
  const view = viewStateOf(snapshot.phase);
  if (view === "running") {
    if (snapshot.progress?.message) return snapshot.progress.message;
    if (snapshot.progress?.stage) return snapshot.progress.stage;
    return "Running";
  }
  if (view === "done") return "Completed";
  if (view === "failed") return "Failed";
  if (view === "cancelled") return "Cancelled";
  return "Idle";
}

function readStatus(value: unknown): string {
  if (value !== null && typeof value === "object" && !Array.isArray(value)) {
    const obj = value as Record<string, unknown>;
    if (typeof obj.status === "string") return obj.status;
    if (typeof obj.action === "string") return obj.action;
  }
  if (typeof value === "string") return value;
  return "";
}

function mergeAction(value: unknown, actionId: string): Record<string, unknown> {
  const base =
    value !== null && typeof value === "object" && !Array.isArray(value)
      ? { ...(value as Record<string, unknown>) }
      : {};
  base.action = actionId;
  base.status = actionId === "run" ? "run-requested" : "cancel-requested";
  return base;
}
