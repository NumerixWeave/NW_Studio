/**
 * Generic collection of cards. Each item is a schema-backed object; add/remove
 * emit JSON Patch ops for the whole collection.
 */

import { applyJsonPatch } from "../../platform/document_store.ts";
import { projectFieldState } from "../../platform/field_state.ts";
import { POINTER_ABSENT, resolvePointer } from "../../authoring/pointers.ts";
import { classifySchema, emptyValueForKind } from "../../schema/schema_features.ts";
import { schemaAtPointer } from "../schema_at_pointer.ts";
import type { JsonSchema } from "../../schema/schema_types.ts";
import { mountFallbackEditor } from "../fallback_widget.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraArray, extraString } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

export const collectionCardFactory: WidgetFactory = {
  name: "collection-card",
  major: 1,
  minor: 0,
  acceptedOptions: ["itemLabel", "addLabel", "itemLabelField", "featureFields", "itemWidgets"],
  mount(host, context) {
    return mountCollectionCard(host, context);
  },
};

export function mountCollectionCard(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const section = document.createElement("section");
  section.className = "nw-widget-cards";
  section.setAttribute("aria-label", context.profile.label || "Collection");
  const heading = document.createElement("h3");
  heading.textContent = context.profile.label || "Collection";
  section.appendChild(heading);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    section.appendChild(hint);
  }
  const list = document.createElement("div");
  list.className = "nw-widget-cards__list";
  section.appendChild(list);
  const add = document.createElement("button");
  add.type = "button";
  add.className = "nw-button nw-button--secondary nw-button--small";
  add.textContent = extraString(context.profile.extras, "addLabel") ?? "Add item";
  add.setAttribute("data-add-card", context.field.pointer);
  section.appendChild(add);
  host.appendChild(section);

  const itemSchema = itemSchemaOf(context.schema);
  const itemLabel = extraString(context.profile.extras, "itemLabel") ?? "Item";
  const itemLabelField = extraString(context.profile.extras, "itemLabelField") ?? "";
  const featureFields = extraArray(context.profile.extras, "featureFields") ?? [];
  const itemWidgets = itemWidgetSpecs(context.profile.extras);
  const fallbackItemSchema = schemaWithoutItemWidgets(itemSchema, itemWidgets);
  const children: WidgetInstance[] = [];
  let items: unknown[] = Array.isArray(context.value) ? context.value.slice() : [];

  function emit(next: unknown[]): void {
    items = next;
    context.onPatch([{ op: "replace", path: "", value: next }]);
  }

  function commit(next: unknown[]): void {
    emit(next);
    paint();
  }

  function paint(): void {
    for (const child of children) child.destroy();
    children.length = 0;
    list.replaceChildren();
    items.forEach((item, index) => {
      const card = document.createElement("article");
      card.className = "nw-card nw-widget-cards__card";
      card.setAttribute("data-card-index", String(index));
      const header = document.createElement("header");
      header.className = "nw-widget-cards__header";
      const title = document.createElement("h4");
      title.id = controlId(context.field.pointer, `card-${index}-title`);
      title.textContent = itemTitle(item, itemLabel, itemLabelField, index);
      card.setAttribute("aria-labelledby", title.id);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "nw-button nw-button--quiet nw-button--small";
      remove.textContent = "Remove";
      remove.setAttribute("data-remove-card", String(index));
      context.lifecycle.addListener(remove, "click", () => {
        commit(items.filter((_, i) => i !== index));
      });
      header.append(title, remove);
      card.appendChild(header);
      if (featureFields.length > 0) card.appendChild(renderFeatures(item, index));
      const body = document.createElement("div");
      card.appendChild(body);
      list.appendChild(card);
      for (const itemWidget of itemWidgets) {
        const pointer = relativePointer(itemWidget.pointer);
        const itemPointer = `${context.field.pointer === "/" ? "" : context.field.pointer}/${index}`;
        const nestedSchema = schemaAtPointer(itemSchema, pointer);
        const current = resolvePointer(item, pointer, POINTER_ABSENT);
        const child = context.widgets?.mount(body, {
          ref: {
            name: itemWidget.name,
            major: itemWidget.major,
            fallback: "optional",
            extras: itemWidget.extras,
          },
          schema: nestedSchema,
          profile: {
            label: itemWidget.label,
            description: "",
            exposure: context.profile.exposure,
            catalogId: "",
            extras: itemWidget.extras,
          },
          value: current === POINTER_ABSENT ? undefined : current,
          field: { ...context.field, pointer: `${itemPointer}${pointer}` },
          catalogs: context.catalogs,
          widgets: context.widgets,
          onAction: context.onAction,
          onPatch: (ops) => {
            const next = items.slice();
            next[index] = applyJsonPatch(item ?? {}, ops.map((op) => stripItemPrefix(op, itemPointer)));
            emit(next);
          },
        });
        if (child) children.push(child);
      }
      const child = mountFallbackEditor(body, {
        ...context,
        schema: fallbackItemSchema,
        value: valueWithoutItemWidgets(item, itemWidgets),
        field: { ...context.field, pointer: "" },
        onPatch: (ops) => {
          const next = items.slice();
          next[index] = applyJsonPatch(item ?? {}, ops);
          emit(next);
        },
      });
      children.push(child);
    });
    setEnabled(section, context.field.enabled, context.field.readOnly);
  }

  function renderFeatures(item: unknown, index: number): HTMLElement {
    const row = document.createElement("div");
    row.className = "nw-widget-cards__features";
    row.setAttribute("data-feature-fields", "");
    const record = isRecord(item) ? item : {};
    for (const feature of featureFields) {
      const present = record[feature] !== undefined && record[feature] !== null;
      const pointer = `${context.field.pointer}/${index}/${feature}`;
      const projected = projectFieldState(context.uiState, pointer, {
        visible: true,
        enabled: context.field.enabled,
        readOnly: context.field.readOnly,
      });
      const button = document.createElement("button");
      button.type = "button";
      button.className = "nw-button nw-button--small";
      button.setAttribute("data-feature-field", feature);
      button.setAttribute("data-feature-state", featureState(present, projected.state, projected.enabled));
      button.setAttribute("aria-pressed", String(present));
      button.textContent = present ? `${feature} · on` : feature;
      if (projected.reason) button.title = projected.reason;
      button.disabled = !projected.enabled || context.field.readOnly;
      context.lifecycle.addListener(button, "click", () => {
        const current = isRecord(items[index]) ? { ...(items[index] as Record<string, unknown>) } : {};
        if (present) delete current[feature];
        else current[feature] = {};
        const next = items.slice();
        next[index] = current;
        commit(next);
      });
      row.appendChild(button);
    }
    return row;
  }

  context.lifecycle.addListener(add, "click", () => {
    commit([...items, emptyValueForKind(classifySchema(itemSchema, ""))]);
  });
  paint();

  return {
    update(next) {
      if (next.value !== undefined) {
        items = Array.isArray(next.value) ? next.value.slice() : [];
        paint();
      }
    },
    destroy() {
      for (const child of children) child.destroy();
      children.length = 0;
      section.replaceChildren();
      section.remove();
    },
  };
}

