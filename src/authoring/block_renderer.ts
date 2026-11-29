/**
 * Bounded block renderer. Field-group layout is Studio-owned. Field widgets
 * mount through the closed built-in registry; unknown optional widgets fall
 * back to the complete schema editor.
 */

import type { JsonPatchOp } from "../platform/document_store.ts";
import {
  resolveCatalogOptions,
  stringifyCatalogValue,
} from "../platform/catalog_store.ts";
import {
  projectFieldState,
  projectOptionState,
  toWidgetFieldState,
} from "../platform/field_state.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { createField, decorateControl } from "../ui/components.ts";
import {
  inferSchema,
  schemaAtPointer,
} from "../widgets/schema_at_pointer.ts";
import type { WidgetRegistry } from "../widgets/widget_registry.ts";
import type { WidgetHandle } from "../widgets/widget_contract.ts";
import { BUILTIN_WIDGET_REGISTRY } from "../widgets/widget_registry.ts";
import {
  BUILTIN_BLOCK_KINDS,
  type AuthoringBlock,
  type AuthoringField,
  type AuthoringNotice,
  type AuthoringPage,
  type CatalogChoice,
  type CompletionHint,
  type UiStateRef,
} from "./authoring_types.ts";
import { widgetId } from "./authoring_types.ts";
import { evaluateCondition } from "./conditions.ts";
import { pointerExists, resolvePointer } from "./pointers.ts";

export interface BlockRenderOptions {
  document: unknown;
  uiState?: readonly UiStateRef[];
  catalogs?: readonly CatalogChoice[];
  knownWidgetIds?: ReadonlySet<string>;
  widgets?: WidgetRegistry;
  schema?: JsonSchema;
  notices?: readonly AuthoringNotice[];
  onFieldChange: (pointer: string, value: unknown) => void;
  onPatch?: (ops: JsonPatchOp[]) => void;
  onAction?: (actionId: string) => void;
}

export interface PageRenderBinding {
  destroy(): void;
}

export function renderAuthoringPage(
  page: AuthoringPage,
  host: HTMLElement,
  options: BlockRenderOptions
): PageRenderBinding {
  const handles: WidgetHandle[] = [];
  host.replaceChildren();
  const root = document.createElement("section");
  root.className = "authoring-page";
  root.setAttribute("data-authoring-page", page.id);

  const header = document.createElement("header");
  header.className = "authoring-page-header";
  const title = document.createElement("h2");
  title.textContent = page.title;
  header.appendChild(title);
  if (page.description) {
    const description = document.createElement("p");
    description.textContent = page.description;
    header.appendChild(description);
  }
  root.appendChild(header);

  for (const notice of options.notices ?? []) {
    if (notice.kind === "unknown-optional-block" && page.blocks.some((block) => block.id === notice.blockId)) {
      root.appendChild(renderNotice(notice));
    }
  }

  for (const block of page.blocks) {
    if (!blockIsVisible(block, options.document, options.uiState)) continue;
    if (!BUILTIN_BLOCK_KINDS.has(block.kind)) {
      const notice = (options.notices ?? []).find((item) => item.blockId === block.id);
      if (notice) root.appendChild(renderNotice(notice));
      continue;
    }
    root.appendChild(renderFieldGroup(block, options, handles));
  }

  if (page.actions.length > 0) {
    const actions = document.createElement("div");
    actions.className = "authoring-page-actions";
    actions.setAttribute("data-authoring-actions", "");
    for (const action of page.actions) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "nw-button nw-button--secondary";
      button.setAttribute("data-authoring-action", action.action_id);
      button.textContent = action.title;
      button.addEventListener("click", () => options.onAction?.(action.action_id));
      actions.appendChild(button);
    }
    root.appendChild(actions);
  }

  host.appendChild(root);
  return {
    destroy() {
      for (const handle of handles) handle.destroy();
      handles.length = 0;
    },
  };
}

export function renderFieldGroup(
  block: AuthoringBlock,
  options: BlockRenderOptions,
  handles: WidgetHandle[] = []
): HTMLElement {
  const section = document.createElement("section");
  section.className = "authoring-block";
  section.setAttribute("data-authoring-block", block.id);
  section.setAttribute("data-block-kind", "field-group");
  section.setAttribute("data-exposure", block.exposure);

  const heading = document.createElement("h3");
  heading.textContent = block.title;
  section.appendChild(heading);
  if (block.description) {
    const description = document.createElement("p");
    description.className = "authoring-block-description";
    description.textContent = block.description;
    section.appendChild(description);
  }

  for (const field of block.fields) {
    if (!fieldIsVisible(field, options.document, options.uiState)) continue;
    section.appendChild(renderField(field, options, handles));
  }

  for (const hint of incompleteHints(block.completion, options.document)) {
    const note = document.createElement("p");
    note.className = "authoring-completion";
    note.setAttribute("data-completion-hint", hint.pointer);
    note.textContent = hint.message;
    section.appendChild(note);
  }

  return section;
}

