/**
 * Overview of the experimental options of the current application: which exist, which the
 * document uses, and the switch that permits them.
 */

import { createChip, createSwitch, decorateControl } from "../ui/components.ts";
import {
  experimentalUses,
  hasOptIn,
  listExperimentalOptions,
  matchesOption,
  OPT_IN_FIELD,
  type ExperimentalOption,
  type ExperimentalUse,
} from "./experimental.ts";
import { parsePointer } from "./schema_pointer.ts";
import type { JsonSchema } from "./schema_types.ts";

export interface ExperimentalPanelOptions {
  schema: JsonSchema;
  document: unknown;
  readOnly?: boolean;
  /** Filter text, kept by the caller because the panel is drawn again after every evaluation. */
  query?: string;
  onQuery?: (query: string) => void;
  onAllow: (allowed: boolean) => void;
  /** Bring the field at this pointer into view in the complete editor. */
  onShow: (pointer: string) => void;
}

/** Null when the schema has no experimental options. */
export function renderExperimentalPanel(options: ExperimentalPanelOptions): HTMLElement | null {
  const entries = listExperimentalOptions(options.schema);
  if (entries.length === 0) return null;
  const uses = experimentalUses(options.schema, options.document);
  const allowed = optInOf(options.document);
  const missing = uses.length > 0 && !allowed && hasOptIn(options.schema);

  const panel = document.createElement("details");
  panel.className = "nw-experimental-panel";
  panel.setAttribute("data-experimental-panel", "");
  panel.setAttribute("data-experimental-in-use", String(uses.length));
  const summary = document.createElement("summary");
  summary.textContent = "Experimental options ";
  summary.appendChild(createChip(`${uses.length} in use`, uses.length > 0 ? "warning" : "neutral"));
  if (missing) {
    const needed = createChip("Not allowed yet", "danger");
    needed.setAttribute("data-experimental-missing-opt-in", "");
    summary.append(" ", needed);
  }
  panel.appendChild(summary);

  const note = document.createElement("p");
  note.className = "nw-field__hint";
  note.textContent =
    "Experimental options may change or be removed in any release. A configuration that uses one must allow them.";
  panel.appendChild(note);

  if (hasOptIn(options.schema)) {
    const toggle = createSwitch({
      id: "nw-allow-experimental",
      label: "Allow experimental options",
      checked: allowed,
      disabled: options.readOnly === true,
      hint: `Sets ${OPT_IN_FIELD} in the configuration`,
    });
    const input = toggle.querySelector<HTMLInputElement>("input")!;
    input.setAttribute("data-experimental-opt-in", "");
    input.addEventListener("change", () => options.onAllow(input.checked));
    panel.appendChild(toggle);
  }

  const search = document.createElement("input");
  search.type = "search";
  decorateControl(search);
  search.id = "nw-experimental-search";
  search.placeholder = "Filter options";
  search.setAttribute("aria-label", "Filter experimental options");
  panel.appendChild(search);

  const list = document.createElement("ul");
  list.className = "nw-experimental-panel__list";
  const ordered = [...entries].sort((a, b) => Number(isUsed(b, uses)) - Number(isUsed(a, uses)));
  for (const entry of ordered) list.appendChild(renderEntry(entry, uses, options));
  panel.appendChild(list);
  const applyFilter = (): void => {
    const query = search.value.trim().toLowerCase();
    for (const item of list.children) {
      (item as HTMLElement).hidden = query !== "" && !(item.textContent ?? "").toLowerCase().includes(query);
    }
  };
  search.value = options.query ?? "";
  search.addEventListener("input", () => {
    options.onQuery?.(search.value);
    applyFilter();
  });
  applyFilter();
  return panel;
}

function renderEntry(
  entry: ExperimentalOption,
  uses: readonly ExperimentalUse[],
  options: ExperimentalPanelOptions
): HTMLElement {
  const item = document.createElement("li");
  item.setAttribute("data-experimental-option", entry.pointer);
  const used = uses.filter((use) => matchesOption(entry.pointer, use.pointer));
  const path = document.createElement("code");
  path.textContent = readablePath(entry.pointer);
  item.appendChild(path);
  if (entry.values.length > 0) {
    const values = document.createElement("span");
    values.textContent = ` = ${entry.values.map((value) => String(value)).join(" | ")}`;
    item.appendChild(values);
  }
  if (used.length > 0) {
    const chip = createChip("In use", "warning");
    chip.setAttribute("data-experimental-used", "");
    item.append(" ", chip);
  }
  const show = document.createElement("button");
  show.type = "button";
  show.className = "nw-button nw-button--quiet nw-button--small";
  show.textContent = "Show";
  show.setAttribute("aria-label", `Show ${readablePath(entry.pointer)}`);
  show.setAttribute("data-experimental-show", entry.pointer);
  show.addEventListener("click", () => options.onShow(used[0]?.pointer ?? entry.pointer));
  item.append(" ", show);
  if (entry.description) {
    const description = document.createElement("small");
    description.className = "nw-field__hint";
    description.textContent = entry.description;
    item.appendChild(description);
  }
  return item;
}

function isUsed(entry: ExperimentalOption, uses: readonly ExperimentalUse[]): boolean {
  return uses.some((use) => matchesOption(entry.pointer, use.pointer));
}

function optInOf(document: unknown): boolean {
  if (document === null || typeof document !== "object") return false;
  return (document as Record<string, unknown>)[OPT_IN_FIELD] === true;
}

/** A list position reads as `[]`, for example `materials[].Law`. */
function readablePath(pointer: string): string {
  return parsePointer(pointer)
    .map((token, index) => (token === "*" ? "[]" : index === 0 ? token : `.${token}`))
    .join("");
}
