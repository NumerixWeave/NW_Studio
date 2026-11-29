/**
 * Resource-reference control. Catalog options come from the resource
 * controller when bound; stale values stay visible instead of being erased.
 */

import type { Catalog, CatalogEntry } from "../../platform/api.generated.ts";
import { decorateControl } from "../../ui/components.ts";
import {
  getResourceController,
  resolveReferenceValue,
} from "../../platform/resource_controller.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraString } from "../widget_contract.ts";
import { findCatalog } from "../catalog_match.ts";
import { controlId, setEnabled } from "../widget_host.ts";

export const resourceReferenceFactory: WidgetFactory = {
  name: "resource-reference",
  major: 1,
  minor: 0,
  acceptedOptions: [
    "resourceKind",
    "filters",
    "placeholder",
    "kind",
    "operationId",
    "catalogId",
    "catalogMatch",
  ],
  mount(host, context) {
    return mountResourceReference(host, context);
  },
};

export function aliasResourceFactory(name: string): WidgetFactory {
  return { ...resourceReferenceFactory, name };
}

export function mountResourceReference(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const wrap = document.createElement("div");
  wrap.className = "nw-widget-resource nw-field";
  wrap.setAttribute("data-resource-reference", "");
  const id = controlId(context.field.pointer, "resource");
  const label = document.createElement("label");
  label.className = "nw-field__label";
  label.htmlFor = id;
  label.textContent = context.profile.label || "Resource";
  wrap.appendChild(label);

  const controlHost = document.createElement("div");
  controlHost.className = "nw-widget-resource__control";
  wrap.appendChild(controlHost);

  const message = document.createElement("small");
  message.className = "nw-field__message";
  message.setAttribute("role", "status");
  message.setAttribute("data-resource-stale-message", "");
  wrap.appendChild(message);

  if (context.profile.description) {
    const hint = document.createElement("small");
    hint.className = "nw-field__hint";
    hint.id = `${id}-hint`;
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
  }
  host.appendChild(wrap);

  let currentValue: unknown = context.value;
  let field = context.field;
  let control: HTMLInputElement | HTMLSelectElement | null = null;

  const catalogId = context.profile.catalogId || extraString(context.profile.extras, "catalogId") || "";
  const catalogMatch = extraString(context.profile.extras, "catalogMatch") || "";

  const resolveCatalog = (): Catalog | null => {
    const controller = getResourceController();
    if (catalogId && controller) {
      const fromController = controller.catalogById(catalogId);
      if (fromController) return fromController;
    }
    const fromResource = findCatalog(controller?.catalogs(), catalogId || undefined, catalogMatch || undefined);
    if (fromResource) return fromResource;
    const choice = findCatalog(context.catalogs, catalogId || undefined, catalogMatch || undefined);
    if (choice) {
      return {
        id: choice.id,
        title: choice.id,
        revision: "context",
        description: "",
        parameter_schema: null,
        entries: choice.entries.map((entry) => ({
          label: entry.label,
          value: entry.value,
          available: entry.available !== false,
          description: "",
          unavailable_reason: "",
          evidence: [],
        })),
      };
    }
    return null;
  };

  const paint = (): void => {
    const catalog = resolveCatalog();
    const resolution = resolveReferenceValue(catalog, currentValue);
    const describedBy = wrap.querySelector(".nw-field__hint")?.id;
    controlHost.replaceChildren();
    if (catalog && catalog.entries.length > 0) {
      const select = document.createElement("select");
      select.id = id;
      const blank = document.createElement("option");
      blank.value = "";
      blank.textContent = "— select —";
      select.appendChild(blank);
      for (const entry of catalog.entries) {
        select.appendChild(optionFor(entry));
      }
      const token = stringify(currentValue);
      if (resolution.stale && token) {
        const stale = document.createElement("option");
        stale.value = token;
        stale.textContent = `${labelFor(currentValue, token)} (stale)`;
        stale.setAttribute("data-stale-reference", "");
        select.appendChild(stale);
      }
      select.value = token;
      decorateControl(select, resolution.stale || resolution.unavailable ? "warning" : "default");
      control = select;
    } else {
      const input = document.createElement("input");
      input.id = id;
      input.type = "text";
      input.value = currentValue == null ? "" : String(currentValue);
      input.placeholder =
        extraString(context.profile.extras, "placeholder") ??
        extraString(context.profile.extras, "resourceKind") ??
        "Resource handle";
      decorateControl(input);
      control = input;
    }
    control.setAttribute("data-pointer", field.pointer);
    if (field.required) control.setAttribute("aria-required", "true");
    if (describedBy) control.setAttribute("aria-describedby", describedBy);
    if (resolution.stale) {
      control.setAttribute("aria-invalid", "true");
      wrap.setAttribute("data-resource-stale", "true");
      message.textContent = resolution.reason;
    } else if (resolution.unavailable) {
      control.setAttribute("aria-invalid", "true");
      wrap.removeAttribute("data-resource-stale");
      message.textContent = resolution.reason;
    } else {
      control.removeAttribute("aria-invalid");
      wrap.removeAttribute("data-resource-stale");
      message.textContent = "";
    }
    controlHost.appendChild(control);
    setEnabled(wrap, field.enabled, field.readOnly);
  };

  const emit = (): void => {
    const node = controlHost.querySelector<HTMLInputElement | HTMLSelectElement>("input, select");
    if (!node) return;
    control = node;
    if (node instanceof HTMLSelectElement) {
      const catalog = resolveCatalog();
      const token = node.value;
      const entry = catalog?.entries.find((item) => stringify(item.value) === token);
      const next = entry ? entry.value : token;
      currentValue = next;
      context.onPatch([{ op: "replace", path: "", value: next }]);
      return;
    }
    currentValue = node.value;
    context.onPatch([{ op: "replace", path: "", value: node.value }]);
  };

  context.lifecycle.addListener(controlHost, "change", emit);
  context.lifecycle.addListener(controlHost, "input", emit);
  paint();
  const controller = getResourceController();
  const unsubscribe = controller?.store.subscribe(paint);
  if (unsubscribe) context.lifecycle.onDestroy(unsubscribe);

  return {
    update(next) {
      if (next.value !== undefined) currentValue = next.value;
      if (next.field) field = next.field;
      paint();
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}

function optionFor(entry: CatalogEntry): HTMLOptionElement {
  const option = document.createElement("option");
  option.value = stringify(entry.value);
  option.textContent = entry.label;
  option.disabled = entry.available === false;
  return option;
}

function labelFor(value: unknown, token: string): string {
  if (typeof value === "string" && value.trim()) return value;
  return token;
}

function stringify(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}
