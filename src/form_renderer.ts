/**
 * Spec-driven form renderer: the only module that projects a provider form
 * spec into DOM, used as the expert/fallback editor (see
 * `docs/expert_editor_round_trip_contract.md`). Data-paths are slash-separated
 * with integer list indices, so a Pydantic `loc` maps via `loc.join('/')`.
 * Edits are debounced 300 ms into `POST /api/validate` without flowtrace.
 */

import { api } from "./tauri.ts";
import { decorateButton, decorateControl } from "./ui/components.ts";
import type {
  ErrorEntry,
  FieldSpec,
  FormSpec,
  FormState,
  FormStateValue,
  ValidateResponse,
} from "./types.ts";

/** Called after each debounced validate; field errors are already applied. */
export type ValidatedCallback = (response: ValidateResponse) => void;

export interface RenderFormOptions {
  /** Default 300. */
  debounceMs?: number;
  onValidated?: ValidatedCallback;
  /** Validate transport override (tests inject a stub). Must never request flowtrace. */
  validate?: (config: FormState) => Promise<ValidateResponse>;
  /** Called after a user edit; curated steps use it to mark the document dirty without a re-render. */
  onStateChange?: (path: string, value: FormStateValue) => void;
  /** Default true. Curated cards embedding one material's sub-form set false: their state root is not a SimConfig. */
  validateOnChange?: boolean;
}

export interface FormBinding {
  /** The same reference passed in. */
  state: FormState;
  pathIndex: Map<string, HTMLElement>;
  applyReveals(): void;
  /** Clears stale errors first. */
  applyErrors(errors: ErrorEntry[]): void;
  scheduleValidate(): void;
}

function joinPath(...segments: (string | number)[]): string {
  return segments.filter((s) => s !== "").join("/");
}

/** Value at a `/`-separated data-path (integer segments index arrays), or `undefined`. */
function getAtPath(state: FormState, path: string): FormStateValue | undefined {
  if (path === "") return state;
  let node: unknown = state;
  for (const seg of path.split("/")) {
    if (node === null || node === undefined) return undefined;
    if (Array.isArray(node)) {
      const idx = Number(seg);
      if (!Number.isInteger(idx)) return undefined;
      node = node[idx];
    } else if (typeof node === "object") {
      node = (node as Record<string, unknown>)[seg];
    } else {
      return undefined;
    }
  }
  return node as FormStateValue;
}

/** Set a value at a data-path, creating arrays where the next segment is an integer. */
function setAtPath(state: FormState, path: string, value: FormStateValue): void {
  const segs = path.split("/");
  let node: Record<string, unknown> | unknown[] = state;
  for (let i = 0; i < segs.length - 1; i++) {
    const seg = segs[i];
    const nextIsIndex = Number.isInteger(Number(segs[i + 1]));
    const key = Array.isArray(node) ? Number(seg) : seg;
    let child = (node as Record<string, unknown>)[key as never];
    if (child === undefined || child === null || typeof child !== "object") {
      child = nextIsIndex ? [] : {};
      (node as Record<string, unknown>)[key as never] = child as never;
    }
    node = child as Record<string, unknown> | unknown[];
  }
  const last = segs[segs.length - 1];
  const lastKey = Array.isArray(node) ? Number(last) : last;
  (node as Record<string, unknown>)[lastKey as never] = value as never;
}

function coerceValue(field: FieldSpec, raw: string): FormStateValue {
  switch (field.type) {
    case "int": {
      if (raw.trim() === "") return null;
      const n = parseInt(raw, 10);
      return Number.isNaN(n) ? raw : n;
    }
    case "float": {
      if (raw.trim() === "") return null;
      const n = Number(raw);
      return Number.isNaN(n) ? raw : n;
    }
    case "bool":
      return raw === "true";
    default:
      return raw;
  }
}

const DEFAULT_DEBOUNCE_MS = 300;

