/**
 * DOM builders for the workflow-card picker and the top-bar engine switch.
 * They report clicks; the caller dispatches to `reduce()`.
 */

import { createChip, createStatePanel } from "../ui/components.ts";
import { describeEngineSwitch } from "./engine_registry.ts";
import type { AppId } from "../platform/app_catalog.ts";
import type { EngineInfo, WorkflowCard, WorkflowCatalog } from "./workflow_types.ts";

const MSG_LOADING = "Loading workflows…";
const MSG_NO_WORKFLOWS = "No workflows available yet.";

function comingSoonMessage(catalog: WorkflowCatalog): string {
  return `${catalog.app.toUpperCase()} is coming soon — no workflows to choose from yet.`;
}

/** Render the choose step: workflow cards, or an empty state when there is no live catalogue or no card. */
export function renderWorkflowPicker(
  catalog: WorkflowCatalog | null,
  container: HTMLElement,
  onPick: (card: WorkflowCard) => void
): void {
  container.replaceChildren();

  if (catalog === null) {
    renderEmptyState(container, MSG_LOADING, "loading");
    return;
  }

  if (catalog.app_status !== "live") {
    renderEmptyState(container, comingSoonMessage(catalog));
    return;
  }

  if (catalog.workflows.length === 0) {
    renderEmptyState(container, MSG_NO_WORKFLOWS);
    return;
  }

  const chooser = document.createElement("section");
  chooser.className = "workflow-picker";
  chooser.setAttribute("aria-labelledby", "workflow-picker-title");
  chooser.setAttribute("data-workflow-picker", "");

  const heading = document.createElement("header");
  heading.className = "workflow-picker-heading";

  const headingCopy = document.createElement("div");
  const eyebrow = document.createElement("p");
  eyebrow.className = "workflow-picker-eyebrow";
  eyebrow.textContent = "Simulation setup";
  headingCopy.appendChild(eyebrow);
  const title = document.createElement("h1");
  title.id = "workflow-picker-title";
  title.textContent = "Choose a workflow";
  headingCopy.appendChild(title);
  const intro = document.createElement("p");
  intro.className = "workflow-picker-intro";
  intro.textContent = "Start from a verified setup path. Support and evidence labels come directly from the live catalogue.";
  headingCopy.appendChild(intro);
  heading.appendChild(headingCopy);
  heading.appendChild(createChip(`${catalog.workflows.length} available`, "info"));
  chooser.appendChild(heading);

  const tools = document.createElement("div");
  tools.className = "workflow-picker-tools";
  const searchLabel = document.createElement("label");
  searchLabel.className = "workflow-picker-search";
  searchLabel.htmlFor = "workflow-picker-search";
  const searchCaption = document.createElement("span");
  searchCaption.textContent = "Search workflows";
  searchLabel.appendChild(searchCaption);
  const search = document.createElement("input");
  search.id = "workflow-picker-search";
  search.type = "search";
  search.className = "nw-control";
  search.placeholder = "Mechanics, damage, thermal…";
  search.autocomplete = "off";
  search.setAttribute("data-workflow-search", "");
  searchLabel.appendChild(search);
  tools.appendChild(searchLabel);

  const resultCount = document.createElement("p");
  resultCount.className = "workflow-picker-results";
  resultCount.setAttribute("aria-live", "polite");
  resultCount.setAttribute("data-workflow-results", "");
  tools.appendChild(resultCount);
  chooser.appendChild(tools);

  const grid = document.createElement("div");
  grid.className = "workflow-picker-grid";
  grid.setAttribute("data-workflow-picker-grid", "");

  for (const card of catalog.workflows) {
    grid.appendChild(buildCard(card, onPick));
  }
  chooser.appendChild(grid);

  const noMatches = createStatePanel({
    state: "empty",
    title: "No matching workflows",
    message: "Try a broader title or physical purpose.",
  });
  noMatches.classList.add("workflow-picker-no-matches");
  noMatches.setAttribute("data-workflow-no-matches", "");
  noMatches.hidden = true;
  chooser.appendChild(noMatches);

  const updateResults = (): void => {
    const query = search.value.trim().toLocaleLowerCase();
    let visible = 0;
    for (const card of grid.querySelectorAll<HTMLElement>("[data-workflow-card]")) {
      const haystack = card.dataset["workflowSearchText"] ?? "";
      card.hidden = query.length > 0 && !haystack.includes(query);
      if (!card.hidden) visible += 1;
    }
    resultCount.textContent = query
      ? `${visible} of ${catalog.workflows.length} workflows shown`
      : `${catalog.workflows.length} workflows shown`;
    noMatches.hidden = visible !== 0;
    grid.hidden = visible === 0;
  };

  search.addEventListener("input", updateResults);
  updateResults();
  container.appendChild(chooser);
}

