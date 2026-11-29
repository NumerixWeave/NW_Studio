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
  renderForbiddenControl,
  renderJsonControl,
  renderNullToggle,
  renderNumberControl,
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
import { resolveSchema, type JsonSchema, type JsonSchemaObject } from "./schema_resolver.ts";

const DEFAULT_DEBOUNCE_MS = 300;

export interface SchemaEditorOptions {
  schema: JsonSchema;
  /** Root document schema used to resolve local references from a mounted subschema. */
  rootSchema?: JsonSchema;
  document: unknown;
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
  let working = cloneJson(original);
  const pathIndex = new Map<string, HTMLElement>();
  let unbound: Diagnostic[] = [];
  const debounceMs = options.debounceMs ?? DEFAULT_DEBOUNCE_MS;
  const validateOnChange = options.validateOnChange ?? Boolean(options.validate);
  let debounceTimer: ReturnType<typeof setTimeout> | null = null;

  const binding: SchemaEditorBinding = {
    pathIndex,
    applyDiagnostics,
    unboundIssues: () => unbound,
    scheduleValidate,
    workingCopy: () => working,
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
    const config =
      working !== null && typeof working === "object" && !Array.isArray(working)
        ? (working as FormState)
        : {};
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
    options.onPatch?.(ops);
    options.onStateChange?.(pointer, value as never);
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
    commit(patchesToRemove(working, pointer), pointer, undefined);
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
      label: schemaLabel(schema, fallbackLabel),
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
      onRemove,
      reason: projected.reason,
      maturity: projected.maturity,
      fieldState: projected.state,
      optionStateFor: (optionValue) => projectOptionState(options.uiState, pointer, optionValue),
    };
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
    const resolved = resolveSchema(schemaRoot, schema, {
      schemaPointer,
      refStack: ctx.refStack,
    });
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