/** Render `spec.fields` into `container`, wiring edits to a debounced validate. */
export function renderForm(
  spec: FormSpec,
  state: FormState,
  container: HTMLElement,
  opts: RenderFormOptions = {}
): FormBinding {
  const debounceMs = opts.debounceMs ?? DEFAULT_DEBOUNCE_MS;
  const validateOnChange = opts.validateOnChange ?? true;
  const validate =
    opts.validate ??
    ((config: FormState) =>
      api<ValidateResponse>("/api/validate", {
        config,
        // Flowtrace is opt-in and slow; only the show-flowtrace control requests it.
        include_flowtrace: false,
      }));

  container.replaceChildren();
  const pathIndex = new Map<string, HTMLElement>();

  let debounceTimer: ReturnType<typeof setTimeout> | null = null;

  const binding: FormBinding = {
    state,
    pathIndex,
    applyReveals: () => applyReveals(spec, state, container),
    applyErrors: (errors: ErrorEntry[]) => applyErrors(errors, container),
    scheduleValidate: () => scheduleValidate(),
  };

  function scheduleValidate(): void {
    if (!validateOnChange) return;
    if (debounceTimer !== null) clearTimeout(debounceTimer);
    debounceTimer = setTimeout(() => {
      debounceTimer = null;
      void runValidate();
    }, debounceMs);
  }

  async function runValidate(): Promise<void> {
    try {
      const response = await validate(state);
      binding.applyErrors(response.errors ?? []);
      opts.onValidated?.(response);
    } catch (err) {
      // A transport failure must not block editing.
      console.error("[form_renderer] /api/validate failed:", err);
    }
  }

  function onLeafChange(field: FieldSpec, path: string, el: HTMLInputElement | HTMLSelectElement): void {
    let value: FormStateValue;
    if (field.type === "bool" && el instanceof HTMLInputElement && el.type === "checkbox") {
      value = el.checked;
    } else {
      value = coerceValue(field, el.value);
    }
    setAtPath(state, path, value);
    opts.onStateChange?.(path, value);
    binding.applyReveals();
    scheduleValidate();
  }

  function renderField(field: FieldSpec, path: string, parent: HTMLElement): void {
    switch (field.type) {
      case "object":
        renderObject(field, path, parent);
        return;
      case "array":
        renderArray(field, path, parent);
        return;
      case "union":
        renderUnion(field, path, parent);
        return;
      case "enum":
        renderEnum(field, path, parent);
        return;
      case "bool":
        renderBool(field, path, parent);
        return;
      default:
        renderPrimitive(field, path, parent);
        return;
    }
  }

  /** A labelled wrapper carrying the reveal-target data-path. */
  function makeGroup(path: string, labelText: string, useFieldset: boolean): HTMLElement {
    const group = document.createElement(useFieldset ? "fieldset" : "div");
    group.className = useFieldset ? "form-group form-object" : "form-group";
    group.classList.add(useFieldset ? "nw-fieldset" : "nw-field");
    group.setAttribute("data-group-path", path);
    if (useFieldset) {
      const legend = document.createElement("legend");
      legend.textContent = labelText;
      group.appendChild(legend);
    } else {
      const label = document.createElement("label");
      label.textContent = labelText;
      label.setAttribute("for", `field--${path}`);
      group.appendChild(label);
    }
    return group;
  }

  function renderObject(field: FieldSpec, path: string, parent: HTMLElement): void {
    const group = makeGroup(path, field.name ?? field.model ?? path, true);
    for (const child of field.fields ?? []) {
      renderField(child, joinPath(path, child.name ?? ""), group);
    }
    parent.appendChild(group);
  }

  function renderArray(field: FieldSpec, path: string, parent: HTMLElement): void {
    const itemSpec = field.items ?? { type: "any" };

    // Numeric vectors are one space/comma-separated field ("0 0 -1e6");
    // other arrays keep the add/remove row editor.
    if (itemSpec.type === "float" || itemSpec.type === "int") {
      renderNumericVector(field, path, itemSpec, parent);
      return;
    }

    const group = makeGroup(path, field.name ?? path, true);
    const rowsHost = document.createElement("div");
    rowsHost.className = "form-array-rows";
    rowsHost.setAttribute("data-array-rows", path);
    group.appendChild(rowsHost);

    const existing = getAtPath(state, path);
    const count = Array.isArray(existing) ? existing.length : 0;

    const renderRow = (index: number): void => {
      const rowPath = joinPath(path, index);
      const row = document.createElement("div");
      row.className = "form-array-row";
      row.setAttribute("data-array-row", rowPath);

      // Removal goes through the delegated listener on `rowsHost`.
      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "form-array-remove";
      removeBtn.textContent = "Remove";
      removeBtn.setAttribute("data-remove-row", rowPath);
      decorateButton(removeBtn, { variant: "danger", size: "small" });
      row.appendChild(removeBtn);

      renderField({ ...itemSpec, name: undefined }, rowPath, row);
      rowsHost.appendChild(row);
    };

    const rebuildRows = (): void => {
      rowsHost.replaceChildren();
      const arr = getAtPath(state, path);
      const n = Array.isArray(arr) ? arr.length : 0;
      for (const key of [...pathIndex.keys()]) {
        if (key === path || key.startsWith(path + "/")) pathIndex.delete(key);
      }
      for (let i = 0; i < n; i++) renderRow(i);
    };

    const addRow = (): void => {
      const arr = getAtPath(state, path);
      const list: FormStateValue[] = Array.isArray(arr) ? (arr as FormStateValue[]) : [];
      list.push(defaultForSpec(itemSpec));
      setAtPath(state, path, list);
      opts.onStateChange?.(path, list);
      rebuildRows();
      binding.applyReveals();
      scheduleValidate();
    };

    // Delegated so it survives re-render; the row index comes from the data-path.
    rowsHost.addEventListener("click", (ev) => {
      const target = ev.target as HTMLElement;
      const btn = target.closest<HTMLElement>("[data-remove-row]");
      if (!btn) return;
      ev.preventDefault();
      const rowPath = btn.getAttribute("data-remove-row");
      if (!rowPath) return;
      const idx = Number(rowPath.split("/").pop());
      const arr = getAtPath(state, path);
      if (Array.isArray(arr) && Number.isInteger(idx)) {
        (arr as FormStateValue[]).splice(idx, 1);
        opts.onStateChange?.(path, arr as FormStateValue[]);
        rebuildRows();
        binding.applyReveals();
        scheduleValidate();
      }
    });

    for (let i = 0; i < count; i++) renderRow(i);

    const addBtn = document.createElement("button");
    addBtn.type = "button";
    addBtn.className = "form-array-add";
    addBtn.textContent = "Add";
    addBtn.setAttribute("data-add-row", path);
    decorateButton(addBtn, { variant: "secondary", size: "small" });
    addBtn.addEventListener("click", addRow);
    group.appendChild(addBtn);

    parent.appendChild(group);
  }

  function renderNumericVector(
    field: FieldSpec,
    path: string,
    itemSpec: FieldSpec,
    parent: HTMLElement
  ): void {
    const group = makeGroup(path, field.name ?? path, false);
    const input = document.createElement("input");
    input.type = "text";
    input.id = `field--${path}`;
    input.setAttribute("data-path", path);
    input.setAttribute("data-numeric-vector", itemSpec.type ?? "float");
    decorateControl(input);
    input.placeholder = "comma or space separated, e.g. 0, 0, -1e6";

    const existing = getAtPath(state, path);
    if (Array.isArray(existing)) {
      input.value = existing
        .map((v) => (v === null || v === undefined ? "" : String(v)))
        .join(", ");
    }

    input.addEventListener("input", () => {
      const raw = input.value.trim();
      const tokens = raw === "" ? [] : raw.split(/[\s,]+/).filter((t) => t.length > 0);
      // Keep a mid-typed token (e.g. "-1e") as-is; validation flags non-numbers.
      const value: FormStateValue = tokens.map((t) => {
        const n = Number(t);
        return Number.isNaN(n) ? t : n;
      });
      setAtPath(state, path, value);
      opts.onStateChange?.(path, value);
      binding.applyReveals();
      scheduleValidate();
    });

    pathIndex.set(path, input);
    group.appendChild(input);
    parent.appendChild(group);
  }

  function renderUnion(field: FieldSpec, path: string, parent: HTMLElement): void {
    const variants = field.variants ?? {};
    const variantKeys = Object.keys(variants);

    // `float | Literal['auto']` (an untagged union keyed by type tag) renders
    // as one text input; other unions get a tag select plus swappable sub-form.
    if (isScalarOrLiteralUnion(variants)) {
      renderScalarLiteralUnion(field, path, parent);
      return;
    }

    const group = makeGroup(path, field.name ?? path, true);

    // Tag selector: discriminator key for tagged unions, else the variant key.
    const tagLabel = document.createElement("label");
    const discName = field.discriminator ?? "type";
    tagLabel.textContent = discName;
    const tagSelect = document.createElement("select");
    const tagPath = field.discriminator ? joinPath(path, field.discriminator) : joinPath(path, "__variant");
    tagSelect.id = `field--${tagPath}`;
    tagSelect.setAttribute("data-path", tagPath);
    tagSelect.setAttribute("data-union-tag", path);
    decorateControl(tagSelect);
    for (const key of variantKeys) {
      const opt = document.createElement("option");
      opt.value = key;
      opt.textContent = key;
      tagSelect.appendChild(opt);
    }
    pathIndex.set(tagPath, tagSelect);
    tagLabel.appendChild(tagSelect);
    group.appendChild(tagLabel);

    const variantHost = document.createElement("div");
    variantHost.className = "form-union-variant";
    variantHost.setAttribute("data-union-host", path);
    group.appendChild(variantHost);

    const renderVariant = (key: string): void => {
      variantHost.replaceChildren();
      for (const k of [...pathIndex.keys()]) {
        if ((k.startsWith(path + "/") && k !== tagPath)) pathIndex.delete(k);
      }
      const variant = variants[key];
      if (!variant) return;
      if (field.discriminator) {
        pathIndex.set(tagPath, tagSelect);
      }
      if (variant.type === "object") {
        for (const child of variant.fields ?? []) {
          renderField(child, joinPath(path, child.name ?? ""), variantHost);
        }
      } else {
        renderField({ ...variant, name: undefined }, path, variantHost);
      }
    };

    // A tagged union reads its discriminator; a plain union stores none (the
    // synthetic `__variant` key stays out of SimConfig), so infer the arm from
    // the value's shape, so a re-render does not snap back to the first arm.
    let initial = variantKeys[0];
    if (field.discriminator) {
      const cur = getAtPath(state, joinPath(path, field.discriminator));
      if (typeof cur === "string" && variantKeys.includes(cur)) initial = cur;
    } else {
      const inferred = inferPlainUnionArm(getAtPath(state, path), variants, variantKeys);
      if (inferred !== null) initial = inferred;
    }
    tagSelect.value = initial;

    tagSelect.addEventListener("change", () => {
      // Rendering must not inject a discriminator into the config: persist it
      // only on an explicit selection. A plain union instead drops sibling-arm
      // keys so the next shape inference is unambiguous.
      if (field.discriminator) {
        setAtPath(state, tagPath, tagSelect.value);
      } else {
        pruneToUnionArm(state, path, variants, variantKeys, tagSelect.value);
      }
      opts.onStateChange?.(tagPath, tagSelect.value);
      renderVariant(tagSelect.value);
      binding.applyReveals();
      scheduleValidate();
    });

    renderVariant(initial);
    parent.appendChild(group);
  }

  /** Render `float | Literal['auto']` as a text input accepting a number or the literal. */
  function renderScalarLiteralUnion(field: FieldSpec, path: string, parent: HTMLElement): void {
    const group = makeGroup(path, field.name ?? path, false);
    const input = document.createElement("input");
    input.type = "text";
    input.id = `field--${path}`;
    input.setAttribute("data-path", path);
    input.setAttribute("data-union-scalar", "true");
    decorateControl(input);

    const literals = collectUnionLiterals(field.variants ?? {});
    input.placeholder = literals.length
      ? `number or ${literals.map((l) => `'${l}'`).join("/")}`
      : "number";

    const existing = getAtPath(state, path);
    if (existing !== undefined && existing !== null) input.value = String(existing);

    input.addEventListener("input", () => {
      const raw = input.value.trim();
      let value: FormStateValue;
      if (literals.includes(raw)) {
        value = raw; // a literal like 'auto'
      } else if (raw === "") {
        value = null;
      } else {
        const n = Number(raw);
        value = Number.isNaN(n) ? raw : n; // number, else pass the raw string through
      }
      setAtPath(state, path, value);
      opts.onStateChange?.(path, value);
      binding.applyReveals();
      scheduleValidate();
    });

    pathIndex.set(path, input);
    group.appendChild(input);
    parent.appendChild(group);
  }

  function renderEnum(field: FieldSpec, path: string, parent: HTMLElement): void {
    const group = makeGroup(path, field.name ?? path, false);
    const select = document.createElement("select");
    select.id = `field--${path}`;
    select.setAttribute("data-path", path);
    decorateControl(select);

    const existing = getAtPath(state, path);
    const hasValue = existing !== undefined && existing !== null;
    const hasDefault = field.default !== undefined && field.default !== null;

    // A required enum without a default shows a blank prompt: a live-looking
    // first option would never reach state and silently fail validation.
    if (!hasValue && !hasDefault) {
      const placeholder = document.createElement("option");
      placeholder.value = "";
      placeholder.textContent = "— select —";
      placeholder.disabled = true;
      placeholder.selected = true;
      select.appendChild(placeholder);
    }

    for (const v of field.enum ?? []) {
      const opt = document.createElement("option");
      opt.value = String(v);
      opt.textContent = String(v);
      select.appendChild(opt);
    }
    if (hasValue) {
      select.value = String(existing);
    } else if (field.default !== undefined && field.default !== null) {
      select.value = String(field.default);
    }
    select.addEventListener("change", () => onLeafChange(field, path, select));
    pathIndex.set(path, select);
    group.appendChild(select);
    parent.appendChild(group);
  }

  function renderBool(field: FieldSpec, path: string, parent: HTMLElement): void {
    const group = makeGroup(path, field.name ?? path, false);
    group.classList.add("nw-field--switch");
    const input = document.createElement("input");
    input.type = "checkbox";
    input.className = "nw-inline-switch";
    input.setAttribute("role", "switch");
    input.id = `field--${path}`;
    input.setAttribute("data-path", path);
    const existing = getAtPath(state, path);
    input.checked = typeof existing === "boolean" ? existing : Boolean(field.default);
    input.addEventListener("change", () => onLeafChange(field, path, input));
    pathIndex.set(path, input);
    group.appendChild(input);
    parent.appendChild(group);
  }

  function renderPrimitive(field: FieldSpec, path: string, parent: HTMLElement): void {
    const group = makeGroup(path, field.name ?? path, false);
    const input = document.createElement("input");
    input.id = `field--${path}`;
    input.setAttribute("data-path", path);
    input.type = field.type === "int" || field.type === "float" ? "number" : "text";
    decorateControl(input);
    if (field.type === "float") input.step = "any";
    const existing = getAtPath(state, path);
    if (existing !== undefined && existing !== null) {
      input.value = String(existing);
    } else if (field.default !== undefined && field.default !== null) {
      input.value = String(field.default);
    }
    input.addEventListener("input", () => onLeafChange(field, path, input));
    pathIndex.set(path, input);
    group.appendChild(input);
    parent.appendChild(group);
  }

  for (const field of spec.fields) {
    renderField(field, field.name ?? "", container);
  }

  binding.applyReveals();

  return binding;
}

