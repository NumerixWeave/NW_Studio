/**
 * JSON Schema 2020-12 complete fallback editor.
 *
 * Render is observational: the caller's document is never mutated, and schema
 * `default` values are not written. User edits emit JSON Patch ops against
 * RFC 6901 pointers.
 */

import type { Diagnostic, UiStateRef } from "../platform/api.generated.ts";
import { cloneJson, jsonEqual, type JsonPatchOp } from "../platform/document_store.ts";
import { projectFieldState, projectOptionState } from "../platform/field_state.ts";
import type { FormState, ValidateResponse } from "../types.ts";
import {
  fitsVariant,
  inferVariant,
  isLiteralAllowed,
  tagOfVariant,
  type UnionSchema,
  type VariantInfo,
} from "./schema_union.ts";
import { decorateControl } from "../ui/components.ts";
import {
  classifySchema,
  emptyValueForKind,
  annotationUnit,
  type ClassifiedSchema,
} from "./schema_features.ts";
import {
  renderAddButton,
  renderBooleanControl,
  renderConstControl,
  renderEnumControl,
  renderExperimentalBadge,
  renderForbiddenControl,
  renderJsonControl,
  renderNullToggle,
  renderNumberControl,
  renderOptionalBlockField,
  renderRemoveButton,
  renderStringControl,
  renderUnsupportedControl,
  schemaLabel,
  type LeafControlOptions,
} from "./schema_controls.ts";
import {
  applyPatches,
  controlIdFromPointer,
  getAtPointer,
  joinPointer,
  messageIdFromPointer,
  parentPointer,
  parsePointer,
  patchesToRemove,
  patchesToSet,
  pointerAncestors,
} from "./schema_pointer.ts";
import {
  mergeSchemas,
  resolveSchema,
  type JsonSchema,
  type JsonSchemaObject,
  type ResolveResult,
} from "./schema_resolver.ts";
import { createMoreSection, forgetList, placeField, type CompactView, type MoreSection } from "./compact_view.ts";
import { experimentalValues, isExperimentalField } from "./experimental.ts";

const DEFAULT_DEBOUNCE_MS = 300;
/** Marks the variant last shown for a pointer, next to the user's own choices; no pointer starts like this. */
const SHOWN_VARIANT = "shown:";

export interface SchemaEditorOptions {
  schema: JsonSchema;
  /** Root document schema used to resolve local references from a mounted subschema. */
  rootSchema?: JsonSchema;
  document: unknown;
  /**
   * Pointer of `document` inside the whole configuration. Controls carry whole-configuration
   * pointers, so ids stay unique on a page and provider states and errors find their field.
   * Patches stay relative to `document`.
   */
  basePointer?: string;
  /** Prefix that keeps element ids unique when a page shows the same field twice. */
  idScope?: string;
  /**
   * Variant the user picked per union pointer. The owner of the page keeps it, because the
   * editor is mounted again after every evaluation.
   */
  variantChoices?: Map<string, number>;
  /** Keep less important fields in closed sections; without it every field is in view. */
  compact?: CompactView;
  container: HTMLElement;
  diagnostics?: Diagnostic[];
  uiState?: readonly UiStateRef[];
  onPatch?: (ops: JsonPatchOp[]) => void;
  onStateChange?: (pointer: string, value: unknown) => void;
  debounceMs?: number;
  validate?: (config: FormState) => Promise<ValidateResponse>;
  onValidated?: (response: ValidateResponse) => void;
  validateOnChange?: boolean;
}

export interface SchemaEditorBinding {
  pathIndex: Map<string, HTMLElement>;
  applyDiagnostics(diagnostics: Diagnostic[]): Diagnostic[];
  unboundIssues(): Diagnostic[];
  scheduleValidate(): void;
  workingCopy(): unknown;
  /** Show a value that was changed elsewhere; undefined means absent. */
  setValue(value: unknown): void;
}

interface RenderCtx {
  required: boolean;
  readOnly: boolean;
  renderStack: string[];
  refStack: string[];
  skipProperties?: Set<string>;
  bare?: boolean;
}