export function renderNotice(notice: AuthoringNotice): HTMLElement {
  const el = document.createElement("aside");
  el.className = "authoring-notice";
  el.setAttribute("data-authoring-notice", notice.kind);
  el.setAttribute("role", "status");
  if (notice.widgetId) el.setAttribute("data-widget-id", notice.widgetId);
  if (notice.blockId) el.setAttribute("data-block-id", notice.blockId);
  el.textContent = notice.message;
  const complete = document.createElement("button");
  complete.type = "button";
  complete.className = "authoring-notice-complete";
  complete.setAttribute("data-open-complete", "");
  complete.textContent = "Open complete configuration";
  el.appendChild(complete);
  return el;
}

function renderField(
  field: AuthoringField,
  options: BlockRenderOptions,
  handles: WidgetHandle[]
): HTMLElement {
  const projected = projectFieldState(options.uiState, field.pointer, {
    visible: fieldIsVisible(field, options.document, options.uiState),
    enabled: fieldIsEnabled(field, options.document, options.uiState),
  });
  const enabled = projected.enabled;
  const current = pointerExists(options.document, field.pointer)
    ? resolvePointer(options.document, field.pointer)
    : undefined;
  const wrap = document.createElement("div");
  wrap.className = "authoring-field";
  wrap.setAttribute("data-authoring-field", field.pointer);
  wrap.setAttribute("data-exposure", field.exposure);
  wrap.setAttribute("data-field-state", projected.state);
  if (projected.maturity) wrap.setAttribute("data-field-maturity", projected.maturity);
  if (projected.reason) wrap.setAttribute("data-field-reason", projected.reason);
  if (projected.readOnly) wrap.setAttribute("data-read-only", "true");
  if (!enabled) wrap.setAttribute("data-field-enabled", "false");

  if (field.widget) {
    const registry = options.widgets ?? BUILTIN_WIDGET_REGISTRY;
    const notice = (options.notices ?? []).find((item) => item.widgetId === widgetId(field.widget!));
    if (notice) wrap.appendChild(renderNotice(notice));
    const schema = fieldSchema(options.schema, field.pointer, current);
    const handle = registry.mount(wrap, {
      ref: field.widget,
      schema,
      schemaRoot: options.schema,
      profile: {
        label: field.label,
        description: field.description,
        exposure: field.exposure,
        catalogId: field.catalog_id,
        extras: field.widget.extras ?? {},
      },
      value: current,
      document: options.document,
      field: toWidgetFieldState({
        ...projected,
        pointer: field.pointer,
        visible: true,
        readOnly: projected.readOnly || !enabled,
      }),
      catalogs: options.catalogs,
      widgets: registry,
      uiState: options.uiState,
      onAction: options.onAction,
      onPatch: (ops) => {
        const scoped = ops.map((op) => ({ ...op, path: scopeFieldPatch(field.pointer, op.path) }));
        if (options.onPatch) {
          options.onPatch(scoped);
          return;
        }
        for (const op of scoped) {
          if (op.op === "replace" || op.op === "add") {
            options.onFieldChange(op.path, (op as { value: unknown }).value);
          }
        }
      },
    });
    handles.push(handle);
    return wrap;
  }

  const control = buildControl(field, current, options);
  if (!enabled || projected.readOnly) {
    if (control instanceof HTMLInputElement || control instanceof HTMLSelectElement || control instanceof HTMLTextAreaElement) {
      control.disabled = !enabled;
      if (projected.readOnly && (control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement)) {
        control.readOnly = true;
      }
    } else {
      control.querySelectorAll("input, select, textarea").forEach((node) => {
        (node as HTMLInputElement).disabled = !enabled;
      });
    }
  }
  const hintParts = [field.description, projected.maturity ? `Maturity: ${projected.maturity}` : "", projected.reason]
    .filter((part) => part && part.length > 0);
  wrap.appendChild(
    createField(control, {
      label: field.label,
      hint: hintParts.join(" · ") || undefined,
      state: projected.readOnly || !enabled ? "locked" : "default",
    })
  );
  return wrap;
}

function fieldSchema(root: JsonSchema | undefined, pointer: string, value: unknown): JsonSchema {
  if (root !== undefined) {
    try {
      return schemaAtPointer(root, pointer);
    } catch {
      return inferSchema(value);
    }
  }
  return inferSchema(value);
}