/** True iff no union variant is an object or array (the `float | Literal['auto']` shape). */
function isScalarOrLiteralUnion(variants: Record<string, FieldSpec>): boolean {
  const vals = Object.values(variants);
  if (vals.length === 0) return false;
  return vals.every((v) => v.type !== "object" && v.type !== "array");
}

function variantFieldNames(variant: FieldSpec | undefined): string[] {
  if (!variant || variant.type !== "object") return [];
  return (variant.fields ?? [])
    .map((f) => f.name)
    .filter((n): n is string => typeof n === "string" && n.length > 0);
}

/**
 * The plain-union arm whose declared keys best match the value in state, or
 * null when no key identifies an arm. Ties go to the earliest variant.
 */
function inferPlainUnionArm(
  value: FormStateValue | undefined,
  variants: Record<string, FieldSpec>,
  variantKeys: string[]
): string | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return null;
  const valueKeys = Object.keys(value as Record<string, unknown>);
  if (valueKeys.length === 0) return null;
  let best: string | null = null;
  let bestScore = 0;
  for (const key of variantKeys) {
    const names = new Set(variantFieldNames(variants[key]));
    if (names.size === 0) continue;
    const score = valueKeys.filter((k) => names.has(k)).length;
    if (score > bestScore) {
      bestScore = score;
      best = key;
    }
  }
  return bestScore > 0 ? best : null;
}

