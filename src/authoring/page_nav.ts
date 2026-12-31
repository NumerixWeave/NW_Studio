/**
 * Provider-defined page navigation. Page ids are strings supplied by the
 * profile; adding, removing, or reordering a page is a data change.
 */

import type { AuthoringPage, AuthoringProfile, AuthoringView, UiStateRef } from "./authoring_types.ts";
import { evaluateCondition } from "./conditions.ts";
import type { PageStatus } from "./page_summary.ts";

/** Reserved complete-configuration page. Always appended; never a provider union member. */
export const COMPLETE_PAGE_ID = "complete";
export const COMPLETE_PAGE_TITLE = "Complete configuration";

export interface NavPage {
  id: string;
  title: string;
  reachable: boolean;
  disabledReason?: string;
  kind: "provider" | "complete";
}

export interface PageNavContext {
  eyebrow?: string;
  title?: string;
  detail?: string;
  /** Stored on `data-active-workflow` for shared chrome (workflow id, not label). */
  activeId?: string;
  /** State of a page as far as it is known; null shows nothing. */
  statusOf?: (pageId: string) => PageStatus | null;
}

export function completePageId(usedIds: Iterable<string>): string {
  const used = new Set(usedIds);
  if (!used.has(COMPLETE_PAGE_ID)) return COMPLETE_PAGE_ID;
  let n = 2;
  while (used.has(`${COMPLETE_PAGE_ID}-${n}`)) n += 1;
  return `${COMPLETE_PAGE_ID}-${n}`;
}

export function pagesFromProfile(
  profile: AuthoringProfile,
  options: {
    viewId?: string;
    document?: unknown;
    uiState?: readonly UiStateRef[];
    includeComplete?: boolean;
  } = {}
): NavPage[] {
  const view = selectView(profile, options.viewId);
  const document = options.document ?? {};
  const pages: NavPage[] = view.pages.map((page) => {
    const reachable = pageIsReachable(page, document, options.uiState);
    return {
      id: page.id,
      title: page.title,
      reachable,
      kind: "provider",
      disabledReason: reachable ? undefined : "not available in the current document",
    };
  });
  if (options.includeComplete !== false) {
    pages.push({
      id: completePageId(pages.map((page) => page.id)),
      title: COMPLETE_PAGE_TITLE,
      reachable: true,
      kind: "complete",
    });
  }
  return pages;
}

export function selectView(profile: AuthoringProfile, viewId?: string): AuthoringView {
  if (viewId) {
    const found = profile.views.find((view) => view.id === viewId);
    if (found) return found;
  }
  return profile.views[0] as AuthoringView;
}

export function pageIsReachable(
  page: AuthoringPage,
  document: unknown,
  uiState: readonly UiStateRef[] = []
): boolean {
  const resolved = uiState.find((entry) => entry.pointer === `/pages/${page.id}` || entry.pointer === page.id);
  if (resolved) return resolved.visible !== false && resolved.enabled !== false;
  if (page.visible_when) return evaluateCondition(page.visible_when, document);
  return true;
}

export function firstReachableProviderPage(pages: readonly NavPage[]): NavPage | undefined {
  return pages.find((page) => page.kind === "provider" && page.reachable) ?? pages.find((page) => page.kind === "complete");
}

/**
 * Render a vertical page rail. Uses the existing workflow-stepper DOM contract
 * (`data-step`, `data-step-state`) so Studio chrome stays shared.
 */
export function renderPageNav(
  pages: readonly NavPage[],
  currentId: string,
  container: HTMLElement,
  onSelect: (id: string) => void,
  context: PageNavContext = {}
): void {
  container.replaceChildren();

  const contextEl = document.createElement("section");
  contextEl.className = "workflow-stepper-context";
  contextEl.setAttribute("data-page-nav-context", "");
  contextEl.setAttribute("data-active-workflow", context.activeId ?? "");
  const eyebrow = document.createElement("p");
  eyebrow.textContent = context.eyebrow ?? "Pages";
  if (eyebrow.textContent !== "") contextEl.appendChild(eyebrow);
  const title = document.createElement("strong");
  title.textContent = context.title ?? "Authoring";
  contextEl.appendChild(title);
  if (context.detail) {
    const detail = document.createElement("span");
    detail.textContent = context.detail;
    contextEl.appendChild(detail);
  }
  container.appendChild(contextEl);

  const rail = document.createElement("ol");
  rail.className = "workflow-stepper";
  rail.setAttribute("data-workflow-stepper", "");
  rail.setAttribute("data-page-nav", "");
  rail.setAttribute("aria-label", "Authoring pages");

  pages.forEach((page, index) => {
    const enabled = page.reachable;
    const isCurrent = page.id === currentId;
    const status = page.kind === "provider" && enabled ? context.statusOf?.(page.id) ?? null : null;
    const isCompleted = status?.tone === "ok";
    const stepState = isCurrent ? "current" : isCompleted ? "completed" : enabled ? "available" : "locked";

    const li = document.createElement("li");
    li.className = "workflow-stepper-item";
    li.setAttribute("data-step", page.id);
    li.setAttribute("data-page", page.id);
    li.setAttribute("data-page-kind", page.kind);
    li.setAttribute("data-step-state", stepState);
    if (isCurrent) li.setAttribute("data-current", "");

    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "workflow-stepper-button";
    btn.setAttribute("aria-current", isCurrent ? "step" : "false");
    const number = document.createElement("span");
    number.className = "workflow-stepper-number";
    number.textContent = isCompleted ? "✓" : status ? "!" : String(index + 1);
    number.setAttribute("aria-hidden", "true");
    btn.appendChild(number);
    const label = document.createElement("span");
    label.className = "workflow-stepper-label";
    const labelText = document.createElement("span");
    labelText.textContent = page.title;
    label.appendChild(labelText);
    btn.appendChild(label);

    if (status) {
      li.setAttribute("data-page-status", status.tone);
      const statusText = document.createElement("small");
      statusText.className = "workflow-stepper-status";
      statusText.textContent = status.text;
      label.appendChild(statusText);
    }

    if (enabled) {
      const name = [page.title, isCurrent ? "current step" : "", status?.text ?? ""];
      btn.setAttribute("aria-label", name.filter((part) => part !== "").join(", "));
      btn.addEventListener("click", () => onSelect(page.id));
    } else {
      const reason = page.disabledReason ?? "not available in the current document";
      btn.disabled = true;
      btn.title = reason;
      btn.setAttribute("data-step-disabled-reason", reason);
      btn.setAttribute("aria-label", `${page.title}, unavailable: ${reason}`);
      const reasonText = document.createElement("small");
      reasonText.className = "workflow-stepper-reason";
      reasonText.textContent = reason;
      label.appendChild(reasonText);
    }

    li.appendChild(btn);
    rail.appendChild(li);
  });

  container.appendChild(rail);
}
