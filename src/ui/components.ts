/**
 * Shared DOM primitives: semantic, safely-authored DOM plus the classes in
 * components.css. No workflow, validation, or transport state.
 */

export type UiTone =
  | "neutral"
  | "primary"
  | "secondary"
  | "success"
  | "warning"
  | "danger"
  | "info"
  | "locked";

export type UiState =
  | "default"
  | "success"
  | "warning"
  | "error"
  | "locked"
  | "loading";

export interface ButtonOptions {
  variant?: "primary" | "secondary" | "quiet" | "danger";
  size?: "small" | "normal";
  disabled?: boolean;
  loading?: boolean;
  onClick?: () => void;
}

export function decorateButton(button: HTMLButtonElement, options: ButtonOptions = {}): void {
  const variant = options.variant ?? "secondary";
  button.classList.add("nw-button", `nw-button--${variant}`);
  if (options.size === "small") button.classList.add("nw-button--small");
  button.disabled = options.disabled ?? button.disabled;
  if (options.loading) {
    button.dataset["uiState"] = "loading";
    button.setAttribute("aria-busy", "true");
    button.disabled = true;
  }
}

export function createButton(label: string, options: ButtonOptions = {}): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.textContent = label;
  decorateButton(button, options);
  if (options.onClick) button.addEventListener("click", options.onClick);
  return button;
}

export function decorateControl(
  control: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement,
  state: UiState = "default"
): void {
  control.classList.add("nw-control");
  if (control instanceof HTMLSelectElement) control.classList.add("nw-control--select");
  control.dataset["uiState"] = state;
  if (state === "locked") {
    if (control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement) {
      control.readOnly = true;
    }
    control.setAttribute("aria-readonly", "true");
  }
  if (state === "loading") control.setAttribute("aria-busy", "true");
}

export interface Labelled<T extends HTMLElement> {
  control: T;
  label: HTMLLabelElement;
  /** The text of the label, which can change. */
  name: HTMLElement;
}

/** A control within its label. `id` is how tests and styles find it. */
export function labelControl<T extends HTMLInputElement | HTMLSelectElement>(text: string, id: string, control: T): Labelled<T> {
  control.setAttribute("data-result-control", id);
  if (!(control instanceof HTMLInputElement && control.type === "range")) decorateControl(control);
  const label = document.createElement("label");
  const name = document.createElement("span");
  name.textContent = text;
  label.append(name, control);
  return { control, label, name };
}

export function labelledInput(text: string, id: string, type: "text" | "number", value = ""): Labelled<HTMLInputElement> {
  const input = document.createElement("input");
  input.type = type;
  if (type === "number") input.step = "any";
  input.value = value;
  return labelControl(text, id, input);
}

export function labelledSelect(text: string, id: string, choices: readonly (readonly [string, string])[] = []): Labelled<HTMLSelectElement> {
  const select = document.createElement("select");
  for (const [value, name] of choices) select.add(new Option(name, value));
  return labelControl(text, id, select);
}

export interface FieldOptions {
  label: string;
  hint?: string;
  message?: string;
  state?: UiState;
}

export function createField(
  control: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement | HTMLElement,
  options: FieldOptions
): HTMLElement {
  const root = document.createElement("div");
  const state = options.state ?? "default";
  root.className = "nw-field";
  root.dataset["uiState"] = state;

  const label = document.createElement("label");
  label.className = "nw-field__label";
  label.textContent = options.label;
  const labelTarget = control.matches("input, select, textarea")
    ? control
    : control.querySelector<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(
        "input, select, textarea"
      );
  if (labelTarget?.id) label.htmlFor = labelTarget.id;
  root.appendChild(label);
  root.appendChild(control);

  if (options.hint) {
    const hint = document.createElement("small");
    hint.className = "nw-field__hint";
    hint.textContent = options.hint;
    root.appendChild(hint);
  }

  if (options.message) {
    const message = document.createElement("small");
    message.className = "nw-field__message";
    message.textContent = options.message;
    if (state === "error") message.setAttribute("role", "alert");
    else message.setAttribute("role", "status");
    root.appendChild(message);
  }
  return root;
}

export interface SelectOptions {
  id: string;
  value?: string;
  options: readonly { label: string; value: string; disabled?: boolean }[];
  state?: UiState;
}

export function createSelect(options: SelectOptions): HTMLSelectElement {
  const select = document.createElement("select");
  select.id = options.id;
  for (const entry of options.options) {
    const option = document.createElement("option");
    option.value = entry.value;
    option.textContent = entry.label;
    option.disabled = entry.disabled ?? false;
    select.appendChild(option);
  }
  if (options.value !== undefined) select.value = options.value;
  decorateControl(select, options.state);
  return select;
}