/** After an explicit arm switch, drop keys only a sibling arm declares. Mutates in place. */
function pruneToUnionArm(
  state: FormState,
  path: string,
  variants: Record<string, FieldSpec>,
  variantKeys: string[],
  selectedKey: string
): void {
  const value = getAtPath(state, path);
  if (value === null || typeof value !== "object" || Array.isArray(value)) return;
  const own = new Set(variantFieldNames(variants[selectedKey]));
  const siblingOnly = new Set<string>();
  for (const key of variantKeys) {
    if (key === selectedKey) continue;
    for (const name of variantFieldNames(variants[key])) {
      if (!own.has(name)) siblingOnly.add(name);
    }
  }
  const obj = value as Record<string, unknown>;
  for (const k of Object.keys(obj)) {
    if (siblingOnly.has(k)) delete obj[k];
  }
}

function collectUnionLiterals(variants: Record<string, FieldSpec>): string[] {
  const out: string[] = [];
  for (const v of Object.values(variants)) {
    if (v.type === "enum") {
      for (const e of v.enum ?? []) out.push(String(e));
    }
  }
  return out;
}

function defaultForSpec(spec: FieldSpec): FormStateValue {
  if (spec.default !== undefined && spec.default !== null) {
    return spec.default as FormStateValue;
  }
  switch (spec.type) {
    case "object": {
      const obj: FormState = {};
      for (const child of spec.fields ?? []) {
        if (child.name) obj[child.name] = defaultForSpec(child);
      }
      return obj;
    }
    case "array":
      return [];
    case "bool":
      return false;
    case "int":
    case "float":
      return null;
    case "union": {
      const first = Object.values(spec.variants ?? {})[0];
      return first ? defaultForSpec(first) : null;
    }
    default:
      return null;
  }
}

