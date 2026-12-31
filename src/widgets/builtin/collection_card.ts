/**
 * Generic collection of cards. Each item is a schema-backed object; add/remove
 * emit JSON Patch ops for the whole collection.
 */

import { applyJsonPatch } from "../../platform/document_store.ts";
import { projectFieldState } from "../../platform/field_state.ts";
import { POINTER_ABSENT, resolvePointer } from "../../authoring/pointers.ts";
import { classifySchema, emptyValueForKind } from "../../schema/schema_features.ts";
import { parsePointer } from "../../schema/schema_pointer.ts";
import { resolveSchema } from "../../schema/schema_resolver.ts";
import { schemaAtPointer } from "../schema_at_pointer.ts";
import { forgetList } from "../../schema/compact_view.ts";
import { itemText } from "../../platform/value_summary.ts";
import type { JsonSchema } from "../../schema/schema_types.ts";
import { mountFallbackEditor } from "../fallback_widget.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraArray, extraString } from "../widget_contract.ts";
import { widgetControlId, setEnabled } from "../widget_host.ts";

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

  const schemaRoot = context.schemaRoot ?? context.schema;
  const itemSchema = resolveSchema(schemaRoot, itemSchemaOf(context.schema), { schemaPointer: "" }).schema;
  const itemLabel = extraString(context.profile.extras, "itemLabel") ?? "Item";
  const itemLabelField = extraString(context.profile.extras, "itemLabelField") ?? "";
  const featureFields = extraArray(context.profile.extras, "featureFields") ?? [];
  const itemWidgets = itemWidgetSpecs(context.profile.extras);
  const ownedKeys = itemWidgetKeys(itemSchema, itemWidgets);
  const fallbackItemSchema = titled(schemaWithoutKeys(itemSchema, ownedKeys), itemLabel);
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
      title.id = widgetControlId(context, `card-${index}-title`);
      title.textContent = itemTitle(item, itemLabel, itemLabelField, index);
      card.setAttribute("aria-labelledby", title.id);
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "nw-button nw-button--quiet nw-button--small";
      remove.textContent = "Remove";
      remove.setAttribute("data-remove-card", String(index));
      context.lifecycle.addListener(remove, "click", () => {
        forgetList(context.compact, context.field.pointer);
        commit(items.filter((_, i) => i !== index));
      });
      header.append(title, remove);
      card.appendChild(header);
      const content = document.createElement("div");
      content.className = "nw-widget-cards__content";
      if (context.compact) header.insertBefore(renderFolding(item, index, content), remove);
      if (featureFields.length > 0) content.appendChild(renderFeatures(item, index));
      const body = document.createElement("div");
      content.appendChild(body);
      card.appendChild(content);
      list.appendChild(card);
      for (const itemWidget of itemWidgets) {
        const pointer = relativePointer(itemWidget.pointer);
        const itemPointer = `${context.field.pointer === "/" ? "" : context.field.pointer}/${index}`;
        const nestedSchema = schemaAtPointer(schemaRoot, pointer, itemSchema);
        const current = resolvePointer(item, pointer, POINTER_ABSENT);
        const child = context.widgets?.mount(body, {
          ref: {
            name: itemWidget.name,
            major: itemWidget.major,
            fallback: "optional",
            extras: itemWidget.extras,
          },
          schema: nestedSchema,
          schemaRoot,
          idScope: context.idScope,
          variantChoices: context.variantChoices,
          compact: context.compact,
          uiState: context.uiState,
          diagnostics: context.diagnostics,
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
            next[index] = applyJsonPatch(items[index] ?? {}, ops.map((op) => stripItemPrefix(op, itemPointer)));
            emit(next);
          },
        });
        if (child) children.push(child);
      }
      const child = mountFallbackEditor(body, {
        ...context,
        schema: fallbackItemSchema,
        schemaRoot,
        value: valueWithoutKeys(item, ownedKeys),
        field: { ...context.field, pointer: "" },
        basePointer: `${context.field.pointer === "/" ? "" : context.field.pointer}/${index}`,
        onPatch: (ops) => {
          const next = items.slice();
          next[index] = applyJsonPatch(items[index] ?? {}, ops);
          emit(next);
        },
      });
      children.push(child);
    });
    setEnabled(section, context.field.enabled, context.field.readOnly);
  }

  function cardKey(index: number): string {
    return `card:${context.field.pointer}:${index}`;
  }

  function hasProblem(index: number): boolean {
    const pointer = `${context.field.pointer}/${index}`;
    return (context.diagnostics ?? []).some(
      (item) =>
        item.severity === "error" && (item.pointer === pointer || item.pointer?.startsWith(`${pointer}/`) === true)
    );
  }

  /** In a list of several cards each one is a line of text until the user opens it. */
  function renderFolding(item: unknown, index: number, content: HTMLElement): HTMLElement {
    const open = context.compact?.open;
    const line = document.createElement("div");
    line.className = "nw-widget-cards__folding";
    const summary = document.createElement("p");
    summary.textContent = itemText(item, itemLabelField);
    const toggle = document.createElement("button");
    toggle.type = "button";
    toggle.className = "nw-button nw-button--quiet nw-button--small";
    toggle.setAttribute("data-toggle-card", String(index));
    const show = (visible: boolean): void => {
      content.hidden = !visible;
      summary.hidden = visible;
      toggle.textContent = visible ? "Close" : "Change";
      toggle.setAttribute("aria-expanded", String(visible));
      toggle.setAttribute("aria-label", `${visible ? "Close" : "Change"} ${itemTitle(item, itemLabel, itemLabelField, index)}`);
    };
    // The card then stays open after the user has corrected the error.
    if (hasProblem(index)) open?.add(cardKey(index));
    show(items.length === 1 || open?.has(cardKey(index)) === true);
    toggle.hidden = items.length === 1;
    context.lifecycle.addListener(toggle, "click", () => {
      if (content.hidden) open?.add(cardKey(index));
      else open?.delete(cardKey(index));
      show(content.hidden);
    });
    line.append(summary, toggle);
    return line;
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
    context.compact?.open.add(cardKey(items.length));
    commit([...items, emptyValueForKind(classifySchema(itemSchema, ""))]);
  });
  paint();

  return {
    update(next) {
      if ("value" in next) {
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
    if (typeof value === "number" || typeof value === "boolean") return `${itemLabel} ${value}`;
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
 * Item properties that a provider-declared nested widget edits. The fallback editor shows the
 * other fields only, so that no property gets a second control.
 */
function itemWidgetKeys(schema: JsonSchema, widgets: readonly ItemWidgetSpec[]): Set<string> {
  const properties = typeof schema === "object" ? schema.properties ?? {} : {};
  return new Set(
    widgets
      .map((widget) => parsePointer(relativePointer(widget.pointer)))
      .filter((tokens) => tokens.length === 1)
      .map((tokens) => tokens[0] as string)
      .filter((key) => Object.prototype.hasOwnProperty.call(properties, key))
  );
}

/** The frame of a card names the item, not the type behind it. */
function titled(schema: JsonSchema, title: string): JsonSchema {
  return typeof schema === "object" ? { ...schema, title } : schema;
}

function schemaWithoutKeys(schema: JsonSchema, keys: ReadonlySet<string>): JsonSchema {
  if (typeof schema !== "object" || keys.size === 0) return schema;
  const { properties = {}, required, ...rest } = schema;
  return {
    ...rest,
    properties: Object.fromEntries(Object.entries(properties).filter(([key]) => !keys.has(key))),
    ...(required ? { required: required.filter((key) => !keys.has(key)) } : {}),
  };
}

function valueWithoutKeys(value: unknown, keys: ReadonlySet<string>): unknown {
  if (!isRecord(value)) return value;
  return Object.fromEntries(Object.entries(value).filter(([key]) => !keys.has(key)));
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
