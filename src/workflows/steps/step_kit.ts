/**
 * Shared helpers for the six fallback step cards (mesh, physics, materials,
 * regions_bcs, solver, output_run). Steps read exposure, locks and option state
 * from the active card and provider `ui_state`; they never invent option rules.
 */

import type {
  FormSpec,
  FormState,
  KnobExposure,
  UiStateRef,
  WorkflowAppState,
  WorkflowCard,
} from "../workflow_types.ts";
import type { FieldConstraints, FieldSpec, FormStateValue } from "../../types.ts";
import { decorateControl, decorateSwitchInput } from "../../ui/components.ts";
import { toJsonPointer } from "../../platform/document_store.ts";
import {
  optionChipState,
  projectOptionState,
  type OptionChipKind,
} from "../../platform/field_state.ts";

export type OptionValue = string | number | boolean | null;

export type OptionState =
  | { kind: "enabled" }
  | { kind: "disabled"; reason: string; ruleId: string }
  | { kind: "warning"; message: string; ruleId: string }
  | { kind: "experimental"; message: string; evidence: string[] };

/** The selected `WorkflowCard`, or `null` when none is chosen or the catalogue has not loaded. */
export function activeWorkflowCard(state: WorkflowAppState): WorkflowCard | null {
  if (state.workflows === null || state.workflowId === null) return null;
  return state.workflows.workflows.find((c) => c.id === state.workflowId) ?? null;
}

/** Provider-resolved option state for setting `path` to `value`; missing entries are enabled. */
export function optionStateFor(
  uiState: readonly UiStateRef[] | null | undefined,
  path: string,
  value: OptionValue
): OptionState {
  const projected = projectOptionState(uiState, toJsonPointer(path), value);
  const chip = optionChipState(projected);
  return toOptionState(chip);
}

function toOptionState(chip: {
  kind: OptionChipKind;
  reason: string;
  message: string;
  ruleId: string;
  evidence: string[];
}): OptionState {
  if (chip.kind === "disabled") {
    return { kind: "disabled", reason: chip.reason, ruleId: chip.ruleId };
  }
  if (chip.kind === "warning") {
    return { kind: "warning", message: chip.message, ruleId: chip.ruleId };
  }
  if (chip.kind === "experimental") {
    return { kind: "experimental", message: chip.message, evidence: chip.evidence };
  }
  return { kind: "enabled" };
}

/** Exposure buckets in priority order: a path reports the first bucket that lists it. */
export type ExposureLevel =
  | "required"
  | "primary"
  | "common"
  | "advanced"
  | "expert"
  | "hidden";

const EXPOSURE_PRIORITY: readonly ExposureLevel[] = [
  "required",
  "primary",
  "common",
  "advanced",
  "expert",
  "hidden",
];

/** True iff exposure `entry` (an exact path, or a trailing-`.*` prefix) covers `path`. */
function exposureEntryCovers(entry: string, path: string): boolean {
  if (entry === path) return true;
  if (entry.endsWith(".*")) return path.startsWith(entry.slice(0, -1));
  return false;
}

/** The first exposure bucket of the active card covering `path`, or `null`. */
export function exposureLevelOf(card: WorkflowCard, path: string): ExposureLevel | null {
  for (const level of EXPOSURE_PRIORITY) {
    const entries = card.exposure[level] ?? [];
    if (entries.some((e) => exposureEntryCovers(e, path))) return level;
  }
  return null;
}

/** True for advanced or expert knobs, which go in the Advanced drawer. */
export function isAdvancedLevel(level: ExposureLevel | null): boolean {
  return level === "advanced" || level === "expert";
}

/** The active card's curated knob paths (card order, de-duplicated) starting with one of `prefixes`. */
export function stepKnobPaths(card: WorkflowCard, prefixes: readonly string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const knob of card.knobs) {
    if (!prefixes.some((pre) => knob.path === pre || knob.path.startsWith(pre))) continue;
    if (seen.has(knob.path)) continue;
    seen.add(knob.path);
    out.push(knob.path);
  }
  return out;
}

/** The workflow-pinned `fixed_value` for `path`, or `null` when the card leaves it free. */
export function workflowOwnedValue(card: WorkflowCard, path: string): string | null {
  const knob: KnobExposure | undefined = card.knobs.find((k) => k.path === path);
  if (knob === undefined) return null;
  return knob.fixed_value ?? null;
}

/** Humanize one dotted-path segment (`snake_case`, `kebab-case`, `camelCase`) to Title Case. */
function humanizeSegment(seg: string): string {
  return seg
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replace(/[_-]+/g, " ")
    .trim()
    .split(/\s+/)
    .filter((w) => w.length > 0)
    .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
    .join(" ");
}