    const classified = classifySchema(resolved.schema, identity);
    const nextCtx: RenderCtx = {
      ...ctx,
      readOnly: ctx.readOnly || (asObjectSchema(resolved.schema).readOnly === true),
      renderStack: identity ? [...ctx.renderStack, identity] : ctx.renderStack,
      refStack: identity ? [...ctx.refStack, identity] : ctx.refStack,
    };
    renderClassified(classified, resolved.schema, identity, valuePointer, parent, nextCtx, fallbackLabel);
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
          return renderStringControl({ ...opts, format: classified.string?.format ?? opts.format });
      }
    };
    if (classified.nullable && classified.type !== "null") {
      parent.appendChild(renderNullToggle(opts, inner));
      return;
    }
    parent.appendChild(inner());
  }

  function makeFieldset(pointer: string, legendText: string, kind: string): HTMLFieldSetElement {
    const fieldset = document.createElement("fieldset");
    fieldset.className = "form-group form-object nw-fieldset schema-object";
    fieldset.setAttribute("data-pointer", pointer);
    fieldset.setAttribute("data-group-path", pointer.replace(/^\//, ""));
    fieldset.setAttribute("data-schema-kind", kind);
    const legend = document.createElement("legend");
    legend.textContent = legendText;
    fieldset.appendChild(legend);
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
      : makeFieldset(valuePointer, schemaLabel(obj, fallbackLabel), "object");
    if (!ctx.bare && obj.description) {
      const hint = document.createElement("p");
      hint.className = "nw-field__hint";
      hint.textContent = obj.description;
      fieldset.appendChild(hint);
    }
    const required = new Set(classified.required);
    const skip = ctx.skipProperties ?? new Set<string>();
    for (const [name, childSchema] of Object.entries(classified.properties)) {
      if (skip.has(name)) continue;
      renderNode(
        childSchema,
        `${schemaPointer}/properties/${encodeToken(name)}`,
        joinPointer(valuePointer, name),
        fieldset,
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
    return fieldset;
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
    const fieldset = makeFieldset(valuePointer, schemaLabel(obj, fallbackLabel), "map");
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
      if (classified.keyPattern) keyInput.pattern = classified.keyPattern;
      keyLabel.htmlFor = keyInput.id;
      keyInput.addEventListener("change", () => {
        const nextKey = keyInput.value;
        if (!nextKey || nextKey === key) return;
        const value = entries[key];
        const next = currentObject(valuePointer);
        delete next[key];
        next[nextKey] = value as unknown;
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
    addInput.id = controlIdSafe(`${valuePointer}-new-key`);
    addLabel.htmlFor = addInput.id;
    const addBtn = renderAddButton("Add entry", () => {
      const key = addInput.value.trim();
      if (!key) return;
      const next = currentObject(valuePointer);
      if (Object.prototype.hasOwnProperty.call(next, key)) return;
      next[key] = emptyValueForKind(classifySchema(classified.values, schemaPointer));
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
    const fieldset = makeFieldset(valuePointer, schemaLabel(obj, fallbackLabel), "array");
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
        if (next.length === 0) onRemove(valuePointer);
        else onSet(valuePointer, next);
        rebuild();
      });
      remove.setAttribute("data-remove-row", joinPointer(valuePointer, String(index)));
      row.appendChild(remove);
      renderNode(classified.items, `${schemaPointer}/items`, joinPointer(valuePointer, String(index)), row, {
        ...ctx,
        required: false,
      }, String(index));
      rows.appendChild(row);
    });
    const add = renderAddButton("Add", () => {
      const next = currentArray(valuePointer);
      next.push(emptyValueForKind(classifySchema(classified.items, `${schemaPointer}/items`)));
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
    const fieldset = makeFieldset(valuePointer, schemaLabel(obj, fallbackLabel), "tuple");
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
        next.push(emptyValueForKind(classifySchema(classified.rest as JsonSchema, `${schemaPointer}/items`)));
        onSet(valuePointer, next);
        rebuild();
      });
      add.setAttribute("data-add-row", valuePointer);
      fieldset.appendChild(add);
    }
    return fieldset;
  }

  function variantTitle(schema: JsonSchema, index: number): string {
    const resolved = resolveSchema(schemaRoot, schema, { schemaPointer: "" });
    const obj = asObjectSchema(resolved.schema);
    if (obj.title) return obj.title;
    if (Object.prototype.hasOwnProperty.call(obj, "const")) return String(obj.const);
    if (Array.isArray(obj.enum) && obj.enum.length === 1) return String(obj.enum[0]);
    return `Variant ${index + 1}`;
  }

  function discriminatorValue(classified: Extract<ClassifiedSchema, { kind: "union" }>, index: number): unknown {
    const disc = classified.discriminator;
    if (disc?.mapping) {
      const keys = Object.keys(disc.mapping);
      const key = keys[index];
      if (key !== undefined) return key;
    }
    const variant = resolveSchema(schemaRoot, classified.variants[index] as JsonSchema, { schemaPointer: "" });
    const obj = asObjectSchema(variant.schema);
    if (disc) {
      const prop = obj.properties?.[disc.propertyName];
      if (prop && typeof prop === "object" && prop !== null) {
        if (Object.prototype.hasOwnProperty.call(prop, "const")) return prop.const;
        if (Array.isArray(prop.enum) && prop.enum.length === 1) return prop.enum[0];
      }
    }
    return variantTitle(classified.variants[index] as JsonSchema, index);
  }

  function inferUnionIndex(
    classified: Extract<ClassifiedSchema, { kind: "union" }>,
    value: unknown
  ): number {
    if (value === undefined || value === null) return -1;
    const disc = classified.discriminator;
    if (disc && value !== null && typeof value === "object" && !Array.isArray(value)) {
      const tag = (value as Record<string, unknown>)[disc.propertyName];
      if (tag !== undefined) {
        if (disc.mapping) {
          const mapped = Object.entries(disc.mapping).findIndex(([key]) => key === String(tag));
          if (mapped >= 0) return mapped;
        }
        for (let i = 0; i < classified.variants.length; i += 1) {
          if (Object.is(discriminatorValue(classified, i), tag) || String(discriminatorValue(classified, i)) === String(tag)) {
            return i;
          }
        }
      }
    }
    if (classified.scalar) {
      for (let i = 0; i < classified.variants.length; i += 1) {
        const vs = resolveSchema(schemaRoot, classified.variants[i] as JsonSchema, { schemaPointer: "" });
        const cls = classifySchema(vs.schema, vs.targetPointer);
        if (cls.kind === "const" && Object.is(cls.value, value)) return i;
        if (cls.kind === "enum" && cls.values.some((v) => Object.is(v, value))) return i;
        if (cls.kind === "scalar") {
          if (cls.type === "string" && typeof value === "string") return i;
          if (cls.type === "number" && typeof value === "number" && !Number.isInteger(value)) return i;
          if (cls.type === "integer" && typeof value === "number" && Number.isInteger(value)) return i;
          if (cls.type === "boolean" && typeof value === "boolean") return i;
        }
      }
    }
    if (value !== null && typeof value === "object" && !Array.isArray(value)) {
      const keys = Object.keys(value as Record<string, unknown>);
      let best = -1;
      let bestScore = 0;
      classified.variants.forEach((variant, i) => {
        const vs = resolveSchema(schemaRoot, variant, { schemaPointer: "" });
        const obj = asObjectSchema(vs.schema);
        const names = new Set(Object.keys(obj.properties ?? {}));
        const score = keys.filter((k) => names.has(k)).length;
        if (score > bestScore) {
          bestScore = score;
          best = i;
        }
      });
      if (bestScore > 0) return best;
    }
    return -1;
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
      return renderScalarUnion(classified, obj, valuePointer, ctx, fallbackLabel, found);
    }
    const fieldset = makeFieldset(valuePointer, schemaLabel(obj, fallbackLabel), "union");
    const selectId = `${valuePointer}-variant`;
    const label = document.createElement("label");
    label.textContent = classified.discriminator?.propertyName ?? "Variant";
    const select = document.createElement("select");
    select.id = controlIdSafe(selectId);
    label.htmlFor = select.id;
    select.setAttribute("data-union-tag", valuePointer);
    const inferred = inferUnionIndex(classified, found.exists ? found.value : undefined);
    if (inferred < 0) {
      const placeholder = document.createElement("option");
      placeholder.value = "";
      placeholder.textContent = "— select —";
      placeholder.disabled = true;
      placeholder.selected = true;
      select.appendChild(placeholder);
    }
    classified.variants.forEach((variant, index) => {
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
      if (!Number.isInteger(index)) return;
      if (classified.discriminator) {
        const tag = discriminatorValue(classified, index);
        const discPointer = joinPointer(valuePointer, classified.discriminator.propertyName);
        onSet(discPointer, tag);
      } else {
        const current = currentObject(valuePointer);
        const keep = new Set(
          Object.keys(
            asObjectSchema(
              resolveSchema(schemaRoot, classified.variants[index] as JsonSchema, { schemaPointer: "" }).schema
            ).properties ?? {}
          )
        );
        const sibling = new Set<string>();
        classified.variants.forEach((variant, i) => {
          if (i === index) return;
          for (const name of Object.keys(
            asObjectSchema(resolveSchema(schemaRoot, variant, { schemaPointer: "" }).schema).properties ?? {}
          )) {
            if (!keep.has(name)) sibling.add(name);
          }
        });
        const next = { ...current };
        for (const key of sibling) delete next[key];
        onSet(valuePointer, next);
      }
      rebuild();
    });

    if (inferred >= 0) paint(inferred);
    return fieldset;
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
        onRemove(valuePointer);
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
    renderNode(options.schema, "", "", options.container, {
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
      const control =
        target.matches("input, select, textarea")
          ? target
          : target.querySelector<HTMLElement>("input, select, textarea") ?? target;
      control.setAttribute("aria-invalid", "true");
      control.classList.add("error");
      const msgId = messageIdFromPointer(pointer);
      let message = options.container.querySelector<HTMLElement>(`#${cssEscape(msgId)}`);
      if (!message) {
        message = document.createElement("small");
        message.className = "nw-field__message";
        message.id = msgId;
        control.insertAdjacentElement("afterend", message);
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

function controlIdSafe(pointer: string): string {
  return controlIdFromPointer(pointer);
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
