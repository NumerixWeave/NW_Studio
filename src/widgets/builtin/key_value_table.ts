/** Generic key-value table over a JSON object. Unknown minor fields are ignored. */

import { decorateControl } from "../../ui/components.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraString } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

export const keyValueTableFactory: WidgetFactory = {
  name: "key-value-table",
  major: 1,
  minor: 0,
  acceptedOptions: ["keyLabel", "valueLabel"],
  mount(host, context) {
    return mountKeyValueTable(host, context);
  },
};

export function mountKeyValueTable(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const wrap = document.createElement("fieldset");
  wrap.className = "nw-widget-kv";
  const legend = document.createElement("legend");
  legend.textContent = context.profile.label || "Key-value table";
  wrap.appendChild(legend);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
  }
  const table = document.createElement("table");
  table.className = "nw-widget-kv__table";
  const caption = document.createElement("caption");
  caption.className = "visually-hidden";
  caption.textContent = context.profile.label || "Key-value table";
  table.appendChild(caption);
  const thead = document.createElement("thead");
  const headRow = document.createElement("tr");
  const keyLabel = extraString(context.profile.extras, "keyLabel") ?? "Key";
  const valueLabel = extraString(context.profile.extras, "valueLabel") ?? "Value";
  for (const text of [keyLabel, valueLabel, "Actions"]) {
    const th = document.createElement("th");
    th.scope = "col";
    th.textContent = text;
    headRow.appendChild(th);
  }
  thead.appendChild(headRow);
  table.appendChild(thead);
  const tbody = document.createElement("tbody");
  table.appendChild(tbody);
  wrap.appendChild(table);

  const adder = document.createElement("div");
  adder.className = "nw-widget-kv__add";
  const addId = controlId(context.field.pointer, "new-key");
  const addLabel = document.createElement("label");
  addLabel.textContent = "New key";
  addLabel.htmlFor = addId;
  const addInput = document.createElement("input");
  addInput.type = "text";
  addInput.id = addId;
  decorateControl(addInput);
  const addBtn = document.createElement("button");
  addBtn.type = "button";
  addBtn.className = "nw-button nw-button--secondary nw-button--small";
  addBtn.textContent = "Add entry";
  addBtn.setAttribute("data-add-entry", context.field.pointer);
  adder.append(addLabel, addInput, addBtn);
  wrap.appendChild(adder);
  host.appendChild(wrap);

  let entries = asObject(context.value);

  function commit(next: Record<string, unknown>): void {
    entries = next;
    context.onPatch([{ op: "replace", path: "", value: next }]);
    paint();
  }

  function paint(): void {
    tbody.replaceChildren();
    Object.entries(entries).forEach(([key, value], index) => {
      const tr = document.createElement("tr");
      tr.setAttribute("data-kv-key", key);
      const keyCell = document.createElement("td");
      const keyId = controlId(context.field.pointer, `key-${index}`);
      const keyField = document.createElement("input");
      keyField.type = "text";
      keyField.id = keyId;
      keyField.value = key;
      keyField.setAttribute("aria-label", `${keyLabel} ${index + 1}`);
      decorateControl(keyField);
      context.lifecycle.addListener(keyField, "change", () => {
        const nextKey = keyField.value.trim();
        if (!nextKey || nextKey === key) return;
        const next = asObject(entries);
        if (Object.prototype.hasOwnProperty.call(next, nextKey)) return;
        delete next[key];
        next[nextKey] = value;
        commit(next);
      });
      keyCell.appendChild(keyField);
      const valueCell = document.createElement("td");
      const valueId = controlId(context.field.pointer, `value-${index}`);
      const valueField = document.createElement("input");
      valueField.type = typeof value === "number" ? "number" : "text";
      valueField.id = valueId;
      valueField.value = stringify(value);
      valueField.setAttribute("aria-label", `${valueLabel} for ${key}`);
      valueField.setAttribute("data-pointer", `${context.field.pointer}/${key}`);
      decorateControl(valueField);
      context.lifecycle.addListener(valueField, "change", () => {
        const next = asObject(entries);
        next[key] = coerce(valueField.value, value);
        commit(next);
      });
      valueCell.appendChild(valueField);
      const actionCell = document.createElement("td");
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "nw-button nw-button--quiet nw-button--small";
      remove.textContent = "Remove";
      remove.setAttribute("data-remove-key", key);
      context.lifecycle.addListener(remove, "click", () => {
        const next = asObject(entries);
        delete next[key];
        commit(next);
      });
      actionCell.appendChild(remove);
      tr.append(keyCell, valueCell, actionCell);
      tbody.appendChild(tr);
    });
    setEnabled(wrap, context.field.enabled, context.field.readOnly);
  }

  context.lifecycle.addListener(addBtn, "click", () => {
    const key = addInput.value.trim();
    if (!key || Object.prototype.hasOwnProperty.call(entries, key)) return;
    addInput.value = "";
    commit({ ...entries, [key]: "" });
  });

  paint();

  return {
    update(next) {
      if (next.value !== undefined) {
        entries = asObject(next.value);
        paint();
      }
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}

function asObject(value: unknown): Record<string, unknown> {
  if (value !== null && typeof value === "object" && !Array.isArray(value)) {
    return { ...(value as Record<string, unknown>) };
  }
  return {};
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

function coerce(raw: string, previous: unknown): unknown {
  if (typeof previous === "number") {
    const n = Number(raw);
    return Number.isNaN(n) ? raw : n;
  }
  if (typeof previous === "boolean") return raw === "true";
  if (previous !== null && typeof previous === "object") {
    try {
      return JSON.parse(raw) as unknown;
    } catch {
      return raw;
    }
  }
  return raw;
}
