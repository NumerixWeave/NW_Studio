/**
 * Accessible leaf controls for the JSON Schema complete editor.
 *
 * Labels use `for`/`id`. Booleans are switches. Diagnostics prefer
 * `aria-invalid` + `aria-describedby` over title tooltips.
 */

import {
  createButton,
  createField,
  createNumberControl,
  createSelect,
  createStatePanel,
  createSwitch,
  decorateControl,
} from "../ui/components.ts";
import type { ProjectedOptionState, SupportMaturity, SupportState } from "../platform/field_state.ts";
import type { SchemaCompatibilityIssue } from "./schema_features.ts";
import {
  controlIdFromPointer,
  describedByIdFromPointer,
  messageIdFromPointer,
} from "./schema_pointer.ts";
import type { JsonSchemaObject } from "./schema_types.ts";

export interface LeafControlOptions {
  pointer: string;
  label: string;
  required: boolean;
  readOnly: boolean;
  enabled?: boolean;
  deprecated: boolean;
  description?: string;
  unit?: string;
  examples?: unknown[];
  defaultValue?: unknown;
  format?: string;
  nullable: boolean;
  value: unknown;
  valueExists: boolean;
  pathIndex: Map<string, HTMLElement>;
  onSet: (pointer: string, value: unknown) => void;
  onRemove: (pointer: string) => void;
  reason?: string;
  maturity?: SupportMaturity | null;
  fieldState?: SupportState;
  optionStateFor?: (value: unknown) => ProjectedOptionState;
}

export function schemaLabel(schema: JsonSchemaObject, fallback: string): string {
  if (typeof schema.title === "string" && schema.title.trim()) return schema.title;
  return fallback;
}

export function hintText(options: {
  description?: string;
  unit?: string;
  examples?: unknown[];
  defaultValue?: unknown;
  deprecated?: boolean;
  format?: string;
  required?: boolean;
  reason?: string;
  maturity?: SupportMaturity | null;
  fieldState?: SupportState;
}): string {
  const parts: string[] = [];
  if (options.deprecated) parts.push("Deprecated");
  if (options.required) parts.push("Required");
  if (options.maturity) parts.push(`Maturity: ${options.maturity}`);
  if (options.fieldState && options.fieldState !== "supported") parts.push(options.fieldState);
  if (options.reason) parts.push(options.reason);
  if (options.description) parts.push(options.description);
  if (options.unit) parts.push(`Unit: ${options.unit}`);
  if (options.format) parts.push(`Format: ${options.format}`);
  if (options.defaultValue !== undefined) {
    parts.push(`Default: ${stringifyHint(options.defaultValue)} (not applied until a provider patch)`);
  }
  if (options.examples && options.examples.length > 0) {
    parts.push(`Example: ${stringifyHint(options.examples[0])}`);
  }
  return parts.join(" · ");
}

function stringifyHint(value: unknown): string {
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export function attachIndexed(pathIndex: Map<string, HTMLElement>, pointer: string, el: HTMLElement): void {
  el.setAttribute("data-pointer", pointer);
  pathIndex.set(pointer, el);
}

function wireDescribedBy(control: HTMLElement, hintEl: HTMLElement | null, messageEl: HTMLElement): void {
  const ids = [hintEl?.id, messageEl.id].filter((id): id is string => Boolean(id));
  if (ids.length > 0) control.setAttribute("aria-describedby", ids.join(" "));
}

export function renderFieldChrome(
  pointer: string,
  options: LeafControlOptions,
  control: HTMLElement
): { root: HTMLElement; message: HTMLElement } {
  const hint = hintText(options);
  const locked = options.readOnly || options.enabled === false;
  const field = createField(control, {
    label: options.required ? `${options.label} *` : options.label,
    hint: hint || undefined,
    state: locked ? "locked" : options.deprecated ? "warning" : "default",
  });
  field.setAttribute("data-schema-field", pointer);
  if (options.fieldState) field.setAttribute("data-field-state", options.fieldState);
  if (options.maturity) field.setAttribute("data-field-maturity", options.maturity);
  if (options.reason) field.setAttribute("data-field-reason", options.reason);
  if (options.readOnly) field.setAttribute("data-read-only", "true");
  if (options.enabled === false) field.setAttribute("data-field-enabled", "false");
  if (options.required) {
    const label = field.querySelector("label");
    if (label) label.dataset["required"] = "true";
  }
  if (options.deprecated) field.dataset["deprecated"] = "true";

  const hintEl = field.querySelector<HTMLElement>(".nw-field__hint");
  if (hintEl) hintEl.id = describedByIdFromPointer(pointer);

  const message = document.createElement("small");
  message.className = "nw-field__message";
  message.id = messageIdFromPointer(pointer);
  message.hidden = true;
  field.appendChild(message);

  const labelled = control.matches("input, select, textarea")
    ? control
    : control.querySelector<HTMLElement>("input, select, textarea");
  if (labelled) {
    if (options.required) labelled.setAttribute("aria-required", "true");
    if (options.readOnly) labelled.setAttribute("aria-readonly", "true");
    if (options.enabled === false && "disabled" in labelled) {
      (labelled as HTMLInputElement).disabled = true;
    }
    wireDescribedBy(labelled, hintEl, message);
  }
  return { root: field, message };
}

export function renderStringControl(options: LeafControlOptions): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const input = document.createElement("input");
  input.id = id;
  input.type = "text";
  if (options.format === "password") input.type = "password";
  decorateControl(input, options.readOnly ? "locked" : "default");
  if (options.valueExists && options.value !== null && options.value !== undefined) {
    input.value = String(options.value);
  } else if (options.defaultValue !== undefined && options.defaultValue !== null) {
    input.placeholder = String(options.defaultValue);
  }
  if (options.readOnly) input.readOnly = true;
  attachIndexed(options.pathIndex, options.pointer, input);
  input.addEventListener("input", () => {
    if (options.readOnly) return;
    if (input.value === "" && !options.required) options.onRemove(options.pointer);
    else options.onSet(options.pointer, input.value);
  });
  return renderFieldChrome(options.pointer, options, input).root;
}

