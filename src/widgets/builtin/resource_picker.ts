/**
 * Resource picker: native browse via the resource controller, recent handles,
 * and a document field value. Does not parse the selected file.
 */

import { decorateButton, decorateControl } from "../../ui/components.ts";
import { getResourceController } from "../../platform/resource_controller.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraString } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

export const resourcePickerFactory: WidgetFactory = {
  name: "resource-picker",
  major: 1,
  minor: 0,
  acceptedOptions: ["resourceKind", "filters", "placeholder", "kind", "operationId", "valueMode"],
  mount(host, context) {
    return mountResourcePicker(host, context);
  },
};

export function aliasPickerFactory(name: string): WidgetFactory {
  return { ...resourcePickerFactory, name };
}

export function mountResourcePicker(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const wrap = document.createElement("div");
  wrap.className = "nw-widget-resource nw-field";
  wrap.setAttribute("data-resource-picker", "");
  const id = controlId(context.field.pointer, "resource");
  const label = document.createElement("label");
  label.className = "nw-field__label";
  label.htmlFor = id;
  label.textContent = context.profile.label || "Resource";
  wrap.appendChild(label);

  const row = document.createElement("div");
  row.className = "nw-widget-resource__row";
  const input = document.createElement("input");
  input.id = id;
  input.type = "text";
  input.value = context.value == null ? "" : String(context.value);
  input.placeholder =
    extraString(context.profile.extras, "placeholder") ??
    extraString(context.profile.extras, "resourceKind") ??
    extraString(context.profile.extras, "kind") ??
    "Resource path or handle";
  decorateControl(input);
  input.setAttribute("data-pointer", context.field.pointer);
  if (context.field.required) input.setAttribute("aria-required", "true");
  const browse = document.createElement("button");
  browse.type = "button";
  browse.textContent = "Browse…";
  browse.setAttribute("data-action", "browse-resource");
  browse.setAttribute("data-widget-keep-enabled", "");
  decorateButton(browse, { variant: "primary" });
  row.append(input, browse);
  wrap.appendChild(row);

  const recent = document.createElement("select");
  recent.setAttribute("data-resource-recent", "");
  recent.setAttribute("aria-label", "Recent resources");
  decorateControl(recent);
  wrap.appendChild(recent);

  const status = document.createElement("small");
  status.className = "nw-field__message";
  status.setAttribute("role", "status");
  status.setAttribute("data-resource-status", "");
  wrap.appendChild(status);

  if (context.profile.description) {
    const hint = document.createElement("small");
    hint.className = "nw-field__hint";
    hint.id = `${id}-hint`;
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
    input.setAttribute("aria-describedby", hint.id);
  }
  host.appendChild(wrap);

  let field = context.field;
  const kind =
    extraString(context.profile.extras, "resourceKind") ?? extraString(context.profile.extras, "kind");
  const operationId = extraString(context.profile.extras, "operationId");

  const paintRecent = (): void => {
    const controller = getResourceController();
    const records = controller?.recent() ?? [];
    const usable = kind ? records.filter((item) => !kind || item.handle.kind === kind) : records;
    recent.replaceChildren();
    const blank = document.createElement("option");
    blank.value = "";
    blank.textContent = usable.length > 0 ? "Recent resources" : "No recent resources";
    recent.appendChild(blank);
    for (const record of usable) {
      const option = document.createElement("option");
      option.value = record.handle.handle;
      option.textContent = record.handle.label || record.handle.handle;
      recent.appendChild(option);
    }
    recent.hidden = usable.length === 0;
  };

  const syncCapability = (): void => {
    const controller = getResourceController();
    const enabled = Boolean(controller?.hasResourceCapabilities());
    browse.disabled = !enabled || !field.enabled || field.readOnly;
    if (!controller) {
      status.textContent = "";
      return;
    }
    if (!enabled) {
      wrap.setAttribute("data-resource-unavailable", "");
      status.textContent = controller.unavailableReason();
    } else {
      wrap.removeAttribute("data-resource-unavailable");
      if (!status.dataset["sticky"]) status.textContent = "";
    }
  };

  const emitValue = (value: string): void => {
    input.value = value;
    context.onPatch([{ op: "replace", path: "", value }]);
  };

  context.lifecycle.addListener(input, "change", () => emitValue(input.value));
  context.lifecycle.addListener(input, "input", () => {
    context.onPatch([{ op: "replace", path: "", value: input.value }]);
  });
  context.lifecycle.addListener(recent, "change", () => {
    if (!recent.value) return;
    const controller = getResourceController();
    const record = controller?.recent().find((item) => item.handle.handle === recent.value);
    if (!record) return;
    controller?.store.dispatch({ type: "set-active", handle: record.handle.handle });
    emitValue(record.handle.handle);
    status.textContent = "";
    delete status.dataset["sticky"];
  });
  context.lifecycle.addListener(browse, "click", () => {
    void (async () => {
      const controller = getResourceController();
      if (!controller?.hasResourceCapabilities()) {
        status.textContent = controller?.unavailableReason() ?? "No resource controller is bound.";
        status.dataset["sticky"] = "1";
        return;
      }
      browse.disabled = true;
      browse.setAttribute("aria-busy", "true");
      status.textContent = "Opening file dialog…";
      status.dataset["sticky"] = "1";
      const result = await controller.pickAndInspect({
        kind,
        operationId,
        extraFilters: context.profile.extras.filters,
      });
      if (!result.ok) {
        if (result.reason !== "cancelled") status.textContent = result.message;
        else status.textContent = "";
        return;
      }
      const mode = extraString(context.profile.extras, "valueMode");
      emitValue(mode === "handle" ? result.record.handle.handle : result.documentValue);
      status.textContent = result.record.handle.label;
      paintRecent();
    })().finally(() => {
      browse.removeAttribute("aria-busy");
      syncCapability();
    });
  });

  setEnabled(wrap, field.enabled, field.readOnly);
  paintRecent();
  syncCapability();
  const controller = getResourceController();
  const unsubscribe = controller?.store.subscribe(() => {
    paintRecent();
    syncCapability();
  });
  if (unsubscribe) context.lifecycle.onDestroy(unsubscribe);

  return {
    update(next) {
      if (next.value !== undefined) input.value = next.value == null ? "" : String(next.value);
      if (next.field) {
        field = next.field;
        setEnabled(wrap, field.enabled, field.readOnly);
      }
      paintRecent();
      syncCapability();
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}
