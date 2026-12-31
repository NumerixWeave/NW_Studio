/**
 * Provider diagnostic inspector. Structural and semantic findings share one
 * model. Issues remain listed when a guided page omits the field.
 */

import type { SuggestedFix } from "../platform/api.generated.ts";
import { EVALUATED_EVENT, type EvaluationSnapshot } from "../platform/evaluation_controller.ts";
import {
  applySuggestedFix,
  formatFixPreview,
  previewSuggestedFix,
  type FixPreview,
} from "../platform/fix_controller.ts";
import type { UnifiedDiagnostic } from "../platform/field_state.ts";
import type { DocumentStore } from "../platform/document_store.ts";
import type { EvaluationController } from "../platform/evaluation_controller.ts";
import { focusFieldByPath } from "../issues_pane.ts";

export interface DiagnosticInspectorOptions {
  formRoot?: HTMLElement | null;
  /** Open a field that the current page does not show. */
  onReveal?: (pointer: string) => void;
  store?: DocumentStore;
  evaluation?: EvaluationController;
  eventTarget?: EventTarget;
  onPreviewFix?: (preview: FixPreview) => void;
  onApplyFix?: (preview: FixPreview) => void;
}

export interface DiagnosticInspector {
  render(snapshot: EvaluationSnapshot): void;
  destroy(): void;
}

export function mountDiagnosticInspector(
  container: HTMLElement,
  options: DiagnosticInspectorOptions = {}
): DiagnosticInspector {
  const target = options.eventTarget ?? document;
  const handle = (event: Event): void => {
    inspector.render((event as CustomEvent<EvaluationSnapshot>).detail);
  };
  target.addEventListener(EVALUATED_EVENT, handle);
  const inspector: DiagnosticInspector = {
    render(snapshot) {
      renderDiagnosticSnapshot(snapshot, container, options);
    },
    destroy() {
      target.removeEventListener(EVALUATED_EVENT, handle);
    },
  };
  const initial = options.evaluation?.snapshot();
  if (initial) inspector.render(initial);
  return inspector;
}

export function renderDiagnosticSnapshot(
  snapshot: EvaluationSnapshot,
  container: HTMLElement,
  options: DiagnosticInspectorOptions = {}
): void {
  renderUnifiedIssues(snapshot.diagnostics, snapshot.suggestedFixes ?? [], container, {
    formRoot: options.formRoot,
    onReveal: options.onReveal,
    store: options.store,
    evaluation: options.evaluation,
    document: snapshot.document,
    onPreviewFix: options.onPreviewFix,
    onApplyFix: options.onApplyFix,
  });
}

export function renderUnifiedIssues(
  diagnostics: readonly UnifiedDiagnostic[],
  suggestedFixes: readonly SuggestedFix[],
  container: HTMLElement,
  options: DiagnosticInspectorOptions & { document?: EvaluationSnapshot["document"] } = {}
): void {
  container.replaceChildren();
  const formRoot =
    options.formRoot ?? document.getElementById("mount-form-sections") ?? document.body;

  if (diagnostics.length === 0 && suggestedFixes.length === 0) {
    const empty = document.createElement("p");
    empty.className = "issues-empty";
    empty.setAttribute("data-issues-empty", "");
    empty.textContent = "No issues. ✓";
    container.appendChild(empty);
    return;
  }

  const grouped = groupByKind(diagnostics);
  for (const [kind, items] of grouped) {
    const section = document.createElement("section");
    section.className = `issues-section issues-${kind}`;
    section.setAttribute("data-issues-section", kind);
    const heading = document.createElement("h3");
    heading.className = "issues-heading";
    heading.textContent = kindLabel(kind);
    section.appendChild(heading);
    const list = document.createElement("ul");
    list.className = "issues-list";
    for (const diagnostic of items) {
      list.appendChild(buildDiagnosticEntry(diagnostic, formRoot, options));
    }
    section.appendChild(list);
    container.appendChild(section);
  }

  if (suggestedFixes.length > 0) {
    container.appendChild(buildFixSection(suggestedFixes, options));
  }
}