/**
 * The label for the knob at `path`: the card's `KnobExposure.note`, else the
 * last path segment humanized. Curated steps never show a raw config path.
 */
export function knobLabel(card: WorkflowCard, path: string): string {
  const knob: KnobExposure | undefined = card.knobs.find((k) => k.path === path);
  if (knob !== undefined && knob.note !== undefined && knob.note.length > 0) return knob.note;
  const last = path.split(".").pop() ?? path;
  return humanizeSegment(last);
}

/** The current value at dotted `path` in `formState` (`undefined` = unset). */
export function currentValueAt(
  formState: FormState,
  path: string
): FormStateValue | undefined {
  return readDottedPath(formState, path);
}

function readDottedPath(obj: unknown, path: string): FormStateValue | undefined {
  let cur: unknown = obj;
  for (const part of path.split(".")) {
    if (cur === null || typeof cur !== "object") return undefined;
    if (Array.isArray(cur)) {
      if (!/^(0|[1-9][0-9]*)$/.test(part)) return undefined;
      cur = cur[Number(part)];
      continue;
    }
    if (!Object.prototype.hasOwnProperty.call(cur, part)) return undefined;
    cur = (cur as Record<string, unknown>)[part];
  }
  return cur as FormStateValue;
}

/**
 * The `enum` values the spec declares for dotted `path`, or `null`. A segment may
 * be an array wildcard (`materials[]`) or a numeric index; both descend into `items`.
 */
export function resolveEnumValues(
  spec: FormSpec | null,
  path: string
): (string | number | boolean)[] | null {
  if (spec === null) return null;
  let fields: FieldSpec[] | undefined = spec.fields;
  let field: FieldSpec | undefined;

  for (const rawSeg of path.split(".")) {
    const seg = rawSeg.replace(/\[\]$/, "");
    const isIndex = /^\d+$/.test(seg);

    if (isIndex) {
      if (field === undefined || field.items === undefined) return null;
      field = field.items;
      fields = field.fields;
      continue;
    }

    if (fields === undefined) return null;
    field = fields.find((f) => f.name === seg);
    if (field === undefined) return null;

    // A `[]` segment means the next segment addresses the element.
    if (rawSeg.endsWith("[]")) {
      if (field.items === undefined) return null;
      field = field.items;
    }
    fields = field.fields;
  }

  if (field === undefined || field.type !== "enum" || field.enum === undefined) return null;
  return field.enum;
}

export function resolveFieldSpec(spec: FormSpec | null, path: string): FieldSpec | null {
  if (spec === null) return null;
  let fields: FieldSpec[] | undefined = spec.fields;
  let field: FieldSpec | undefined;

  for (const rawSeg of path.split(".")) {
    const seg = rawSeg.replace(/\[\]$/, "");
    const isIndex = /^\d+$/.test(seg);

    if (isIndex) {
      if (field?.items === undefined) return null;
      field = field.items;
      fields = field.fields;
      continue;
    }

    if (fields === undefined) return null;
    field = fields.find((candidate) => candidate.name === seg);
    if (field === undefined) return null;

    if (rawSeg.endsWith("[]")) {
      if (field.items === undefined) return null;
      field = field.items;
    }
    fields = field.fields;
  }

  return field ?? null;
}

/** A step's DOM scaffold: its `<section>`, a primary body, and a lazy Advanced drawer. */
export interface StepShell {
  root: HTMLElement;
  body: HTMLElement;
  /** The Advanced drawer body, created on first call; later calls return the same element. */
  advanced: () => HTMLElement;
}

export function createStepShell(stepId: string, title: string): StepShell {
  const root = document.createElement("section");
  root.className = "workflow-step nw-card nw-card--section";
  root.setAttribute("data-step", stepId);
  root.setAttribute("aria-label", title);

  const heading = document.createElement("h2");
  heading.className = "workflow-step-heading";
  heading.textContent = title;
  root.appendChild(heading);

  const body = document.createElement("div");
  body.className = "workflow-step-body";
  body.setAttribute("data-step-body", "");
  root.appendChild(body);

  let drawerBody: HTMLElement | null = null;
  function advanced(): HTMLElement {
    if (drawerBody !== null) return drawerBody;
    const details = document.createElement("details");
    details.className = "workflow-step-advanced nw-disclosure";
    details.setAttribute("data-advanced-drawer", "");
    const summary = document.createElement("summary");
    summary.textContent = "Advanced";
    details.appendChild(summary);
    drawerBody = document.createElement("div");
    drawerBody.className = "workflow-step-advanced-body";
    drawerBody.setAttribute("data-advanced-body", "");
    details.appendChild(drawerBody);
    root.appendChild(details);
    return drawerBody;
  }

  return { root, body, advanced };
}