export interface NumberControlOptions {
  id: string;
  value?: number;
  unit?: string;
  min?: number;
  max?: number;
  step?: number | "any";
  state?: UiState;
}

export function createNumberControl(options: NumberControlOptions): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "nw-number-control";

  const input = document.createElement("input");
  input.id = options.id;
  input.type = "number";
  if (options.value !== undefined) input.value = String(options.value);
  if (options.min !== undefined) input.min = String(options.min);
  if (options.max !== undefined) input.max = String(options.max);
  if (options.step !== undefined) input.step = String(options.step);
  decorateControl(input, options.state);
  wrap.appendChild(input);

  if (options.unit) {
    const unit = document.createElement("span");
    unit.className = "nw-number-control__unit";
    unit.textContent = options.unit;
    wrap.appendChild(unit);
  }
  return wrap;
}

export interface SwitchOptions {
  id: string;
  label: string;
  checked?: boolean;
  disabled?: boolean;
  hint?: string;
}

export function decorateSwitchInput(input: HTMLInputElement): void {
  input.classList.add("nw-switch__input");
  input.setAttribute("role", "switch");
}

export function createSwitch(options: SwitchOptions): HTMLElement {
  const label = document.createElement("label");
  label.className = "nw-switch";
  label.htmlFor = options.id;

  const input = document.createElement("input");
  input.id = options.id;
  input.type = "checkbox";
  input.checked = options.checked ?? false;
  input.disabled = options.disabled ?? false;
  decorateSwitchInput(input);
  label.appendChild(input);

  const track = document.createElement("span");
  track.className = "nw-switch__track";
  track.setAttribute("aria-hidden", "true");
  label.appendChild(track);

  const copy = document.createElement("span");
  copy.className = "nw-switch__copy";
  const title = document.createElement("strong");
  title.textContent = options.label;
  copy.appendChild(title);
  if (options.hint) {
    const hint = document.createElement("small");
    hint.textContent = options.hint;
    copy.appendChild(hint);
  }
  label.appendChild(copy);
  return label;
}

export function createChip(label: string, tone: UiTone = "neutral"): HTMLElement {
  const chip = document.createElement("span");
  chip.className = `nw-chip nw-chip--${tone}`;
  chip.dataset["tone"] = tone;
  chip.textContent = label;
  return chip;
}

export interface CardOptions {
  tone?: UiTone;
  selected?: boolean;
  interactive?: boolean;
  eyebrow?: string;
}

export function createCard(titleText: string, bodyText: string, options: CardOptions = {}): HTMLElement {
  const card = document.createElement(options.interactive ? "button" : "article");
  card.className = "nw-card";
  card.dataset["tone"] = options.tone ?? "neutral";
  if (options.interactive) {
    (card as HTMLButtonElement).type = "button";
    card.classList.add("nw-card--interactive");
  }
  if (options.selected) {
    card.dataset["selected"] = "true";
    card.setAttribute("aria-pressed", options.interactive ? "true" : "false");
  }
  if (options.eyebrow) {
    const eyebrow = document.createElement("span");
    eyebrow.className = "nw-card__eyebrow";
    eyebrow.textContent = options.eyebrow;
    card.appendChild(eyebrow);
  }
  const title = document.createElement("h3");
  title.className = "nw-card__title";
  title.textContent = titleText;
  card.appendChild(title);
  const body = document.createElement("p");
  body.className = "nw-card__body";
  body.textContent = bodyText;
  card.appendChild(body);
  return card;
}

export interface UiTab {
  id: string;
  label: string;
  content: HTMLElement;
}

export interface TabsController {
  root: HTMLElement;
  activeId: () => string;
  select: (id: string) => void;
}

let tabsInstance = 0;