function renderEmptyState(
  container: HTMLElement,
  message: string,
  state: "empty" | "loading" = "empty"
): void {
  const empty = createStatePanel({
    state,
    title: state === "loading" ? "Loading catalogue" : "Workflow catalogue",
    message,
  });
  empty.classList.add("workflow-picker-empty");
  empty.setAttribute("data-workflow-picker-empty", "");
  container.appendChild(empty);
}

function buildCard(card: WorkflowCard, onPick: (card: WorkflowCard) => void): HTMLElement {
  const el = document.createElement("button");
  el.type = "button";
  el.className = "workflow-card nw-card nw-card--interactive";
  el.setAttribute("data-workflow-card", card.id);
  el.setAttribute("aria-label", card.title);
  el.dataset["workflowSearchText"] = `${card.title} ${card.description}`.toLocaleLowerCase();

  const top = document.createElement("span");
  top.className = "workflow-card-top";
  const status = createChip(card.ui_status, statusTone(card.ui_status));
  status.setAttribute("data-workflow-card-status", card.ui_status);
  top.appendChild(status);
  const confidence = createChip(
    `${card.confidence} confidence`,
    confidenceTone(card.confidence)
  );
  confidence.setAttribute("data-workflow-card-confidence", card.confidence);
  top.appendChild(confidence);
  el.appendChild(top);

  const title = document.createElement("h3");
  title.className = "workflow-card-title";
  title.textContent = card.title;
  el.appendChild(title);

  const desc = document.createElement("p");
  desc.className = "workflow-card-description";
  desc.textContent = card.description;
  el.appendChild(desc);

  const metadata = document.createElement("span");
  metadata.className = "workflow-card-metadata";
  const evidence = document.createElement("span");
  evidence.setAttribute("data-workflow-card-evidence", card.strongest_evidence ?? "none");
  evidence.textContent = `Evidence · ${humanize(card.strongest_evidence ?? "none")}`;
  metadata.appendChild(evidence);
  const seeds = document.createElement("span");
  seeds.textContent = `${card.seed_configs.length} seed${card.seed_configs.length === 1 ? "" : "s"}`;
  metadata.appendChild(seeds);
  el.appendChild(metadata);

  el.setAttribute("data-workflow-card-confidence", card.confidence);
  el.setAttribute("data-workflow-card-status", card.ui_status);

  if (card.gate_satisfied) {
    const action = document.createElement("span");
    action.className = "workflow-card-action";
    action.textContent = "Use workflow →";
    el.appendChild(action);
    el.addEventListener("click", () => onPick(card));
  } else {
    const reason = gateReason(card);
    el.disabled = true;
    el.setAttribute("aria-disabled", "true");
    el.setAttribute("data-workflow-disabled-reason", reason);
    el.title = reason;
    const gate = document.createElement("span");
    gate.className = "workflow-card-gate";
    gate.appendChild(createChip(`gate pending · ${humanize(card.gate)}`, "locked"));
    const copy = document.createElement("span");
    copy.textContent = reason;
    gate.appendChild(copy);
    el.appendChild(gate);
  }

  return el;
}

function humanize(value: string): string {
  return value.replace(/_/g, " ");
}

function gateReason(card: WorkflowCard): string {
  return card.notes.find((note) => note.trim().length > 0)
    ?? `Requires ${humanize(card.gate)} evidence before selection.`;
}

function statusTone(status: string): "primary" | "info" | "neutral" {
  if (status === "primary") return "primary";
  if (status === "candidate") return "info";
  return "neutral";
}

function confidenceTone(confidence: string): "success" | "warning" | "locked" {
  if (confidence === "high") return "success";
  if (confidence === "medium") return "warning";
  return "locked";
}

const NO_REASON = "";

/** Render one control per engine; non-live engines are disabled with their reason as the tooltip. */
export function renderEngineSwitch(
  engines: readonly EngineInfo[],
  currentAppId: AppId | null,
  container: HTMLElement,
  onSelect: (appId: AppId) => void
): void {
  container.replaceChildren();

  const nav = document.createElement("div");
  nav.className = "engine-switch";
  nav.setAttribute("role", "group");
  nav.setAttribute("aria-label", "Engine");
  nav.setAttribute("data-engine-switch", "");

  for (const entry of describeEngineSwitch(engines)) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "engine-switch-option";
    btn.textContent = entry.label;
    btn.setAttribute("data-engine-switch-option", entry.app);
    btn.setAttribute("aria-pressed", String(entry.app === currentAppId));

    if (entry.enabled) {
      btn.addEventListener("click", () => onSelect(entry.app));
    } else {
      btn.disabled = true;
      btn.title = entry.reason ?? NO_REASON;
      btn.setAttribute("data-engine-switch-reason", entry.reason ?? NO_REASON);
    }

    nav.appendChild(btn);
  }

  container.appendChild(nav);
}