export function renderLockChip(): HTMLElement {
  const chip = document.createElement("span");
  chip.className = "step-chip step-chip--lock nw-chip nw-chip--locked";
  chip.setAttribute("data-lock", "workflow");
  chip.textContent = "set by workflow";
  return chip;
}

/** Projects provider option state onto a chip; `enabled` renders nothing. */
export function renderOptionStateChip(optState: OptionState): HTMLElement | null {
  if (optState.kind === "enabled") return null;

  const chip = document.createElement("span");
  const tone = optState.kind === "disabled" ? "danger" : "warning";
  chip.className = `step-chip step-chip--${optState.kind} nw-chip nw-chip--${tone}`;
  chip.setAttribute("data-option-state", optState.kind);

  if (optState.kind === "disabled") {
    chip.setAttribute("data-rule-id", optState.ruleId);
    chip.title = optState.reason;
    chip.textContent = optState.reason;
  } else if (optState.kind === "warning") {
    chip.setAttribute("data-rule-id", optState.ruleId);
    chip.title = optState.message;
    chip.textContent = optState.message;
  } else {
    chip.setAttribute("data-evidence-count", String(optState.evidence.length));
    chip.title = optState.message;
    chip.textContent = optState.message;
    for (const ref of optState.evidence) {
      const e = document.createElement("span");
      e.className = "step-chip-evidence";
      e.setAttribute("data-evidence", ref);
      e.textContent = ref;
      chip.appendChild(e);
    }
  }
  return chip;
}

/**
 * Render an enum knob as a `<select>` with each option gated by `optState`, plus a
 * chip for the current value's state. Returns the `<div data-knob=path>` wrapper.
 */
export function renderEnumKnob(args: {
  path: string;
  label: string;
  values: (string | number | boolean)[];
  current: FormStateValue | undefined;
  optState: (value: OptionValue) => OptionState;
  onChange?: (path: string, value: string) => void;
}): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "step-knob nw-field";
  wrap.setAttribute("data-knob", args.path);

  const label = document.createElement("label");
  label.className = "step-knob-label nw-field__label";
  label.textContent = args.label;
  wrap.appendChild(label);

  const select = document.createElement("select");
  select.className = "step-knob-select";
  select.setAttribute("data-knob-select", args.path);
  decorateControl(select);

  for (const value of args.values) {
    const opt = document.createElement("option");
    opt.value = String(value);
    const st = args.optState(value as OptionValue);
    // `data-option-item-state` marks the <option>; the current-value chip uses
    // `data-option-state`, so a selector for one never matches the other.
    if (st.kind === "disabled") {
      opt.disabled = true;
      opt.textContent = `${value} — ${st.reason}`;
      opt.setAttribute("data-option-item-state", "disabled");
    } else {
      opt.textContent = String(value);
      opt.setAttribute("data-option-item-state", st.kind);
    }
    select.appendChild(opt);
  }
  if (args.current !== undefined && args.current !== null) {
    select.value = String(args.current);
  }
  if (args.onChange) {
    select.addEventListener("change", () => args.onChange!(args.path, select.value));
  }
  wrap.appendChild(select);

  if (args.current !== undefined && args.current !== null) {
    const chip = renderOptionStateChip(args.optState(args.current as OptionValue));
    if (chip !== null) wrap.appendChild(chip);
  }

  return wrap;
}

/** Render a workflow-owned field read-only with a "set by workflow" chip. */
export function renderLockedKnob(path: string, label: string, value: string): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "step-knob step-knob--locked nw-field";
  wrap.setAttribute("data-knob", path);
  wrap.setAttribute("data-locked", "");

  const lab = document.createElement("label");
  lab.className = "step-knob-label nw-field__label";
  lab.textContent = label;
  wrap.appendChild(lab);

  const val = document.createElement("span");
  val.className = "step-knob-locked-value";
  val.setAttribute("data-locked-value", "");
  val.textContent = value;
  wrap.appendChild(val);

  wrap.appendChild(renderLockChip());
  return wrap;
}