export function renderSchemaEditor(options: SchemaEditorOptions): SchemaEditorBinding {
  const schemaRoot = options.rootSchema ?? options.schema;
  const original = options.document;
  const originalSnapshot = cloneJson(original);
  const base = options.basePointer ?? "";
  let working = placeAt(base, cloneJson(original));
  const pathIndex = new Map<string, HTMLElement>();
  const chosenVariants = options.variantChoices ?? new Map<string, number>();
  const variantInfo = new WeakMap<JsonSchemaObject, VariantInfo>();
  let unbound: Diagnostic[] = [];
  const debounceMs = options.debounceMs ?? DEFAULT_DEBOUNCE_MS;
  const validateOnChange = options.validateOnChange ?? Boolean(options.validate);
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;

  const binding: SchemaEditorBinding = {
    pathIndex,
    applyDiagnostics,
    unboundIssues: () => unbound,
    scheduleValidate,
    workingCopy: () => getAtPointer(working, base).value,
    setValue: (value) => {
      working = placeAt(base, cloneJson(value));
      rebuild();
    },
  };

  function scheduleValidate(): void {
    if (!validateOnChange || !options.validate) return;
    if (debounceTimer !== null) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      void runValidate();
    }, debounceMs);
  }

  async function runValidate(): Promise<void> {
    if (!options.validate) return;
    const value = getAtPointer(working, base).value;
    const config =
      value !== null && typeof value === "object" && !Array.isArray(value) ? (value as FormState) : {};
    try {
      const response = await options.validate(config);
      options.onValidated?.(response);
    } catch (err) {
      console.error("[schema_editor] validate failed:", err);
    }
  }

  function commit(ops: JsonPatchOp[], pointer: string, value: unknown): void {
    if (ops.length === 0) return;
    working = applyPatches(working, ops);
    options.onPatch?.(ops.map((op) => ({ ...op, path: op.path.slice(base.length) })));
    options.onStateChange?.(pointer.slice(base.length), value as never);
    if (!jsonEqual(original, originalSnapshot)) {
      throw new Error("schema editor mutated the input document");
    }
    scheduleValidate();
  }

  function onSet(pointer: string, value: unknown): void {
    const parent = parentPointer(pointer);
    if (parent !== null) {
      const tokens = parsePointer(pointer);
      const last = tokens[tokens.length - 1];
      const parentEl = pathIndex.get(parent);
      const kind = parentEl?.getAttribute("data-schema-kind");
      if (last !== undefined && (kind === "array" || kind === "tuple")) {
        const next = currentArray(parent);
        const index = Number(last);
        if (Number.isInteger(index) && index >= 0) {
          while (next.length <= index) next.push(null);
          next[index] = value;
          commit(patchesToSet(working, parent, next), pointer, value);
          return;
        }
      }
    }
    commit(patchesToSet(working, pointer, value), pointer, value);
  }

  function onRemove(pointer: string): void {
    if (pointer === "") {
      commit(patchesToSet(working, "", null), pointer, null);
      return;
    }
    commit(patchesToRemove(working, pointer), pointer, undefined);
  }

  function isListItem(pointer: string): boolean {
    const parent = parentPointer(pointer);
    return parent !== null && Array.isArray(getAtPointer(working, parent).value);
  }

  function leafOptions(
    pointer: string,
    schema: JsonSchemaObject,
    value: { exists: boolean; value: unknown },
    ctx: RenderCtx,
    fallbackLabel: string
  ): LeafControlOptions {
    const projected = projectFieldState(options.uiState, pointer, {
      readOnly: ctx.readOnly || schema.readOnly === true,
      required: ctx.required,
    });
    return {
      pointer,
      idScope: options.idScope,
      label: labelAt(pointer, schema, fallbackLabel),
      required: ctx.required,
      readOnly: projected.readOnly,
      enabled: projected.enabled,
      deprecated: schema.deprecated === true,
      description: schema.description,
      unit: annotationUnit(schema),
      examples: schema.examples,
      defaultValue: schema.default,
      format: schema.format,
      nullable: false,
      value: value.value,
      valueExists: value.exists,
      pathIndex,
      onSet,
      onRemove: (target) => {
        // Taking an element out of a list would move the elements after it to other fields.
        if (isListItem(target)) onSet(target, null);
        else onRemove(target);
      },
      reason: projected.reason,
      maturity: projected.maturity ?? (isExperimentalField(schema) ? "experimental" : null),
      fieldState: projected.state,
      choices: options.compact?.choicesOf(pointer),
      optionStateFor: (optionValue) => {
        const state = projectOptionState(options.uiState, pointer, optionValue);
        const marked = experimentalValues(schema).some((entry) => Object.is(entry, optionValue));
        return marked && state.kind === "enabled" ? { ...state, kind: "experimental" } : state;
      },
    };
  }

  function labelAt(pointer: string, schema: JsonSchemaObject, fallbackLabel: string): string {
    const given = pointer === base ? undefined : options.compact?.labelOf(pointer);
    return given ?? schemaLabel(schema, fallbackLabel);
  }

  function controlIdSafe(pointer: string): string {
    return `${options.idScope ?? ""}${controlIdFromPointer(pointer)}`;
  }

  function dropIndex(prefix: string): void {
    for (const key of [...pathIndex.keys()]) {
      if (key === prefix || (prefix !== "" && key.startsWith(`${prefix}/`))) {
        pathIndex.delete(key);
      }
    }
  }

  function asObjectSchema(schema: JsonSchema): JsonSchemaObject {
    return typeof schema === "object" && schema !== null ? schema : {};
  }

  function renderNode(
    schema: JsonSchema,
    schemaPointer: string,
    valuePointer: string,
    parent: HTMLElement,
    ctx: RenderCtx,
    fallbackLabel: string
  ): void {
    const resolved = resolveOptionalBlock(
      resolveSchema(schemaRoot, schema, { schemaPointer, refStack: ctx.refStack }),
      ctx.refStack
    );
    if (resolved.issues.length > 0) {
      parent.appendChild(renderUnsupportedControl(valuePointer, resolved.issues, pathIndex));
      return;
    }

    const identity = resolved.targetPointer || schemaPointer;
    const found = getAtPointer(working, valuePointer);
    if (resolved.recursive && ctx.renderStack.includes(identity) && !found.exists) {
      const stub = document.createElement("div");
      stub.className = "nw-field";
      stub.setAttribute("data-schema-kind", "recursive");
      stub.setAttribute("data-pointer", valuePointer);
      const add = renderAddButton(`Add ${fallbackLabel}`, () => {
        onSet(valuePointer, {});
        rebuild();
      });
      stub.appendChild(add);
      parent.appendChild(stub);
      pathIndex.set(valuePointer, add);
      return;
    }

    const shown = withoutTypeName(resolved.schema, identity);
    const classified = classify(shown, identity);
    const nextCtx: RenderCtx = {
      ...ctx,
      readOnly: ctx.readOnly || (asObjectSchema(resolved.schema).readOnly === true),
      renderStack: identity ? [...ctx.renderStack, identity] : ctx.renderStack,
      refStack: identity ? [...ctx.refStack, identity] : ctx.refStack,
    };
    renderClassified(classified, shown, identity, valuePointer, parent, nextCtx, fallbackLabel);
  }

  /**
   * `Block | null` holds a reference that must be resolved before the block can be shown as
   * fields. The label then falls back to the field name, not the name of the block's type.
   */
  function resolveOptionalBlock(resolved: ResolveResult, refStack: string[]): ResolveResult {
    const outer = resolved.schema;
    if (resolved.issues.length > 0 || typeof outer !== "object" || outer.discriminator) return resolved;
    const key = Array.isArray(outer.anyOf) ? "anyOf" : "oneOf";
    const arms = outer[key] ?? [];
    const blocks = arms.filter((arm) => !(typeof arm === "object" && arm.type === "null"));
    const block = blocks[0];
    if (blocks.length !== 1 || typeof block !== "object" || typeof block.$ref !== "string") return resolved;
    const inner = resolveSchema(schemaRoot, block, {
      schemaPointer: `${resolved.targetPointer}/${key}/${arms.indexOf(block)}`,
      refStack,
    });
    if (inner.issues.length > 0) return inner;
    const { [key]: _arms, ...siblings } = outer;
    const merged = mergeSchemas(inner.schema, siblings);
    if (typeof merged !== "object") return resolved;
    const { title: _typeName, ...rest } = merged;
    return {
      ...inner,
      schema: {
        ...rest,
        ...(outer.title ? { title: outer.title } : {}),
        ...(arms.length > blocks.length ? { nullable: true } : {}),
      },
      recursive: resolved.recursive || inner.recursive,
    };
  }

  function renderClassified(
    classified: ClassifiedSchema,
    schema: JsonSchema,
    schemaPointer: string,
    valuePointer: string,
    parent: HTMLElement,
    ctx: RenderCtx,
    fallbackLabel: string
  ): void {
    const obj = asObjectSchema(schema);
    const found = getAtPointer(working, valuePointer);

    if (classified.kind === "unsupported") {
      parent.appendChild(renderUnsupportedControl(valuePointer, classified.issues, pathIndex));
      return;
    }
    if (classified.kind === "forbidden") {
      parent.appendChild(renderForbiddenControl(valuePointer, pathIndex));
      return;
    }

    if (classified.nullable && classified.kind !== "scalar") {
      if (isContainer(classified) && (obj.default === undefined || obj.default === null)) {
        renderOptionalContainer(classified, obj, schemaPointer, valuePointer, parent, ctx, fallbackLabel);
        return;
      }
      const wrapOpts = leafOptions(valuePointer, obj, found, ctx, fallbackLabel);
      wrapOpts.nullable = true;
      parent.appendChild(
        renderNullToggle(wrapOpts, () => {
          const inner = document.createElement("div");
          renderClassified(
            { ...classified, nullable: false } as ClassifiedSchema,
            schema,
            schemaPointer,
            valuePointer,
            inner,
            ctx,
            fallbackLabel
          );
          return inner;
        })
      );
      return;
    }

    switch (classified.kind) {
      case "const":
        parent.appendChild(renderConstControl(leafOptions(valuePointer, obj, found, ctx, fallbackLabel), classified.value));
        return;
      case "enum":
        parent.appendChild(renderEnumControl(leafOptions(valuePointer, obj, found, ctx, fallbackLabel), classified.values));
        return;
      case "json":
        parent.appendChild(renderJsonControl(leafOptions(valuePointer, obj, found, ctx, fallbackLabel)));
        return;
      case "scalar":
        renderScalar(classified, obj, valuePointer, parent, ctx, fallbackLabel, found);
        return;
      case "object":
        parent.appendChild(renderObject(classified, obj, schemaPointer, valuePointer, ctx, fallbackLabel));
        return;
      case "map":
        parent.appendChild(renderMap(classified, obj, schemaPointer, valuePointer, ctx, fallbackLabel));
        return;
      case "array":
        parent.appendChild(renderArray(classified, obj, schemaPointer, valuePointer, ctx, fallbackLabel));
        return;
      case "tuple":
        parent.appendChild(renderTuple(classified, obj, schemaPointer, valuePointer, ctx, fallbackLabel));
        return;
      case "union":
        parent.appendChild(renderUnion(classified, obj, schemaPointer, valuePointer, ctx, fallbackLabel));
        return;
      default:
        parent.appendChild(renderJsonControl(leafOptions(valuePointer, obj, found, ctx, fallbackLabel)));
    }
  }

  /** A block that may be left out: "Add" creates it, "Remove" takes it out of the document. */
  function renderOptionalContainer(
    classified: ClassifiedSchema,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    parent: HTMLElement,
    ctx: RenderCtx,
    fallbackLabel: string
  ): void {
    const found = getAtPointer(working, valuePointer);
    const present = found.value !== null && found.value !== undefined;
    const label = labelAt(valuePointer, obj, fallbackLabel);
    if (!present && classified.kind === "object") {
      const opts = leafOptions(valuePointer, obj, found, ctx, fallbackLabel);
      const add = renderAddButton(`Add ${label}`, () => {
        if (opts.readOnly || opts.enabled === false) return;
        onSet(valuePointer, {});
        rebuild();
        const first = pathIndex.get(valuePointer)?.querySelector<HTMLElement>("input, select, textarea");
        const more = first?.closest<HTMLDetailsElement>("details.nw-more");
        if (more) more.open = true;
        first?.focus();
      });
      add.setAttribute("data-add-block", valuePointer);
      add.disabled = opts.readOnly || opts.enabled === false;
      const field = renderOptionalBlockField(opts, add);
      parent.appendChild(field);
      return;
    }
    const host = document.createElement("div");
    renderClassified(
      { ...classified, nullable: false } as ClassifiedSchema,
      obj,
      schemaPointer,
      valuePointer,
      host,
      ctx,
      fallbackLabel
    );
    if (present) {
      const remove = renderRemoveButton(() => {
        if (ctx.readOnly) return;
        onRemove(valuePointer);
        rebuild();
        pathIndex.get(valuePointer)?.focus();
      });
      remove.setAttribute("data-remove-block", valuePointer);
      remove.setAttribute("aria-label", `Remove ${label}`);
      remove.disabled = ctx.readOnly;
      const fieldset = host.querySelector("fieldset");
      const legend = fieldset?.querySelector(":scope > legend");
      if (legend) legend.after(remove);
      else host.prepend(remove);
    }
    parent.append(...host.childNodes);
  }

  function renderScalar(
    classified: Extract<ClassifiedSchema, { kind: "scalar" }>,
    obj: JsonSchemaObject,
    valuePointer: string,
    parent: HTMLElement,
    ctx: RenderCtx,
    fallbackLabel: string,
    found: { exists: boolean; value: unknown }
  ): void {
    const opts = leafOptions(valuePointer, obj, found, ctx, fallbackLabel);
    opts.nullable = classified.nullable;
    const inner = (): HTMLElement => {
      switch (classified.type) {
        case "boolean":
          return renderBooleanControl(opts);
        case "integer":
          return renderNumberControl(opts, true, classified.number ?? {});
        case "number":
          return renderNumberControl(opts, false, classified.number ?? {});
        case "null": {
          const out = renderConstControl(opts, null);
          return out;
        }
        default:
          if (opts.choices) return renderEnumControl(opts, withCurrent(opts.choices.map((entry) => entry.value), opts.value));
          return renderStringControl({ ...opts, format: classified.string?.format ?? opts.format });
      }
    };
    if (classified.nullable && classified.type !== "null") {
      parent.appendChild(renderNullToggle(opts, inner));
      return;
    }
    parent.appendChild(inner());
  }

  function makeFieldset(
    pointer: string,
    legendText: string,
    kind: string,
    schema: JsonSchemaObject
  ): HTMLFieldSetElement {
    const fieldset = document.createElement("fieldset");
    fieldset.className = "form-group form-object nw-fieldset schema-object";
    fieldset.setAttribute("data-pointer", pointer);
    fieldset.setAttribute("data-group-path", pointer.replace(/^\//, ""));
    fieldset.setAttribute("data-schema-kind", kind);
    const legend = document.createElement("legend");
    legend.textContent = legendText;
    const projected = projectFieldState(options.uiState, pointer);
    if (isExperimentalField(schema) || projected.maturity === "experimental") {
      legend.appendChild(renderExperimentalBadge());
      fieldset.setAttribute("data-field-maturity", "experimental");
    }
    fieldset.appendChild(legend);
    if (schema.description) {
      const hint = document.createElement("p");
      hint.className = "nw-field__hint";
      hint.id = controlIdSafe(`${pointer}-hint`);
      hint.textContent = schema.description;
      fieldset.setAttribute("aria-describedby", hint.id);
      fieldset.appendChild(hint);
    }
    pathIndex.set(pointer, fieldset);
    return fieldset;
  }

  function renderObject(
    classified: Extract<ClassifiedSchema, { kind: "object" }>,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string
  ): HTMLElement {
    const fieldset = ctx.bare
      ? (() => {
          const host = document.createElement("div");
          host.className = "schema-object-bare";
          host.setAttribute("data-schema-kind", "object");
          return host;
        })()
      : makeFieldset(valuePointer, labelAt(valuePointer, obj, fallbackLabel), "object", obj);
    const required = new Set(classified.required);
    const skip = ctx.skipProperties ?? new Set<string>();
    const more: { section: MoreSection | null; pointers: string[] } = { section: null, pointers: [] };
    for (const [name, childSchema] of Object.entries(classified.properties)) {
      if (skip.has(name)) continue;
      const childPointer = joinPointer(valuePointer, name);
      let host: HTMLElement = fieldset;
      if (options.compact && !staysInView(options.compact, childPointer, childSchema, required.has(name))) {
        more.section ??= createMoreSection(options.compact, valuePointer);
        more.pointers.push(childPointer);
        host = more.section.body;
      }
      renderNode(
        childSchema,
        `${schemaPointer}/properties/${encodeToken(name)}`,
        childPointer,
        host,
        {
          ...ctx,
          required: required.has(name),
          skipProperties: undefined,
          bare: false,
        },
        name
      );
    }

    const value = getAtPointer(working, valuePointer);
    const extraKeys =
      value.exists && value.value !== null && typeof value.value === "object" && !Array.isArray(value.value)
        ? Object.keys(value.value as Record<string, unknown>).filter((k) => !(k in classified.properties))
        : [];
    if (extraKeys.length > 0) {
      for (const key of extraKeys) {
        const additional = classified.additional;
        if (additional === false) {
          const row = document.createElement("div");
          row.className = "nw-field";
          row.textContent = `Unexpected property ${key}`;
          const remove = renderRemoveButton(() => {
            onRemove(joinPointer(valuePointer, key));
            rebuild();
          });
          row.appendChild(remove);
          fieldset.appendChild(row);
          continue;
        }
        const childSchema: JsonSchema = additional === true ? true : additional;
        renderNode(childSchema, `${schemaPointer}/additionalProperties`, joinPointer(valuePointer, key), fieldset, {
          ...ctx,
          required: false,
        }, key);
      }
    }
    if (more.section) {
      more.section.finish(more.pointers.length, more.pointers.filter(hasProblem).length);
      fieldset.appendChild(more.section.root);
    }
    return fieldset;
  }

  function hasProblem(pointer: string): boolean {
    return (options.diagnostics ?? []).some(
      (item) =>
        item.severity === "error" && (item.pointer === pointer || item.pointer?.startsWith(`${pointer}/`) === true)
    );
  }

  function staysInView(view: CompactView, pointer: string, schema: JsonSchema, required: boolean): boolean {
    return (
      placeField(view, pointer, () => {
        if (required || hasProblem(pointer)) return true;
        const found = getAtPointer(working, pointer);
        if (found.exists) return found.value !== null;
        // An absent block is an offer to add something, which can wait.
        return view.isEssential(pointer) && !isBlock(schema);
      }) === "main"
    );
  }

  function isBlock(schema: JsonSchema): boolean {
    const resolved = resolveOptionalBlock(resolveSchema(schemaRoot, schema, { schemaPointer: "" }), []);
    return isContainer(classifySchema(resolved.schema, resolved.targetPointer));
  }

  function currentObject(pointer: string): Record<string, unknown> {
    const found = getAtPointer(working, pointer);
    if (found.exists && found.value !== null && typeof found.value === "object" && !Array.isArray(found.value)) {
      return { ...(found.value as Record<string, unknown>) };
    }
    return {};
  }

  function currentArray(pointer: string): unknown[] {
    const found = getAtPointer(working, pointer);
    return found.exists && Array.isArray(found.value) ? found.value.slice() : [];
  }

  function renderMap(
    classified: Extract<ClassifiedSchema, { kind: "map" }>,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string
  ): HTMLElement {
    const fieldset = makeFieldset(valuePointer, labelAt(valuePointer, obj, fallbackLabel), "map", obj);
    const entries = currentObject(valuePointer);
    const keys = Object.keys(entries);
    const rows = document.createElement("div");
    rows.className = "schema-map-rows";
    fieldset.appendChild(rows);

    for (const key of keys) {
      const row = document.createElement("div");
      row.className = "schema-map-row form-array-row";
      const keyId = `${valuePointer}/${key}-key`;
      const keyLabel = document.createElement("label");
      keyLabel.textContent = "Key";
      const keyInput = document.createElement("input");
      keyInput.type = "text";
      keyInput.id = controlIdSafe(keyId);
      keyInput.value = key;
      decorateControl(keyInput);
      if (classified.keyPattern) keyInput.pattern = classified.keyPattern;
      keyLabel.htmlFor = keyInput.id;
      keyInput.addEventListener("change", () => {
        const nextKey = keyInput.value;
        const next = currentObject(valuePointer);
        const taken = nextKey !== key && Object.prototype.hasOwnProperty.call(next, nextKey);
        keyInput.setAttribute("aria-invalid", String(taken));
        keyInput.title = taken ? `The key ${nextKey} is already in use.` : "";
        if (taken || !nextKey || nextKey === key) return;
        const value = next[key];
        delete next[key];
        next[nextKey] = value;
        onSet(valuePointer, next);
        rebuild();
      });
      row.append(keyLabel, keyInput);
      const remove = renderRemoveButton(() => {
        onRemove(joinPointer(valuePointer, key));
        rebuild();
      });
      remove.setAttribute("data-remove-map-key", joinPointer(valuePointer, key));
      row.appendChild(remove);
      renderNode(classified.values, `${schemaPointer}/additionalProperties`, joinPointer(valuePointer, key), row, {
        ...ctx,
        required: false,
      }, "Value");
      rows.appendChild(row);
    }

    const adder = document.createElement("div");
    adder.className = "schema-map-add";
    const addLabel = document.createElement("label");
    addLabel.textContent = "New key";
    const addInput = document.createElement("input");
    addInput.type = "text";
    decorateControl(addInput);
    addInput.id = controlIdSafe(`${valuePointer}-new-key`);
    addLabel.htmlFor = addInput.id;
    const addBtn = renderAddButton("Add entry", () => {
      const key = addInput.value.trim();
      if (!key) return;
      const next = currentObject(valuePointer);
      if (Object.prototype.hasOwnProperty.call(next, key)) return;
      next[key] = emptyValueForKind(describeVariant(classified.values).kind);
      onSet(valuePointer, next);
      rebuild();
    });
    addBtn.setAttribute("data-add-map-entry", valuePointer);
    adder.append(addLabel, addInput, addBtn);
    fieldset.appendChild(adder);
    return fieldset;
  }

  function renderArray(
    classified: Extract<ClassifiedSchema, { kind: "array" }>,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string
  ): HTMLElement {
    const fieldset = makeFieldset(valuePointer, labelAt(valuePointer, obj, fallbackLabel), "array", obj);
    const rows = document.createElement("div");
    rows.className = "form-array-rows";
    fieldset.appendChild(rows);
    const items = currentArray(valuePointer);
    items.forEach((_item, index) => {
      const row = document.createElement("div");
      row.className = "form-array-row";
      row.setAttribute("data-array-row", joinPointer(valuePointer, String(index)));
      const remove = renderRemoveButton(() => {
        const next = currentArray(valuePointer);
        next.splice(index, 1);
        forgetList(options.compact, valuePointer);
        if (next.length === 0 && !isListItem(valuePointer)) onRemove(valuePointer);
        else onSet(valuePointer, next);
        rebuild();
      });
      remove.setAttribute("data-remove-row", joinPointer(valuePointer, String(index)));
      row.appendChild(remove);
      renderNode(classified.items, `${schemaPointer}/items`, joinPointer(valuePointer, String(index)), row, {
        ...ctx,
        required: false,
      }, isScalarKind(describeVariant(classified.items).kind) ? String(index) : `${labelAt(valuePointer, obj, fallbackLabel)} ${index + 1}`);
      rows.appendChild(row);
    });
    const add = renderAddButton("Add", () => {
      const next = currentArray(valuePointer);
      next.push(emptyValueForKind(describeVariant(classified.items).kind));
      onSet(valuePointer, next);
      rebuild();
    });
    add.setAttribute("data-add-row", valuePointer);
    if (classified.maxItems !== undefined && items.length >= classified.maxItems) add.disabled = true;
    fieldset.appendChild(add);
    return fieldset;
  }

  function renderTuple(
    classified: Extract<ClassifiedSchema, { kind: "tuple" }>,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string
  ): HTMLElement {
    const fieldset = makeFieldset(valuePointer, labelAt(valuePointer, obj, fallbackLabel), "tuple", obj);
    classified.prefix.forEach((itemSchema, index) => {
      renderNode(itemSchema, `${schemaPointer}/prefixItems/${index}`, joinPointer(valuePointer, String(index)), fieldset, {
        ...ctx,
        required: true,
      }, `Item ${index}`);
    });
    const items = currentArray(valuePointer);
    if (classified.rest !== false) {
      for (let index = classified.prefix.length; index < items.length; index += 1) {
        renderNode(classified.rest, `${schemaPointer}/items`, joinPointer(valuePointer, String(index)), fieldset, {
          ...ctx,
          required: false,
        }, `Item ${index}`);
      }
      const add = renderAddButton("Add", () => {
        const next = currentArray(valuePointer);
        while (next.length < classified.prefix.length) next.push(null);
        next.push(emptyValueForKind(describeVariant(classified.rest as JsonSchema).kind));
        onSet(valuePointer, next);
        rebuild();
      });
      add.setAttribute("data-add-row", valuePointer);
      fieldset.appendChild(add);
    }
    return fieldset;
  }

  /** `classifySchema` with the variants of a union resolved, so references count by their target. */
  function classify(schema: JsonSchema, schemaPointer: string): ClassifiedSchema {
    const classified = classifySchema(schema, schemaPointer);
    if (classified.kind !== "union") return classified;
    const scalar = classified.variants.every((variant) => isScalarKind(describeVariant(variant).kind));
    return { ...classified, scalar };
  }

  function describeVariant(authored: JsonSchema): VariantInfo {
    const known = typeof authored === "object" ? variantInfo.get(authored) : undefined;
    if (known) return known;
    const resolved = resolveSchema(schemaRoot, authored, { schemaPointer: "" });
    const info: VariantInfo = {
      authored,
      schema: asObjectSchema(resolved.schema),
      kind: classifySchema(resolved.schema, resolved.targetPointer),
    };
    if (typeof authored === "object") variantInfo.set(authored, info);
    return info;
  }

  function variantTitle(variant: VariantInfo, index: number): string {
    const { schema, kind } = variant;
    if (schema.title) return schema.title;
    if (Object.prototype.hasOwnProperty.call(schema, "const")) return String(schema.const);
    if (Array.isArray(schema.enum) && schema.enum.length === 1) return String(schema.enum[0]);
    if (kind.kind === "scalar") return kind.type === "string" ? "text" : kind.type;
    if (kind.kind === "tuple") return `list of ${kind.prefix.length}`;
    if (kind.kind === "array") {
      const inner = describeVariant(kind.items);
      return inner.kind.kind === "scalar" || inner.schema.title ? `list of ${variantTitle(inner, 0)}` : "list of lists";
    }
    if (kind.kind === "map") return "free entries";
    return `Variant ${index + 1}`;
  }

  function renderUnion(
    classified: Extract<ClassifiedSchema, { kind: "union" }>,
    obj: JsonSchemaObject,
    schemaPointer: string,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string
  ): HTMLElement {
    const found = getAtPointer(working, valuePointer);
    if (classified.scalar) {
      if (found.value !== null && typeof found.value === "object") {
        // A text control would replace the whole value with the first character typed.
        return renderJsonControl(leafOptions(valuePointer, obj, found, ctx, fallbackLabel));
      }
      return renderScalarUnion(classified, obj, valuePointer, ctx, fallbackLabel, found);
    }
    const fieldset = makeFieldset(valuePointer, labelAt(valuePointer, obj, fallbackLabel), "union", obj);
    const selectId = `${valuePointer}-variant`;
    const label = document.createElement("label");
    label.textContent = classified.discriminator?.propertyName ?? "Variant";
    const select = document.createElement("select");
    select.id = controlIdSafe(selectId);
    label.htmlFor = select.id;
    select.setAttribute("data-union-tag", valuePointer);
    const variants = classified.variants.map(describeVariant);
    const current = found.exists ? found.value : undefined;
    // A value that is cleared while it is edited keeps the control it was shown with.
    const shownKey = `${SHOWN_VARIANT}${valuePointer}`;
    const chosen = chosenVariants.get(valuePointer) ?? (current == null ? chosenVariants.get(shownKey) : undefined);
    const inferred = inferVariant(classified, variants, current, chosen, describeVariant);
    if (current != null && inferred >= 0) chosenVariants.set(shownKey, inferred);
    if (inferred < 0) {
      const placeholder = document.createElement("option");
      placeholder.value = "";
      placeholder.textContent = "— select —";
      placeholder.disabled = true;
      placeholder.selected = true;
      select.appendChild(placeholder);
    }
    variants.forEach((variant, index) => {
      const opt = document.createElement("option");
      opt.value = String(index);
      opt.textContent = variantTitle(variant, index);
      select.appendChild(opt);
    });
    if (inferred >= 0) select.value = String(inferred);
    if (classified.discriminator) {
      const discPointer = joinPointer(valuePointer, classified.discriminator.propertyName);
      select.setAttribute("data-pointer", discPointer);
      pathIndex.set(discPointer, select);
    }
    label.appendChild(select);
    fieldset.appendChild(label);
    const host = document.createElement("div");
    host.className = "form-union-variant";
    fieldset.appendChild(host);

    const paint = (index: number): void => {
      host.replaceChildren();
      const variant = classified.variants[index];
      if (variant === undefined) return;
      const skip = new Set<string>();
      if (classified.discriminator) skip.add(classified.discriminator.propertyName);
      renderNode(variant, `${schemaPointer}/${classified.mode}/${index}`, valuePointer, host, {
        ...ctx,
        skipProperties: skip,
        bare: true,
      }, fallbackLabel);
    };

    select.addEventListener("change", () => {
      const index = Number(select.value);
      const target = variants[index];
      if (!Number.isInteger(index) || !target) return;
      chosenVariants.set(valuePointer, index);
      const held = getAtPointer(working, valuePointer);
      const isObject = target.kind.kind === "object" || target.kind.kind === "map";
      if (isObject) {
        onSet(valuePointer, objectForVariant(classified, variants, index, currentObject(valuePointer)));
      } else if (!held.exists || !fitsVariant(target, held.value, describeVariant)) {
        const empty = emptyValueForKind(target.kind);
        // Without an empty value of this type, the document changes only when the user enters one.
        if (empty === null) {
          paint(index);
          return;
        }
        onSet(valuePointer, empty);
      }
      rebuild();
    });

    if (inferred >= 0) paint(inferred);
    return fieldset;
  }

  /**
   * Keep what the new variant also has and accepts, drop keys that only other variants have, and set
   * the tag and every required value that the schema fixes: a form shows those but nobody can enter them.
   */
  function objectForVariant(
    classified: UnionSchema,
    variants: readonly VariantInfo[],
    index: number,
    current: Record<string, unknown>
  ): Record<string, unknown> {
    const target = variants[index]?.schema;
    const kept = target?.properties ?? {};
    const next = { ...current };
    for (const variant of variants) {
      for (const name of Object.keys(variant.schema.properties ?? {})) {
        const own = Object.prototype.hasOwnProperty.call(kept, name) ? kept[name] : undefined;
        if (own === undefined) delete next[name];
        else if (name in next && !isLiteralAllowed(describeVariant(own).kind, next[name])) delete next[name];
      }
    }
    for (const name of target?.required ?? []) {
      const own = Object.prototype.hasOwnProperty.call(kept, name) ? kept[name] : undefined;
      const kind = own === undefined ? undefined : describeVariant(own).kind;
      if (kind?.kind === "const") next[name] = kind.value;
    }
    if (classified.discriminator) {
      next[classified.discriminator.propertyName] = tagOfVariant(classified, variants, index);
    }
    return next;
  }

  function renderScalarUnion(
    classified: Extract<ClassifiedSchema, { kind: "union" }>,
    obj: JsonSchemaObject,
    valuePointer: string,
    ctx: RenderCtx,
    fallbackLabel: string,
    found: { exists: boolean; value: unknown }
  ): HTMLElement {
    const literals: string[] = [];
    let hasNumber = false;
    for (const variant of classified.variants) {
      const vs = resolveSchema(schemaRoot, variant, { schemaPointer: "" });
      const cls = classifySchema(vs.schema, vs.targetPointer);
      if (cls.kind === "const") literals.push(String(cls.value));
      if (cls.kind === "enum") literals.push(...cls.values.map((v) => String(v)));
      if (cls.kind === "scalar" && (cls.type === "number" || cls.type === "integer")) hasNumber = true;
    }
    const opts = leafOptions(valuePointer, obj, found, ctx, fallbackLabel);
    opts.onSet = (_pointer, rawValue) => {
      const raw = String(rawValue ?? "").trim();
      if (raw === "") {
        opts.onRemove(valuePointer);
        return;
      }
      if (literals.includes(raw)) {
        onSet(valuePointer, raw);
        return;
      }
      if (hasNumber) {
        const n = Number(raw);
        onSet(valuePointer, Number.isNaN(n) ? raw : n);
        return;
      }
      onSet(valuePointer, raw);
    };
    const root = renderStringControl(opts);
    const real = root.querySelector<HTMLInputElement>("input")!;
    real.setAttribute("data-union-scalar", "true");
    real.placeholder = hasNumber
      ? `number or ${literals.map((l) => `'${l}'`).join("/")}`
      : literals.join(" | ");
    return root;
  }

  function rebuild(): void {
    dropIndex("");
    pathIndex.clear();
    options.container.replaceChildren();
    const unboundHost = document.createElement("div");
    unboundHost.setAttribute("data-schema-unbound-issues", "");
    unboundHost.hidden = unbound.length === 0;
    options.container.appendChild(unboundHost);
    renderNode(options.schema, "", base, options.container, {
      required: false,
      readOnly: false,
      renderStack: [],
      refStack: [],
    }, asObjectSchema(options.schema).title ?? "Document");
    paintUnbound(unboundHost);
    if (!jsonEqual(original, originalSnapshot)) {
      throw new Error("schema editor mutated the input document");
    }
  }

  function paintUnbound(host: HTMLElement): void {
    host.replaceChildren();
    if (unbound.length === 0) {
      host.hidden = true;
      return;
    }
    host.hidden = false;
    host.setAttribute("role", "status");
    const heading = document.createElement("h3");
    heading.textContent = "Unbound issues";
    host.appendChild(heading);
    const list = document.createElement("ul");
    for (const issue of unbound) {
      const li = document.createElement("li");
      li.textContent = `${issue.pointer || "/"}: ${issue.message}`;
      list.appendChild(li);
    }
    host.appendChild(list);
  }

  function bindNearest(pointer: string): HTMLElement | undefined {
    const normalized = pointer === "/" ? "" : pointer;
    for (const candidate of pointerAncestors(normalized)) {
      if (candidate === "" && normalized !== "") continue;
      const el = pathIndex.get(candidate);
      if (el) return el;
    }
    if (normalized === "") return pathIndex.get("");
    return undefined;
  }

  function applyDiagnostics(diagnostics: Diagnostic[]): Diagnostic[] {
    for (const el of options.container.querySelectorAll<HTMLElement>("[aria-invalid]")) {
      el.removeAttribute("aria-invalid");
    }
    for (const el of options.container.querySelectorAll(".error")) {
      el.classList.remove("error");
    }
    for (const el of options.container.querySelectorAll<HTMLElement>(".nw-field__message")) {
      el.hidden = true;
      el.textContent = "";
    }
    unbound = [];
    for (const diagnostic of diagnostics) {
      const pointer = diagnostic.pointer === "/" || diagnostic.pointer == null ? "" : diagnostic.pointer;
      const target = bindNearest(pointer);
      if (!target) {
        unbound.push(diagnostic);
        continue;
      }
      // An error of a whole block belongs to the block, not to the first field inside it.
      const control = target;
      control.setAttribute("aria-invalid", "true");
      control.classList.add("error");
      const msgId = `${options.idScope ?? ""}${messageIdFromPointer(pointer)}`;
      let message = options.container.querySelector<HTMLElement>(`#${cssEscape(msgId)}`);
      if (!message) {
        message = document.createElement("small");
        message.className = "nw-field__message";
        message.id = msgId;
        const legend = control.querySelector(":scope > legend");
        if (legend) legend.after(message);
        else control.insertAdjacentElement("afterend", message);
      }
      message.hidden = false;
      message.textContent = diagnostic.message;
      message.setAttribute("role", "alert");
      const described = control.getAttribute("aria-describedby") ?? "";
      if (!described.split(" ").includes(msgId)) {
        control.setAttribute("aria-describedby", `${described} ${msgId}`.trim());
      }
    }
    const host = options.container.querySelector<HTMLElement>("[data-schema-unbound-issues]");
    if (host) paintUnbound(host);
    return unbound;
  }

  rebuild();
  if (options.diagnostics && options.diagnostics.length > 0) {
    applyDiagnostics(options.diagnostics);
  }
  return binding;
}

/** A value that the provider does not list stays selectable, so that showing the field does not change it. */
function withCurrent(values: unknown[], current: unknown): unknown[] {
  return current === undefined || current === null || values.some((value) => Object.is(value, current))
    ? values
    : [current, ...values];
}

/** A shared definition is often titled with the name of its type, which says less than the field's own name. */
function withoutTypeName(schema: JsonSchema, schemaPointer: string): JsonSchema {
  if (typeof schema !== "object" || schema.title === undefined) return schema;
  const definition = /^#?\/(?:\$defs|definitions)\/([^/]+)$/.exec(schemaPointer)?.[1];
  if (definition !== schema.title) return schema;
  const { title: _typeName, ...rest } = schema;
  return rest;
}

function isContainer(classified: ClassifiedSchema): boolean {
  if (classified.kind === "union") return !classified.scalar;
  return ["object", "map", "array", "tuple"].includes(classified.kind);
}

function isScalarKind(kind: ClassifiedSchema): boolean {
  if (kind.kind === "union") return kind.scalar;
  return kind.kind === "scalar" || kind.kind === "enum" || kind.kind === "const";
}

/** Put a value at a pointer below otherwise empty parents; an undefined value stays absent. */
function placeAt(pointer: string, value: unknown): unknown {
  const tokens = parsePointer(pointer);
  let node: unknown = value;
  tokens.reverse().forEach((token, index) => {
    node = index === 0 && node === undefined ? {} : { [token]: node };
  });
  return node;
}

function encodeToken(token: string): string {
  return token.replace(/~/g, "~0").replace(/\//g, "~1");
}

function cssEscape(value: string): string {
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") return CSS.escape(value);
  return value.replace(/["\\]/g, "\\$&");
}

export function isFormSpecLike(value: unknown): boolean {
  return (
    !!value &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Array.isArray((value as { fields?: unknown }).fields) &&
    typeof (value as { model?: unknown }).model === "string"
  );
}

export function isJsonSchemaLike(value: unknown): value is JsonSchema {
  if (typeof value === "boolean") return true;
  if (!value || typeof value !== "object" || Array.isArray(value)) return false;
  if (isFormSpecLike(value)) return false;
  return true;
}