function featureState(present: boolean, support: string, enabled: boolean): string {
  if (!enabled) return "locked";
  if (present && support === "unsupported") return "conflict";
  if (present) return "present";
  if (support === "unsupported" || support === "unavailable") return "incompatible";
  return "available";
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function itemTitle(item: unknown, itemLabel: string, labelField: string, index: number): string {
  if (labelField && item !== null && typeof item === "object" && !Array.isArray(item)) {
    const value = (item as Record<string, unknown>)[labelField];
    if (typeof value === "string" && value.trim()) return value;
    if (typeof value === "number" || typeof value === "boolean") return String(value);
  }
  return `${itemLabel} ${index + 1}`;
}

interface ItemWidgetSpec {
  pointer: string;
  name: string;
  major: number;
  label: string;
  extras: Record<string, unknown>;
}

function itemWidgetSpecs(extras: Record<string, unknown>): ItemWidgetSpec[] {
  const raw = extras.itemWidgets;
  if (!Array.isArray(raw)) return [];
  return raw.flatMap((item) => {
    if (item === null || typeof item !== "object" || Array.isArray(item)) return [];
    const record = item as Record<string, unknown>;
    const pointer = typeof record.pointer === "string" ? record.pointer : "";
    const name = typeof record.name === "string" ? record.name : "";
    const major = typeof record.major === "number" && Number.isInteger(record.major) ? record.major : 0;
    if (!pointer || !name || major < 1) return [];
    const { pointer: _pointer, name: _name, major: _major, label, ...nestedExtras } = record;
    return [{
      pointer,
      name,
      major,
      label: typeof label === "string" && label.trim() ? label : pointer,
      extras: nestedExtras,
    }];
  });
}

function relativePointer(pointer: string): string {
  if (pointer.startsWith("/")) return pointer;
  return `/${pointer.replace(/~/g, "~0").replace(/\//g, "~1")}`;
}

/**
 * A provider-declared nested widget owns its direct item property. Keep the
 * remaining schema-backed fields in the fallback editor, but do not render a
 * second unconstrained control for that same property.
 */
function schemaWithoutItemWidgets(schema: JsonSchema, widgets: readonly ItemWidgetSpec[]): JsonSchema {
  if (schema === true || schema === false || typeof schema !== "object") return schema;
  const excluded = new Set(
    widgets
      .map((widget) => relativePointer(widget.pointer))
      .filter((pointer) => /^\/[^/]+$/.test(pointer))
      .map((pointer) => pointer.slice(1).replace(/~1/g, "/").replace(/~0/g, "~"))
  );
  if (excluded.size === 0 || !schema.properties) return schema;
  const properties = Object.fromEntries(
    Object.entries(schema.properties).filter(([key]) => !excluded.has(key))
  );
  const required = Array.isArray(schema.required)
    ? schema.required.filter((key) => !excluded.has(key))
    : schema.required;
  return { ...schema, properties, ...(required ? { required } : {}) };
}

function valueWithoutItemWidgets(value: unknown, widgets: readonly ItemWidgetSpec[]): unknown {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return value;
  const excluded = new Set(
    widgets
      .map((widget) => relativePointer(widget.pointer))
      .filter((pointer) => /^\/[^/]+$/.test(pointer))
      .map((pointer) => pointer.slice(1).replace(/~1/g, "/").replace(/~0/g, "~"))
  );
  return Object.fromEntries(
    Object.entries(value as Record<string, unknown>).filter(([key]) => !excluded.has(key))
  );
}

function stripItemPrefix(op: { op: string; path: string; value?: unknown }, prefix: string) {
  const path = op.path === prefix ? "" : op.path.startsWith(`${prefix}/`) ? op.path.slice(prefix.length) : op.path;
  if (op.op === "remove") return { op: "remove" as const, path };
  if (op.op === "test") return { op: "test" as const, path, value: op.value };
  return { op: op.op as "add" | "replace", path, value: op.value };
}

function itemSchemaOf(schema: JsonSchema): JsonSchema {
  if (schema === true || schema === false) return { type: "object", additionalProperties: true };
  if (typeof schema === "object" && schema.items !== undefined && !Array.isArray(schema.items)) {
    return schema.items;
  }
  if (typeof schema === "object" && Array.isArray(schema.prefixItems) && schema.prefixItems[0]) {
    return schema.prefixItems[0];
  }
  return { type: "object", additionalProperties: true };
}