export function renderNumberControl(
  options: LeafControlOptions,
  integer: boolean,
  constraints: {
    minimum?: number;
    maximum?: number;
    exclusiveMinimum?: number;
    exclusiveMaximum?: number;
    multipleOf?: number;
  } = {}
): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const min =
    constraints.minimum ??
    (constraints.exclusiveMinimum !== undefined ? constraints.exclusiveMinimum : undefined);
  const max =
    constraints.maximum ??
    (constraints.exclusiveMaximum !== undefined ? constraints.exclusiveMaximum : undefined);
  const wrap = createNumberControl({
    id,
    value: typeof options.value === "number" ? options.value : undefined,
    unit: options.unit,
    min,
    max,
    step: constraints.multipleOf ?? (integer ? 1 : "any"),
    state: options.readOnly ? "locked" : "default",
  });
  const input = wrap.querySelector<HTMLInputElement>("input")!;
  if (!(typeof options.value === "number")) {
    input.value = "";
    if (typeof options.defaultValue === "number") input.placeholder = String(options.defaultValue);
  }
  if (options.readOnly) input.readOnly = true;
  attachIndexed(options.pathIndex, options.pointer, input);
  input.addEventListener("input", () => {
    if (options.readOnly) return;
    const raw = input.value.trim();
    if (raw === "") {
      options.onRemove(options.pointer);
      return;
    }
    const n = integer ? Number.parseInt(raw, 10) : Number(raw);
    options.onSet(options.pointer, Number.isNaN(n) ? raw : n);
  });
  return renderFieldChrome(options.pointer, options, wrap).root;
}

export function renderBooleanControl(options: LeafControlOptions): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const checked = options.value === true;
  const sw = createSwitch({
    id,
    label: options.required ? `${options.label} *` : options.label,
    checked,
    disabled: options.readOnly,
    hint: hintText({ ...options, required: options.required }) || undefined,
  });
  const input = sw.querySelector<HTMLInputElement>("input")!;
  input.setAttribute("data-pointer", options.pointer);
  if (options.required) input.setAttribute("aria-required", "true");
  if (!options.valueExists) input.setAttribute("aria-checked", "false");
  attachIndexed(options.pathIndex, options.pointer, input);
  input.addEventListener("change", () => {
    if (options.readOnly) return;
    options.onSet(options.pointer, input.checked);
  });
  const message = document.createElement("small");
  message.className = "nw-field__message";
  message.id = messageIdFromPointer(options.pointer);
  message.hidden = true;
  sw.appendChild(message);
  const hintEl = sw.querySelector("small");
  if (hintEl && hintEl !== message) hintEl.id = describedByIdFromPointer(options.pointer);
  wireDescribedBy(input, hintEl === message ? null : hintEl ?? null, message);
  sw.setAttribute("data-schema-field", options.pointer);
  sw.classList.add("nw-field--switch");
  return sw;
}

export function renderEnumControl(options: LeafControlOptions, values: unknown[]): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const encoded = values.map((v) => {
    const projected = options.optionStateFor?.(v);
    const available = projected?.available !== false && projected?.kind !== "disabled";
    const label = projected?.reason && !available ? `${stringifyHint(v)} — ${projected.reason}` : stringifyHint(v);
    return {
      label,
      value: JSON.stringify(v),
      disabled: !available,
      state: projected?.kind,
    };
  });
  const hasValue = options.valueExists && options.value !== null;
  const current = hasValue ? JSON.stringify(options.value) : "";
  const selectOptions = hasValue
    ? encoded
    : [{ label: "— select —", value: "", disabled: true }, ...encoded];
  const select = createSelect({
    id,
    value: current,
    options: selectOptions,
    state: options.readOnly || options.enabled === false ? "locked" : "default",
  });
  if (!hasValue) select.value = "";
  if (options.readOnly || options.enabled === false) select.disabled = true;
  for (const option of Array.from(select.options)) {
    const match = encoded.find((entry) => entry.value === option.value);
    if (match?.state) option.setAttribute("data-option-item-state", match.state);
  }
  attachIndexed(options.pathIndex, options.pointer, select);
  select.addEventListener("change", () => {
    if (options.readOnly || select.value === "") return;
    options.onSet(options.pointer, JSON.parse(select.value) as unknown);
  });
  return renderFieldChrome(options.pointer, options, select).root;
}