/** Strip array-index segments: `materials/0/PF_model` -> `materials/PF_model`. */
function stripNumericSegments(path: string): string {
  return path
    .split("/")
    .filter((seg) => !/^\d+$/.test(seg))
    .join("/");
}

/**
 * Show a reveal target (`data-group-path`, dots as slashes) only when the
 * `when` value equals `rule.equals`. Array indices are stripped before matching,
 * so a rule on `materials/PF_model` covers every material. Missing targets are skipped.
 */
export function applyReveals(spec: FormSpec, state: FormState, container: HTMLElement): void {
  for (const rule of spec.reveals ?? []) {
    const targetPath = dottedToSlash(rule.reveals);
    const allGroups = container.querySelectorAll<HTMLElement>("[data-group-path]");
    const matchingGroups: HTMLElement[] = [];
    for (const g of allGroups) {
      const rawPath = g.getAttribute("data-group-path") ?? "";
      if (stripNumericSegments(rawPath) === targetPath) {
        matchingGroups.push(g);
      }
    }
    if (matchingGroups.length === 0) continue;
    const actual = getAtPath(state, dottedToSlash(rule.when));
    const shown = valuesEqual(actual, rule.equals);
    for (const group of matchingGroups) {
      setHidden(group, !shown);
    }
  }
}