function buildDiagnosticEntry(
  diagnostic: UnifiedDiagnostic,
  formRoot: HTMLElement,
  options: DiagnosticInspectorOptions
): HTMLLIElement {
  const li = document.createElement("li");
  li.className = `issues-entry issues-entry--${diagnostic.severity}`;
  li.setAttribute("data-issues-entry", diagnostic.kind);
  li.setAttribute("data-diagnostic-source", diagnostic.source);
  li.setAttribute("data-diagnostic-kind", diagnostic.kind);
  li.setAttribute("data-diagnostic-pointer", diagnostic.pointer);

  const badge = document.createElement("span");
  badge.className = `issues-badge issues-badge--${diagnostic.severity}`;
  badge.textContent = diagnostic.severity;
  li.appendChild(badge);

  const pathEl = document.createElement("span");
  pathEl.className = "issues-path";
  pathEl.textContent = diagnostic.pointer || "(document)";
  li.appendChild(pathEl);

  const msg = document.createElement("span");
  msg.className = "issues-msg";
  msg.textContent = diagnostic.message;
  li.appendChild(msg);

  const meta = document.createElement("span");
  meta.className = "issues-meta";
  meta.textContent = `${diagnostic.kind} · ${diagnostic.source}`;
  li.appendChild(meta);

  const focusPath = slashPath(diagnostic.pointer);
  const hasControl = Boolean(findField(formRoot, diagnostic.pointer));
  li.setAttribute("data-focus-path", focusPath);
  li.setAttribute("data-field-visible", hasControl ? "true" : "false");
  li.setAttribute("tabindex", "0");
  li.setAttribute("role", "button");
  li.setAttribute(
    "aria-label",
    hasControl
      ? `Go to ${focusPath}: ${diagnostic.message}`
      : `Issue at ${focusPath || "document"} (no guided control): ${diagnostic.message}`
  );
  const focus = (): void => {
    // The page may have changed since this list was drawn.
    const field = findField(formRoot, diagnostic.pointer);
    if (field && isReachable(field, formRoot)) focusField(formRoot, diagnostic.pointer);
    else if (diagnostic.pointer) options.onReveal?.(diagnostic.pointer);
  };
  li.addEventListener("click", focus);
  li.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      focus();
    }
  });

  for (const hint of diagnostic.recoveryHints) {
    const recovery = document.createElement("span");
    recovery.className = "issues-recovery";
    recovery.setAttribute("data-recovery-action", hint.action);
    recovery.textContent = hint.message || hint.action;
    li.appendChild(recovery);
  }

  for (const fix of diagnostic.fixes) {
    li.appendChild(buildFixActions(fix, options));
  }
  return li;
}

function buildFixSection(
  fixes: readonly SuggestedFix[],
  options: DiagnosticInspectorOptions & { document?: EvaluationSnapshot["document"] }
): HTMLElement {
  const section = document.createElement("section");
  section.className = "issues-section issues-fixes";
  section.setAttribute("data-issues-section", "fixes");
  const heading = document.createElement("h3");
  heading.className = "issues-heading";
  heading.textContent = "Suggested fixes";
  section.appendChild(heading);
  const list = document.createElement("ul");
  list.className = "issues-list";
  for (const fix of fixes) {
    const li = document.createElement("li");
    li.className = "issues-entry issues-entry--fix";
    li.setAttribute("data-issues-entry", "fix");
    const title = document.createElement("span");
    title.className = "issues-title";
    title.textContent = fix.title;
    li.appendChild(title);
    if (fix.description) {
      const msg = document.createElement("span");
      msg.className = "issues-msg";
      msg.textContent = fix.description;
      li.appendChild(msg);
    }
    li.appendChild(buildFixActions(fix, options));
    list.appendChild(li);
  }
  section.appendChild(list);
  return section;
}