export function renderConstControl(options: LeafControlOptions, value: unknown): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const output = document.createElement("input");
  output.id = id;
  output.type = "text";
  output.readOnly = true;
  output.value = stringifyHint(value);
  decorateControl(output, "locked");
  output.setAttribute("aria-readonly", "true");
  attachIndexed(options.pathIndex, options.pointer, output);
  const chrome = renderFieldChrome(options.pointer, { ...options, readOnly: true }, output);
  if (options.valueExists && !Object.is(options.value, value)) {
    chrome.message.hidden = false;
    chrome.message.textContent = `Document value ${stringifyHint(options.value)} does not match const ${stringifyHint(value)}.`;
    output.setAttribute("aria-invalid", "true");
  }
  return chrome.root;
}

export function renderJsonControl(options: LeafControlOptions): HTMLElement {
  const id = controlIdFromPointer(options.pointer);
  const area = document.createElement("textarea");
  area.id = id;
  decorateControl(area, options.readOnly ? "locked" : "default");
  if (options.valueExists) area.value = JSON.stringify(options.value, null, 2);
  else if (options.defaultValue !== undefined) area.placeholder = JSON.stringify(options.defaultValue);
  if (options.readOnly) area.readOnly = true;
  attachIndexed(options.pathIndex, options.pointer, area);
  area.addEventListener("change", () => {
    if (options.readOnly) return;
    const raw = area.value.trim();
    if (raw === "") {
      options.onRemove(options.pointer);
      return;
    }
    try {
      options.onSet(options.pointer, JSON.parse(raw) as unknown);
      area.setAttribute("aria-invalid", "false");
    } catch {
      area.setAttribute("aria-invalid", "true");
    }
  });
  return renderFieldChrome(options.pointer, options, area).root;
}

export function renderUnsupportedControl(
  pointer: string,
  issues: SchemaCompatibilityIssue[],
  pathIndex: Map<string, HTMLElement>
): HTMLElement {
  const message = issues.map((issue) => issue.message).join(" ");
  const panel = createStatePanel({
    title: "Unsupported schema construct",
    message: message || "This field cannot be edited with the complete schema editor.",
    state: "error",
  });
  panel.setAttribute("data-pointer", pointer);
  panel.setAttribute("data-schema-kind", "unsupported");
  pathIndex.set(pointer, panel);
  return panel;
}

export function renderForbiddenControl(pointer: string, pathIndex: Map<string, HTMLElement>): HTMLElement {
  const panel = createStatePanel({
    title: "Forbidden",
    message: "This location must not be present (`false` schema).",
    state: "locked",
  });
  panel.setAttribute("data-pointer", pointer);
  panel.setAttribute("data-schema-kind", "forbidden");
  pathIndex.set(pointer, panel);
  return panel;
}

export function renderNullToggle(
  options: LeafControlOptions,
  inner: (next: LeafControlOptions) => HTMLElement
): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "nw-field schema-nullable";
  wrap.setAttribute("data-schema-nullable", options.pointer);
  const isNull = options.valueExists && options.value === null;
  const toggle = createSwitch({
    id: `${controlIdFromPointer(options.pointer)}-null`,
    label: "Null",
    checked: isNull,
    disabled: options.readOnly,
    hint: "Store JSON null at this location",
  });
  const input = toggle.querySelector<HTMLInputElement>("input")!;
  wrap.appendChild(toggle);
  const host = document.createElement("div");
  wrap.appendChild(host);
  if (!isNull) host.appendChild(inner(options));
  else {
    const placeholder = document.createElement("span");
    placeholder.className = "nw-field__hint";
    placeholder.textContent = "Value is null";
    host.appendChild(placeholder);
    attachIndexed(options.pathIndex, options.pointer, input);
  }
  input.addEventListener("change", () => {
    if (options.readOnly) return;
    if (input.checked) options.onSet(options.pointer, null);
    else options.onRemove(options.pointer);
  });
  return wrap;
}

export function renderAddButton(label: string, onClick: () => void): HTMLButtonElement {
  return createButton(label, { variant: "secondary", size: "small", onClick });
}

export function renderRemoveButton(onClick: () => void): HTMLButtonElement {
  return createButton("Remove", { variant: "danger", size: "small", onClick });
}