function setHidden(el: HTMLElement, hidden: boolean): void {
  el.hidden = hidden;
  el.setAttribute("data-revealed", hidden ? "false" : "true");
  // jsdom has no CSS; keep `hidden` authoritative there too.
  el.style.display = hidden ? "none" : "";
}

function dottedToSlash(p: string): string {
  return p.replace(/\./g, "/");
}

function valuesEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a === "boolean" || typeof b === "boolean") {
    return Boolean(a) === Boolean(b);
  }
  return String(a) === String(b);
}

function cssEscape(value: string): string {
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") {
    return CSS.escape(value);
  }
  return value.replace(/["\\]/g, "\\$&");
}

/** Mark fields named by `loc.join('/')` with `.error` and a tooltip, clearing old marks. */
export function applyErrors(errors: ErrorEntry[], container: HTMLElement): void {
  for (const el of container.querySelectorAll<HTMLElement>(".error")) {
    el.classList.remove("error");
    el.removeAttribute("title");
    el.removeAttribute("data-error-msg");
  }
  for (const err of errors ?? []) {
    const path = err.loc.join("/");
    const el = container.querySelector<HTMLElement>(`[data-path="${cssEscape(path)}"]`);
    if (!el) continue;
    el.classList.add("error");
    el.setAttribute("title", err.msg);
    el.setAttribute("data-error-msg", err.msg);
  }
}
