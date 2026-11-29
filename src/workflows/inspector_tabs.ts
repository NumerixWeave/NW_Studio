/**
 * Tabbed inspector (YAML, flowtrace, run output, issues). Every tab mounts
 * immediately so its document-level `nw:validated` listeners exist before the
 * tab is opened; only visibility toggles.
 */

export type InspectorTabId = "issues" | "yaml" | "flowtrace" | "run";

export interface InspectorTab {
  id: InspectorTabId;
  label: string;
  /** Render this tab's content into `container`; called exactly once. */
  mount: (container: HTMLElement) => void;
}

export interface InspectorTabsController {
  /** Switch the visible tab; a no-op for an unknown `id`. */
  select: (id: InspectorTabId) => void;
  activeId: () => InspectorTabId;
  /** Update a compact status badge without remounting the tab or its pane. */
  setBadge: (id: InspectorTabId, badge: InspectorTabBadge | null) => void;
}

export interface InspectorTabBadge {
  text: string;
  label: string;
  tone: "neutral" | "info" | "success" | "warning" | "danger";
}

let inspectorTabsInstance = 0;

/** Render the tab strip and one panel per tab; the first (or `initialTabId`) is visible. */
export function renderInspectorTabs(
  tabs: readonly InspectorTab[],
  container: HTMLElement,
  initialTabId?: InspectorTabId
): InspectorTabsController {
  container.replaceChildren();
  const instanceId = ++inspectorTabsInstance;

  const nav = document.createElement("div");
  nav.className = "inspector-tabs-nav nw-tabs";
  nav.setAttribute("role", "tablist");
  nav.setAttribute("aria-label", "Inspector");
  nav.setAttribute("data-inspector-tabs-nav", "");

  const panelsHost = document.createElement("div");
  panelsHost.className = "inspector-tabs-panels";
  panelsHost.setAttribute("data-inspector-tabs-panels", "");

  const buttonsByTab = new Map<InspectorTabId, HTMLButtonElement>();
  const badgesByTab = new Map<InspectorTabId, HTMLElement>();
  const panelsByTab = new Map<InspectorTabId, HTMLElement>();

  const fallback = tabs[0]?.id ?? "issues";
  let active: InspectorTabId =
    initialTabId && tabs.some((t) => t.id === initialTabId) ? initialTabId : fallback;

  function select(id: InspectorTabId): void {
    if (!panelsByTab.has(id)) return;
    active = id;
    for (const [tabId, btn] of buttonsByTab) {
      const isActive = tabId === id;
      btn.setAttribute("aria-selected", String(isActive));
      btn.tabIndex = isActive ? 0 : -1;
      btn.classList.toggle("inspector-tab--active", isActive);
    }
    for (const [tabId, panel] of panelsByTab) {
      panel.hidden = tabId !== id;
    }
  }

  function moveFocus(from: InspectorTabId, direction: -1 | 1): void {
    const ids = tabs.map((tab) => tab.id);
    const index = ids.indexOf(from);
    if (index < 0 || ids.length === 0) return;
    const next = ids[(index + direction + ids.length) % ids.length]!;
    select(next);
    buttonsByTab.get(next)?.focus();
  }

  function focusBoundary(id: InspectorTabId): void {
    select(id);
    buttonsByTab.get(id)?.focus();
  }

  function setBadge(id: InspectorTabId, badge: InspectorTabBadge | null): void {
    const element = badgesByTab.get(id);
    const button = buttonsByTab.get(id);
    if (element === undefined || button === undefined) return;
    if (badge === null) {
      element.hidden = true;
      element.textContent = "";
      element.removeAttribute("data-tone");
      button.removeAttribute("data-tab-status");
      button.removeAttribute("aria-label");
      return;
    }
    element.hidden = false;
    element.textContent = badge.text;
    element.dataset["tone"] = badge.tone;
    button.dataset["tabStatus"] = badge.tone;
    button.setAttribute("aria-label", `${button.dataset["tabLabel"]}: ${badge.label}`);
  }

  for (const tab of tabs) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "inspector-tab nw-tab";
    btn.dataset["tabLabel"] = tab.label;
    btn.setAttribute("role", "tab");
    btn.setAttribute("data-inspector-tab", tab.id);
    btn.id = `inspector-tab-${instanceId}-${tab.id}`;
    btn.setAttribute("aria-controls", `inspector-panel-${instanceId}-${tab.id}`);
    const label = document.createElement("span");
    label.className = "inspector-tab-label";
    label.textContent = tab.label;
    const badge = document.createElement("span");
    badge.className = "inspector-tab-badge";
    badge.setAttribute("data-inspector-badge", tab.id);
    badge.setAttribute("aria-hidden", "true");
    badge.hidden = true;
    btn.append(label, badge);
    btn.addEventListener("click", () => select(tab.id));
    btn.addEventListener("keydown", (event) => {
      if (event.key === "ArrowRight") {
        event.preventDefault();
        moveFocus(tab.id, 1);
      } else if (event.key === "ArrowLeft") {
        event.preventDefault();
        moveFocus(tab.id, -1);
      } else if (event.key === "Home" && tabs[0]) {
        event.preventDefault();
        focusBoundary(tabs[0].id);
      } else if (event.key === "End" && tabs[tabs.length - 1]) {
        event.preventDefault();
        focusBoundary(tabs[tabs.length - 1]!.id);
      }
    });
    nav.appendChild(btn);
    buttonsByTab.set(tab.id, btn);
    badgesByTab.set(tab.id, badge);

    const panel = document.createElement("section");
    panel.className = "inspector-tab-panel nw-tab-panel";
    panel.setAttribute("role", "tabpanel");
    panel.id = `inspector-panel-${instanceId}-${tab.id}`;
    panel.setAttribute("aria-labelledby", btn.id);
    panel.setAttribute("data-inspector-panel", tab.id);
    panelsHost.appendChild(panel);
    panelsByTab.set(tab.id, panel);

    tab.mount(panel);
  }

  container.appendChild(nav);
  container.appendChild(panelsHost);

  select(active);

  return { select, activeId: () => active, setBadge };
}