function buildFixActions(
  fix: SuggestedFix,
  options: DiagnosticInspectorOptions & { document?: EvaluationSnapshot["document"] }
): HTMLElement {
  const actions = document.createElement("div");
  actions.className = "issues-fix-actions";
  actions.setAttribute("data-suggested-fix", fix.title);

  const previewHost = document.createElement("pre");
  previewHost.className = "issues-fix-preview";
  previewHost.setAttribute("data-fix-preview", fix.title);
  previewHost.hidden = true;

  const previewBtn = document.createElement("button");
  previewBtn.type = "button";
  previewBtn.className = "nw-button nw-button--secondary nw-button--small";
  previewBtn.textContent = "Preview fix";
  previewBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    const documentState = options.store?.getState() ?? options.document;
    if (!documentState) return;
    const preview = previewSuggestedFix(documentState, fix);
    previewHost.hidden = false;
    previewHost.textContent = formatFixPreview(preview);
    options.onPreviewFix?.(preview);
  });

  const applyBtn = document.createElement("button");
  applyBtn.type = "button";
  applyBtn.className = "nw-button nw-button--primary nw-button--small";
  applyBtn.textContent = "Apply fix";
  applyBtn.addEventListener("click", (event) => {
    event.stopPropagation();
    const store = options.store;
    const documentState = store?.getState() ?? options.document;
    if (!store || !documentState) return;
    const preview = previewSuggestedFix(documentState, fix);
    previewHost.hidden = false;
    previewHost.textContent = formatFixPreview(preview);
    options.onPreviewFix?.(preview);
    applySuggestedFix(store, preview, options.evaluation);
    options.onApplyFix?.(preview);
  });

  actions.append(previewBtn, applyBtn, previewHost);
  return actions;
}

function groupByKind(diagnostics: readonly UnifiedDiagnostic[]): Array<[string, UnifiedDiagnostic[]]> {
  const order = ["structural", "semantic", "support", "resource", "compatibility"];
  const buckets = new Map<string, UnifiedDiagnostic[]>();
  for (const diagnostic of diagnostics) {
    const list = buckets.get(diagnostic.kind) ?? [];
    list.push(diagnostic);
    buckets.set(diagnostic.kind, list);
  }
  const ordered: Array<[string, UnifiedDiagnostic[]]> = [];
  for (const kind of order) {
    const items = buckets.get(kind);
    if (items && items.length > 0) ordered.push([kind, items]);
  }
  for (const [kind, items] of buckets) {
    if (!order.includes(kind)) ordered.push([kind, items]);
  }
  return ordered;
}

function kindLabel(kind: string): string {
  switch (kind) {
    case "structural":
      return "Structural";
    case "semantic":
      return "Semantic";
    case "support":
      return "Support";
    case "resource":
      return "Resources";
    case "compatibility":
      return "Compatibility";
    default:
      return kind;
  }
}

function slashPath(pointer: string): string {
  if (!pointer || pointer === "/") return "";
  return pointer.startsWith("/") ? pointer.slice(1) : pointer;
}

function findField(formRoot: HTMLElement, pointer: string): HTMLElement | null {
  const candidates = [pointer, slashPath(pointer), pointer.replace(/\//g, ".")];
  for (const path of candidates) {
    if (!path) continue;
    const escaped = cssEscape(path);
    const el =
      formRoot.querySelector<HTMLElement>(`[data-pointer="${escaped}"]`) ??
      formRoot.querySelector<HTMLElement>(`[data-path="${escaped}"]`);
    if (el) return el;
  }
  return null;
}

/** A control in a filtered section or a closed block exists but cannot take the focus. */
function isReachable(field: HTMLElement, formRoot: HTMLElement): boolean {
  for (let node: HTMLElement | null = field; node && node !== formRoot; node = node.parentElement) {
    if (node.hidden || (node instanceof HTMLDetailsElement && !node.open)) return false;
  }
  return true;
}

function focusField(formRoot: HTMLElement, pointer: string): void {
  const el = findField(formRoot, pointer);
  if (el) {
    if (typeof el.scrollIntoView === "function") {
      el.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
    el.focus();
    return;
  }
  focusFieldByPath(slashPath(pointer), formRoot);
}

function cssEscape(value: string): string {
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") return CSS.escape(value);
  return value.replace(/["\\]/g, "\\$&");
}