export function renderScalarKnob(
  path: string,
  label: string,
  current: FormStateValue | undefined,
  onChange?: (path: string, value: string) => void
): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "step-knob nw-field";
  wrap.setAttribute("data-knob", path);

  const lab = document.createElement("label");
  lab.className = "step-knob-label nw-field__label";
  lab.textContent = label;
  wrap.appendChild(lab);

  const input = document.createElement("input");
  input.type = "text";
  input.className = "step-knob-input";
  input.setAttribute("data-knob-input", path);
  decorateControl(input);
  input.value = current !== undefined && current !== null ? String(current) : "";
  if (onChange) input.addEventListener("change", () => onChange(path, input.value));
  wrap.appendChild(input);

  return wrap;
}

function typedControlId(path: string): string {
  return `step-field-${path.replace(/[^a-zA-Z0-9_-]+/g, "-")}`;
}

function createTypedWrap(path: string, labelText: string, fieldType: string): {
  wrap: HTMLElement;
  label: HTMLLabelElement;
} {
  const wrap = document.createElement("div");
  wrap.className = "step-knob nw-field";
  wrap.setAttribute("data-knob", path);
  wrap.setAttribute("data-field-type", fieldType);

  const label = document.createElement("label");
  label.className = "step-knob-label nw-field__label";
  label.htmlFor = typedControlId(path);
  label.textContent = labelText;
  wrap.appendChild(label);
  return { wrap, label };
}

function numericConstraintMessage(
  value: number,
  constraints: FieldConstraints | undefined
): string | null {
  if (constraints?.gt !== undefined && value <= constraints.gt) {
    return `Must be greater than ${constraints.gt}.`;
  }
  if (constraints?.ge !== undefined && value < constraints.ge) {
    return `Must be at least ${constraints.ge}.`;
  }
  if (constraints?.lt !== undefined && value >= constraints.lt) {
    return `Must be less than ${constraints.lt}.`;
  }
  if (constraints?.le !== undefined && value > constraints.le) {
    return `Must be at most ${constraints.le}.`;
  }
  return null;
}

function renderTypedNumberKnob(args: {
  path: string;
  label: string;
  field: FieldSpec;
  current: FormStateValue | undefined;
  onChange?: (path: string, value: FormStateValue) => void;
}): HTMLElement {
  const { wrap } = createTypedWrap(args.path, args.label, args.field.type);
  const input = document.createElement("input");
  input.id = typedControlId(args.path);
  input.type = "number";
  input.className = "step-knob-input";
  input.setAttribute("data-knob-input", args.path);
  input.step = args.field.type === "int" ? "1" : "any";
  input.required = args.field.required === true;
  if (args.field.constraints?.ge !== undefined) input.min = String(args.field.constraints.ge);
  if (args.field.constraints?.le !== undefined) input.max = String(args.field.constraints.le);
  if (args.field.constraints?.gt !== undefined) {
    input.dataset["exclusiveMin"] = String(args.field.constraints.gt);
  }
  if (args.field.constraints?.lt !== undefined) {
    input.dataset["exclusiveMax"] = String(args.field.constraints.lt);
  }
  if (typeof args.current === "number" || typeof args.current === "string") {
    input.value = String(args.current);
  }
  decorateControl(input);

  const message = document.createElement("small");
  message.className = "step-knob-validation nw-field__message";
  message.setAttribute("data-field-validation", args.path);
  message.setAttribute("role", "alert");

  const updateValidity = (): void => {
    const value = input.valueAsNumber;
    const issue = Number.isFinite(value)
      ? numericConstraintMessage(value, args.field.constraints)
      : input.required
        ? "A numeric value is required."
        : null;
    input.setCustomValidity(issue ?? "");
    input.setAttribute("aria-invalid", String(issue !== null));
    message.textContent = issue ?? "";
    message.hidden = issue === null;
    wrap.dataset["uiState"] = issue === null ? "default" : "error";
  };

  input.addEventListener("input", updateValidity);
  if (args.onChange) {
    input.addEventListener("change", () => {
      if (input.value === "" || !Number.isFinite(input.valueAsNumber)) return;
      args.onChange!(args.path, input.valueAsNumber);
    });
  }
  wrap.append(input, message);
  updateValidity();
  return wrap;
}

function renderTypedBooleanKnob(args: {
  path: string;
  label: string;
  current: FormStateValue | undefined;
  onChange?: (path: string, value: FormStateValue) => void;
}): HTMLElement {
  const { wrap, label } = createTypedWrap(args.path, args.label, "bool");
  wrap.classList.add("step-knob--boolean");
  const control = document.createElement("span");
  control.className = "step-knob-switch nw-switch";

  const input = document.createElement("input");
  input.id = typedControlId(args.path);
  input.type = "checkbox";
  input.checked = args.current === true;
  input.setAttribute("data-knob-input", args.path);
  decorateSwitchInput(input);
  if (args.onChange) {
    input.addEventListener("change", () => args.onChange!(args.path, input.checked));
  }

  const track = document.createElement("span");
  track.className = "nw-switch__track";
  track.setAttribute("aria-hidden", "true");
  const value = document.createElement("span");
  value.className = "step-knob-boolean-value";
  value.textContent = input.checked ? "Enabled" : "Disabled";
  input.addEventListener("change", () => {
    value.textContent = input.checked ? "Enabled" : "Disabled";
  });

  control.append(input, track, value);
  label.after(control);
  return wrap;
}

