/**
 * Generic workflow picker over provider Workflow records. Labels come from
 * provider metadata (maturity, evidence, gates, notes) — never app names.
 */

import { createChip, createStatePanel } from "../ui/components.ts";
import type { DocumentStore } from "../platform/document_store.ts";
import type { Workflow } from "../platform/api.generated.ts";
import { renderPatchPreview, type PatchPreview } from "../platform/patch_preview.ts";
import {
  createWorkflowState,
  projectWorkflowCard,
  type WorkflowCardView,
  type WorkflowStateStore,
} from "./workflow_state.ts";

export interface WorkflowPickerOptions {
  selectedId?: string | null;
  store?: DocumentStore;
  workflows?: WorkflowStateStore;
  onSelect?: (workflow: Workflow) => void;
  onApplySeed?: (workflow: Workflow, preview: PatchPreview) => void;
  onOpenComplete?: () => void;
}

export function renderWorkflowPicker(
  workflows: readonly Workflow[] | null,
  container: HTMLElement,
  options: WorkflowPickerOptions = {}
): void {
  container.replaceChildren();

  if (workflows === null) {
    container.appendChild(
      createStatePanel({
        state: "loading",
        title: "Loading workflows",
        message: "Waiting for provider workflow data.",
      })
    );
    return;
  }

  if (workflows.length === 0) {
    renderEmpty(container, options.onOpenComplete);
    return;
  }

  const chooser = document.createElement("section");
  chooser.className = "workflow-picker";
  chooser.setAttribute("aria-labelledby", "generic-workflow-picker-title");
  chooser.setAttribute("data-workflow-picker", "");
  chooser.setAttribute("data-generic-workflow-picker", "");

  const heading = document.createElement("header");
  heading.className = "workflow-picker-heading";
  const headingCopy = document.createElement("div");
  const eyebrow = document.createElement("p");
  eyebrow.className = "workflow-picker-eyebrow";
  eyebrow.textContent = "Workflows";
  headingCopy.appendChild(eyebrow);
  const title = document.createElement("h1");
  title.id = "generic-workflow-picker-title";
  title.textContent = "Choose a workflow";
  headingCopy.appendChild(title);
  const intro = document.createElement("p");
  intro.className = "workflow-picker-intro";
  intro.textContent =
    "Workflows, maturity, evidence, gates, and notes are provider data. Selecting a seed shows a patch preview before any document change.";
  headingCopy.appendChild(intro);
  heading.appendChild(headingCopy);
  heading.appendChild(createChip(`${workflows.length} available`, "info"));
  chooser.appendChild(heading);

  const tools = document.createElement("div");
  tools.className = "workflow-picker-tools";
  const searchLabel = document.createElement("label");
  searchLabel.className = "workflow-picker-search";
  searchLabel.htmlFor = "generic-workflow-picker-search";
  const searchCaption = document.createElement("span");
  searchCaption.textContent = "Search workflows";
  searchLabel.appendChild(searchCaption);
  const search = document.createElement("input");
  search.id = "generic-workflow-picker-search";
  search.type = "search";
  search.className = "nw-control";
  search.placeholder = "Title, description, or notes";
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
  for (const workflow of workflows) {
    grid.appendChild(buildCard(workflow, options));
  }
  chooser.appendChild(grid);

  const previewHost = document.createElement("div");
  previewHost.setAttribute("data-workflow-seed-preview", "");
  chooser.appendChild(previewHost);

  const noMatches = createStatePanel({
    state: "empty",
    title: "No matching workflows",
    message: "Try a broader title or description.",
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
      ? `${visible} of ${workflows.length} workflows shown`
      : `${workflows.length} workflows shown`;
    noMatches.hidden = visible !== 0;
    grid.hidden = visible === 0;
  };
  search.addEventListener("input", updateResults);
  updateResults();
  container.appendChild(chooser);
}

function renderEmpty(container: HTMLElement, onOpenComplete?: () => void): void {
  const empty = createStatePanel({
    state: "empty",
    title: "No workflows",
    message:
      "This application does not provide workflows. The complete editor remains available.",
  });
  empty.classList.add("workflow-picker-empty");
  empty.setAttribute("data-workflow-picker-empty", "");
  empty.setAttribute("data-no-workflow-provider", "");
  if (onOpenComplete) {
    const complete = document.createElement("button");
    complete.type = "button";
    complete.className = "nw-button nw-button--secondary";
    complete.setAttribute("data-open-complete", "");
    complete.textContent = "Open complete configuration";
    complete.addEventListener("click", onOpenComplete);
    empty.appendChild(complete);
  }
  container.appendChild(empty);
}

function buildCard(workflow: Workflow, options: WorkflowPickerOptions): HTMLElement {
  const view = projectWorkflowCard(workflow);
  const el = document.createElement("button");
  el.type = "button";
  el.className = "workflow-card nw-card nw-card--interactive";
  el.setAttribute("data-workflow-card", workflow.id);
  el.setAttribute("aria-label", workflow.title);
  if (options.selectedId === workflow.id) el.setAttribute("data-selected", "true");
  el.dataset["workflowSearchText"] = searchText(view);

  const top = document.createElement("span");
  top.className = "workflow-card-top";
  if (view.maturity) {
    const maturity = createChip(view.maturity, "info");
    maturity.setAttribute("data-workflow-card-maturity", view.maturity);
    top.appendChild(maturity);
  }
  if (view.gate) {
    const gateTone = view.gateSatisfied === false ? "locked" : "success";
    const gate = createChip(view.gate, gateTone);
    gate.setAttribute("data-workflow-card-gate", view.gate);
    if (view.gateSatisfied !== null) {
      gate.setAttribute("data-gate-satisfied", String(view.gateSatisfied));
    }
    top.appendChild(gate);
  }
  el.appendChild(top);

  const title = document.createElement("h3");
  title.className = "workflow-card-title";
  title.textContent = workflow.title;
  el.appendChild(title);

  if (workflow.description) {
    const desc = document.createElement("p");
    desc.className = "workflow-card-description";
    desc.textContent = workflow.description;
    el.appendChild(desc);
  }

  const metadata = document.createElement("span");
  metadata.className = "workflow-card-metadata";
  for (const evidence of view.evidence) {
    const item = document.createElement("span");
    item.setAttribute("data-workflow-card-evidence", evidence.kind);
    item.textContent = `Evidence · ${evidence.kind} · ${evidence.reference}`;
    metadata.appendChild(item);
  }
  el.appendChild(metadata);

  if (view.notes.length > 0) {
    const notes = document.createElement("ul");
    notes.setAttribute("data-workflow-card-notes", "");
    for (const note of view.notes) {
      const item = document.createElement("li");
      item.textContent = note;
      notes.appendChild(item);
    }
    el.appendChild(notes);
  }

  if (!view.selectable) {
    el.disabled = true;
    el.setAttribute("aria-disabled", "true");
    const reason = view.notes[0] ?? "Gate is not satisfied.";
    el.setAttribute("data-workflow-disabled-reason", reason);
    el.title = reason;
    return el;
  }

  el.addEventListener("click", () => {
    options.workflows?.select(workflow.id);
    options.onSelect?.(workflow);
    const host = el.closest("[data-generic-workflow-picker]")?.querySelector<HTMLElement>(
      "[data-workflow-seed-preview]"
    );
    if (!host) return;
    const ops = options.workflows
      ? options.workflows.seedPatch(workflow.id)
      : createWorkflowState([workflow]).seedPatch(workflow.id);
    if (ops.length === 0 || !options.store) {
      host.replaceChildren();
      return;
    }
    const preview = options.workflows
      ? options.workflows.previewSeed(workflow.id, options.store)
      : createWorkflowState([workflow]).previewSeed(workflow.id, options.store);
    renderPatchPreview(preview, host, {
      onApply: (confirmed) => {
        if (!options.store) return;
        if (options.workflows) {
          options.workflows.applySeed(workflow.id, options.store, confirmed);
        } else {
          createWorkflowState([workflow]).applySeed(workflow.id, options.store, confirmed);
        }
        options.onApplySeed?.(workflow, confirmed);
        host.replaceChildren();
      },
      onCancel: () => host.replaceChildren(),
    });
  });

  return el;
}

function searchText(view: WorkflowCardView): string {
  return [view.title, view.description, view.maturity, view.gate, ...view.notes]
    .filter((part): part is string => typeof part === "string" && part.length > 0)
    .join(" ")
    .toLocaleLowerCase();
}
