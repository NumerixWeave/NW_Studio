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
  type ProjectedFieldState,
} from "../platform/field_state.ts";
import type { Diagnostic } from "../platform/api.generated.ts";
import { experimentalValues } from "../schema/experimental.ts";
import { classifySchema } from "../schema/schema_features.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { createField, decorateControl } from "../ui/components.ts";
import { askConfirmation } from "../ui/confirm_dialog.ts";
import {
  inferSchema,
  schemaAtPointer,
} from "../widgets/schema_at_pointer.ts";
import { mountFallbackEditor } from "../widgets/fallback_widget.ts";
import { setEnabled } from "../widgets/widget_host.ts";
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
import { isWithin, repeatedFields, showsWholeBlock } from "./page_fields.ts";
import { createMoreSection, placeField, type CompactView } from "../schema/compact_view.ts";

export interface BlockRenderOptions {
  document: unknown;
  uiState?: readonly UiStateRef[];
  catalogs?: readonly CatalogChoice[];
  knownWidgetIds?: ReadonlySet<string>;
  widgets?: WidgetRegistry;
  schema?: JsonSchema;
  diagnostics?: readonly Diagnostic[];
  notices?: readonly AuthoringNotice[];
  /** Current document, for fields whose value another field on the page has changed. */
  readDocument?: () => unknown;
  variantChoices?: Map<string, number>;
  /** Keep less important fields in closed sections; without it every field is in view. */
  compact?: CompactView;
  onFieldChange: (pointer: string, value: unknown) => void;
  onPatch?: (ops: JsonPatchOp[]) => void;
  onAction?: (actionId: string) => void;
}

interface MountedField {
  pointer: string;
  handle: Pick<WidgetHandle, "destroy" | "update">;
}

export interface PageRenderBinding {
  destroy(): void;
}

export function renderAuthoringPage(
  page: AuthoringPage,
  host: HTMLElement,
  options: BlockRenderOptions
): PageRenderBinding {
  const handles: MountedField[] = [];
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

  const shown = page.blocks
    .filter((block) => blockIsVisible(block, options.document, options.uiState))
    .flatMap((block) => block.fields)
    .filter((field) => fieldIsVisible(field, options.document, options.uiState));
  const repeated = options.compact ? repeatedFields(shown, options.schema) : new Set<AuthoringField>();
  for (const block of page.blocks) {
    if (!blockIsVisible(block, options.document, options.uiState)) continue;
    if (!BUILTIN_BLOCK_KINDS.has(block.kind)) {
      const notice = (options.notices ?? []).find((item) => item.blockId === block.id);
      if (notice) root.appendChild(renderNotice(notice));
      continue;
    }
    const group = renderFieldGroup(block, options, handles, repeated);
    hideRepeatedHeadings(group, page.title);
    root.appendChild(group);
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
      button.addEventListener("click", () => {
        const act = (): void => options.onAction?.(action.action_id);
        if (action.confirm) void askConfirmation(`${action.title}?`, action.title).then((agreed) => agreed && act());
        else act();
      });
      actions.appendChild(button);
    }
    root.appendChild(actions);
  }

  host.appendChild(root);
  return {
    destroy() {
      for (const { handle } of handles) handle.destroy();
      handles.length = 0;
    },
  };
}