function renderTypedTextKnob(args: {
  path: string;
  label: string;
  fieldType: string;
  current: FormStateValue | undefined;
  onChange?: (path: string, value: FormStateValue) => void;
}): HTMLElement {
  const { wrap } = createTypedWrap(args.path, args.label, args.fieldType);
  const input = document.createElement("input");
  input.id = typedControlId(args.path);
  input.type = "text";
  input.className = "step-knob-input";
  input.setAttribute("data-knob-input", args.path);
  input.value = args.current !== undefined && args.current !== null ? String(args.current) : "";
  if (args.fieldType === "path") input.setAttribute("data-path-input", "");
  decorateControl(input);
  if (args.onChange) {
    input.addEventListener("change", () => args.onChange!(args.path, input.value));
  }
  wrap.appendChild(input);
  return wrap;
}

/** Types physics knobs from the field spec; other steps use `renderKnob`. */
export function renderTypedPhysicsKnob(
  ctx: StepRenderContext,
  path: string,
  label: string,
  onChange?: (path: string, value: FormStateValue) => void
): HTMLElement {
  const field = resolveFieldSpec(ctx.spec, path);
  const locked = workflowOwnedValue(ctx.card, path);
  if (locked !== null) {
    const knob = renderLockedKnob(path, label, locked);
    knob.setAttribute("data-field-type", field?.type ?? "unknown");
    return knob;
  }

  const current = currentValueAt(ctx.formState, path);
  if (field?.type === "enum" && field.enum !== undefined) {
    const values = field.enum;
    const knob = renderEnumKnob({
      path,
      label,
      values,
      current,
      optState: (value: OptionValue) => optionStateFor(ctx.uiState, path, value),
      onChange: onChange
        ? (_changedPath, rawValue) => {
            const typedValue = values.find((value) => String(value) === rawValue) ?? rawValue;
            onChange(path, typedValue);
          }
        : undefined,
    });
    knob.setAttribute("data-field-type", "enum");
    const select = knob.querySelector<HTMLSelectElement>("select");
    const fieldLabel = knob.querySelector<HTMLLabelElement>("label");
    if (select !== null && fieldLabel !== null) {
      select.id = typedControlId(path);
      fieldLabel.htmlFor = select.id;
    }
    return knob;
  }

  if (field?.type === "bool") {
    return renderTypedBooleanKnob({ path, label, current, onChange });
  }
  if (field?.type === "int" || field?.type === "float") {
    return renderTypedNumberKnob({ path, label, field, current, onChange });
  }
  return renderTypedTextKnob({
    path,
    label,
    fieldType: field?.type ?? "unknown",
    current,
    onChange,
  });
}

export interface StepRenderContext {
  card: WorkflowCard;
  spec: FormSpec | null;
  formState: FormState;
  workflowId: string | null;
  uiState: UiStateRef[];
}

/** The render context for a step, or `null` when no workflow is selected. */
export function stepContext(state: WorkflowAppState): StepRenderContext | null {
  const card = activeWorkflowCard(state);
  if (card === null) return null;
  return {
    card,
    spec: state.spec,
    formState: state.formState,
    workflowId: state.workflowId,
    uiState: state.uiState ?? [],
  };
}

/**
 * Render one curated knob, choosing the widget from the spec: a `fixed_value`
 * renders locked, an enum renders a gated `<select>`, anything else an `<input>`.
 */
export function renderKnob(
  ctx: StepRenderContext,
  path: string,
  label: string,
  onChange?: (path: string, value: string) => void
): HTMLElement {
  const locked = workflowOwnedValue(ctx.card, path);
  if (locked !== null) return renderLockedKnob(path, label, locked);

  const current = currentValueAt(ctx.formState, path);
  const values = resolveEnumValues(ctx.spec, path);
  if (values !== null) {
    return renderEnumKnob({
      path,
      label,
      values,
      current,
      optState: (value: OptionValue) => optionStateFor(ctx.uiState, path, value),
      onChange,
    });
  }
  return renderScalarKnob(path, label, current, onChange);
}