function buildControl(
  field: AuthoringField,
  current: unknown,
  options: BlockRenderOptions
): HTMLElement {
  const catalog = field.catalog_id
    ? options.catalogs?.find((item) => item.id === field.catalog_id)
    : undefined;
  const id = `authoring-${field.pointer.replace(/[^\w]+/g, "-")}`;
  if (catalog && catalog.entries.length > 0) {
    const resolved = resolveCatalogOptions(catalog, current, { pointer: field.pointer });
    const select = document.createElement("select");
    select.id = id;
    select.setAttribute("data-pointer", field.pointer);
    select.setAttribute("data-catalog-id", catalog.id);
    if (resolved.diagnostic) {
      select.setAttribute("data-catalog-unknown", "");
      select.title = resolved.diagnostic.message;
      select.setAttribute("aria-invalid", "true");
    }
    for (const entry of resolved.options) {
      const option = document.createElement("option");
      option.value = stringifyCatalogValue(entry.value);
      const optionState = projectOptionState(options.uiState, field.pointer, entry.value);
      option.textContent =
        optionState.kind === "disabled" && optionState.reason
          ? `${entry.label} — ${optionState.reason}`
          : entry.label;
      option.disabled = entry.available === false || optionState.kind === "disabled" || !optionState.available;
      if (entry.unknown) option.setAttribute("data-catalog-unknown-option", "");
      option.setAttribute("data-option-item-state", optionState.kind);
      select.appendChild(option);
    }
    if (current !== undefined) select.value = stringifyCatalogValue(current);
    decorateControl(select);
    select.addEventListener("change", () => {
      const entry = resolved.options.find(
        (item) => stringifyCatalogValue(item.value) === select.value
      );
      options.onFieldChange(field.pointer, entry ? entry.value : select.value);
    });
    return select;
  }
  if (typeof current === "boolean") {
    const input = document.createElement("input");
    input.id = id;
    input.type = "checkbox";
    input.checked = current;
    input.setAttribute("data-pointer", field.pointer);
    input.addEventListener("change", () => options.onFieldChange(field.pointer, input.checked));
    return input;
  }
  if (typeof current === "number") {
    const input = document.createElement("input");
    input.id = id;
    input.type = "number";
    input.value = String(current);
    input.setAttribute("data-pointer", field.pointer);
    decorateControl(input);
    input.addEventListener("change", () => {
      const next = input.value === "" ? null : Number(input.value);
      options.onFieldChange(field.pointer, next);
    });
    return input;
  }
  if (current !== null && typeof current === "object") {
    const textarea = document.createElement("textarea");
    textarea.id = id;
    textarea.value = JSON.stringify(current);
    textarea.setAttribute("data-pointer", field.pointer);
    decorateControl(textarea);
    textarea.addEventListener("change", () => {
      try {
        options.onFieldChange(field.pointer, JSON.parse(textarea.value) as unknown);
      } catch {
        options.onFieldChange(field.pointer, textarea.value);
      }
    });
    return textarea;
  }
  const input = document.createElement("input");
  input.id = id;
  input.type = "text";
  input.value = current == null ? "" : String(current);
  input.setAttribute("data-pointer", field.pointer);
  decorateControl(input);
  input.addEventListener("change", () => options.onFieldChange(field.pointer, input.value));
  input.addEventListener("input", () => options.onFieldChange(field.pointer, input.value));
  return input;
}

/** Widget patches use "" for the widget value. Authoring stores that value at the field pointer. */
function scopeFieldPatch(fieldPointer: string, path: string): string {
  if (path === "" || path === "/") return fieldPointer;
  if (path === fieldPointer || path.startsWith(`${fieldPointer}/`)) return path;
  return path.startsWith("/") ? `${fieldPointer}${path}` : path;
}

function blockIsVisible(
  block: AuthoringBlock,
  document: unknown,
  uiState: readonly UiStateRef[] = []
): boolean {
  const resolved = uiState.find((entry) => entry.pointer === `/blocks/${block.id}`);
  if (resolved) return resolved.visible !== false;
  if (block.visible_when) return evaluateCondition(block.visible_when, document);
  return true;
}

function fieldIsVisible(
  field: AuthoringField,
  document: unknown,
  uiState: readonly UiStateRef[] = []
): boolean {
  const fallback = field.visible_when ? evaluateCondition(field.visible_when, document) : true;
  return projectFieldState(uiState, field.pointer, { visible: fallback }).visible;
}

function fieldIsEnabled(
  field: AuthoringField,
  document: unknown,
  uiState: readonly UiStateRef[] = []
): boolean {
  const fallback = field.enabled_when ? evaluateCondition(field.enabled_when, document) : true;
  return projectFieldState(uiState, field.pointer, { enabled: fallback }).enabled;
}

function incompleteHints(hints: readonly CompletionHint[], document: unknown): CompletionHint[] {
  return hints.filter((hint) => hint.required && !pointerExists(document, hint.pointer));
}