export function renderFieldGroup(
  block: AuthoringBlock,
  options: BlockRenderOptions,
  handles: MountedField[] = [],
  repeated: ReadonlySet<AuthoringField> = new Set()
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

  const later: AuthoringField[] = [];
  for (const field of block.fields) {
    if (repeated.has(field) || !fieldIsVisible(field, options.document, options.uiState)) continue;
    if (staysInView(field, options)) section.appendChild(renderField(field, options, handles));
    else later.push(field);
  }
  if (options.compact && later.length > 0) {
    const more = createMoreSection(options.compact, `block:${block.id}`);
    for (const field of later) more.body.appendChild(renderField(field, options, handles));
    more.finish(later.length, later.filter((field) => hasProblem(field, options)).length);
    section.appendChild(more.root);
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

/** A page, its only block and the widget in it often have the same title; one of them is enough to see. */
function hideRepeatedHeadings(group: HTMLElement, pageTitle: string): void {
  const heading = group.querySelector<HTMLElement>(":scope > h3");
  const said = new Set([pageTitle, heading?.textContent ?? ""]);
  if (heading?.textContent === pageTitle) heading.classList.add("visually-hidden");
  for (const inner of group.querySelectorAll<HTMLElement>(".nw-widget-cards > h3")) {
    if (said.has(inner.textContent ?? "")) inner.classList.add("visually-hidden");
  }
}

function hasProblem(field: AuthoringField, options: BlockRenderOptions): boolean {
  return (options.diagnostics ?? []).some(
    (item) => item.severity === "error" && item.pointer != null && isWithin(item.pointer, field.pointer)
  );
}

function staysInView(field: AuthoringField, options: BlockRenderOptions): boolean {
  const view = options.compact;
  if (!view) return true;
  const key = `field:${field.pointer}:${field.widget?.name ?? ""}`;
  return (
    placeField(view, key, () => {
      if (field.exposure === "essential" || view.isEssential(field.pointer) || hasProblem(field, options)) return true;
      if (pointerExists(options.document, field.pointer)) return resolvePointer(options.document, field.pointer) !== null;
      // A common block keeps its title in view; its own fields wait inside it.
      return field.exposure === "common" && (field.widget !== null || showsWholeBlock(field, options.schema));
    }) === "main"
  );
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
  handles: MountedField[]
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
      diagnostics: options.diagnostics,
      onAction: options.onAction,
      variantChoices: options.variantChoices,
      compact: options.compact,
      idScope: idScope(handles),
      onPatch: (ops) => {
        emitScopedPatch(field.pointer, ops, options);
        refreshOverlapping(handles, mounted, options);
      },
    });
    const mounted: MountedField = { pointer: field.pointer, handle };
    handles.push(mounted);
    return wrap;
  }

  const typed = typedFieldSchema(field, options);
  if (typed !== null) {
    mountTypedField(wrap, field, typed, current, projected, options, handles);
    setEnabled(wrap, enabled, projected.readOnly);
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

function emitScopedPatch(fieldPointer: string, ops: JsonPatchOp[], options: BlockRenderOptions): void {
  const scoped = ops.map((op) => ({ ...op, path: scopeFieldPatch(fieldPointer, op.path) }));
  if (options.onPatch) {
    options.onPatch(scoped);
    return;
  }
  for (const op of scoped) {
    if (op.op === "replace" || op.op === "add") {
      options.onFieldChange(op.path, (op as { value: unknown }).value);
    }
  }
}

/** The schema of a field without a widget, or null when it says nothing about the value's type. */
function typedFieldSchema(field: AuthoringField, options: BlockRenderOptions): JsonSchema | null {
  const hasCatalog = options.catalogs?.some((item) => item.id === field.catalog_id && item.entries.length > 0);
  if (options.schema === undefined || (field.catalog_id && hasCatalog)) return null;
  let schema: JsonSchema;
  try {
    schema = schemaAtPointer(options.schema, field.pointer);
  } catch {
    return null;
  }
  if (typeof schema !== "object") return null;
  const kind = classifySchema(schema, "").kind;
  const isOptionalBlock = [...(schema.anyOf ?? []), ...(schema.oneOf ?? [])].length > 0;
  if (kind === "unsupported" || kind === "forbidden" || (kind === "json" && !isOptionalBlock)) return null;
  return field.description ? { ...schema, description: field.description } : schema;
}

function mountTypedField(
  wrap: HTMLElement,
  field: AuthoringField,
  schema: JsonSchema,
  current: unknown,
  projected: ProjectedFieldState,
  options: BlockRenderOptions,
  handles: MountedField[]
): void {
  const instance = mountFallbackEditor(wrap, {
    schema: typeof schema === "object" ? { ...schema, title: field.label } : schema,
    schemaRoot: options.schema,
    profile: {
      label: field.label,
      description: field.description,
      exposure: field.exposure,
      catalogId: field.catalog_id,
      extras: {},
    },
    value: current,
    field: toWidgetFieldState({ ...projected, pointer: field.pointer }),
    uiState: options.uiState,
    diagnostics: options.diagnostics,
    variantChoices: options.variantChoices,
    compact: options.compact,
    idScope: idScope(handles),
    onPatch: (ops) => {
      emitScopedPatch(field.pointer, ops, options);
      refreshOverlapping(handles, mounted, options);
    },
  });
  const mounted: MountedField = {
    pointer: field.pointer,
    handle: { destroy: () => instance.destroy(), update: (next) => instance.update?.(next) },
  };
  handles.push(mounted);
}

/** Fields mount in a fixed order, so the position names the same field in every render. */
function idScope(handles: readonly MountedField[]): string {
  return `field-${handles.length}-`;
}

/** A page may show a block and also single fields of it; each holds its own copy of the value. */
function refreshOverlapping(
  handles: readonly MountedField[],
  source: MountedField,
  options: BlockRenderOptions
): void {
  if (!options.readDocument) return;
  const document = options.readDocument();
  for (const field of handles) {
    if (field === source || !overlaps(field.pointer, source.pointer)) continue;
    const value = pointerExists(document, field.pointer) ? resolvePointer(document, field.pointer) : undefined;
    field.handle.update({ value });
  }
}

function overlaps(left: string, right: string): boolean {
  return left === right || left.startsWith(`${right}/`) || right.startsWith(`${left}/`);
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
    const schema = fieldSchema(options.schema, field.pointer, current);
    const markedValues = typeof schema === "object" ? experimentalValues(schema) : [];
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
      const experimental =
        optionState.kind === "experimental" ||
        catalog.entries.some((item) => item.experimental === true && item.value === entry.value) ||
        markedValues.some((value) => value === entry.value);
      const label = experimental ? `${entry.label} (experimental)` : entry.label;
      option.textContent =
        optionState.kind === "disabled" && optionState.reason ? `${label} — ${optionState.reason}` : label;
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