export function createTabs(tabs: readonly UiTab[], initialId?: string): TabsController {
  const instanceId = ++tabsInstance;
  const root = document.createElement("div");
  root.className = "nw-tabs-component";
  const nav = document.createElement("div");
  nav.className = "nw-tabs";
  nav.setAttribute("role", "tablist");
  root.appendChild(nav);
  const panels = document.createElement("div");
  panels.className = "nw-tabs-component__panels";
  root.appendChild(panels);

  const buttons = new Map<string, HTMLButtonElement>();
  const contentPanels = new Map<string, HTMLElement>();
  let active = tabs.some((tab) => tab.id === initialId) ? initialId! : (tabs[0]?.id ?? "");

  function select(id: string): void {
    if (!contentPanels.has(id)) return;
    active = id;
    for (const [tabId, button] of buttons) {
      button.setAttribute("aria-selected", String(tabId === id));
      button.tabIndex = tabId === id ? 0 : -1;
    }
    for (const [tabId, panel] of contentPanels) panel.hidden = tabId !== id;
  }

  function focusTab(id: string): void {
    select(id);
    buttons.get(id)?.focus();
  }

  function moveFocus(from: string, direction: -1 | 1): void {
    const ids = tabs.map((tab) => tab.id);
    const index = ids.indexOf(from);
    if (index < 0 || ids.length === 0) return;
    focusTab(ids[(index + direction + ids.length) % ids.length]!);
  }

  for (const tab of tabs) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "nw-tab";
    button.textContent = tab.label;
    button.setAttribute("role", "tab");
    button.dataset["tab"] = tab.id;
    button.id = `nw-tab-${instanceId}-${tab.id}`;
    button.setAttribute("aria-controls", `nw-tab-panel-${instanceId}-${tab.id}`);
    button.addEventListener("click", () => select(tab.id));
    button.addEventListener("keydown", (event) => {
      if (event.key === "ArrowRight") {
        event.preventDefault();
        moveFocus(tab.id, 1);
      } else if (event.key === "ArrowLeft") {
        event.preventDefault();
        moveFocus(tab.id, -1);
      } else if (event.key === "Home" && tabs[0]) {
        event.preventDefault();
        focusTab(tabs[0].id);
      } else if (event.key === "End" && tabs[tabs.length - 1]) {
        event.preventDefault();
        focusTab(tabs[tabs.length - 1]!.id);
      }
    });
    nav.appendChild(button);
    buttons.set(tab.id, button);

    const panel = document.createElement("section");
    panel.className = "nw-tab-panel";
    panel.setAttribute("role", "tabpanel");
    panel.id = `nw-tab-panel-${instanceId}-${tab.id}`;
    panel.setAttribute("aria-labelledby", button.id);
    panel.dataset["tabPanel"] = tab.id;
    panel.appendChild(tab.content);
    panels.appendChild(panel);
    contentPanels.set(tab.id, panel);
  }
  select(active);
  return { root, activeId: () => active, select };
}

export function createDisclosure(summaryText: string, content: HTMLElement): HTMLDetailsElement {
  const details = document.createElement("details");
  details.className = "nw-disclosure";
  const summary = document.createElement("summary");
  summary.textContent = summaryText;
  details.appendChild(summary);
  const body = document.createElement("div");
  body.className = "nw-disclosure__body";
  body.appendChild(content);
  details.appendChild(body);
  return details;
}

export interface StatePanelOptions {
  title: string;
  message: string;
  state: "empty" | "loading" | "warning" | "error" | "locked";
}

export function createStatePanel(options: StatePanelOptions): HTMLElement {
  const panel = document.createElement("section");
  panel.className = `nw-state nw-state--${options.state}`;
  panel.dataset["uiState"] = options.state;
  panel.setAttribute("role", options.state === "error" ? "alert" : "status");
  if (options.state === "loading") panel.setAttribute("aria-busy", "true");

  const marker = document.createElement("span");
  marker.className = "nw-state__marker";
  marker.setAttribute("aria-hidden", "true");
  panel.appendChild(marker);
  const copy = document.createElement("div");
  const title = document.createElement("strong");
  title.textContent = options.title;
  copy.appendChild(title);
  const message = document.createElement("p");
  message.textContent = options.message;
  copy.appendChild(message);
  panel.appendChild(copy);
  return panel;
}

export function createDataTable(
  captionText: string,
  headers: readonly string[],
  rows: readonly (readonly string[])[]
): HTMLElement {
  const wrap = document.createElement("div");
  wrap.className = "nw-table-wrap";
  const table = document.createElement("table");
  table.className = "nw-table";
  const caption = document.createElement("caption");
  caption.textContent = captionText;
  table.appendChild(caption);
  const thead = document.createElement("thead");
  const headerRow = document.createElement("tr");
  for (const text of headers) {
    const th = document.createElement("th");
    th.scope = "col";
    th.textContent = text;
    headerRow.appendChild(th);
  }
  thead.appendChild(headerRow);
  table.appendChild(thead);
  const tbody = document.createElement("tbody");
  for (const row of rows) {
    const tr = document.createElement("tr");
    for (const text of row) {
      const td = document.createElement("td");
      td.textContent = text;
      tr.appendChild(td);
    }
    tbody.appendChild(tr);
  }
  table.appendChild(tbody);
  wrap.appendChild(table);
  return wrap;
}
