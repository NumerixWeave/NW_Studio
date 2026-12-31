/** Dialog that starts a document from one of the provider's example configurations. */

import type { Template } from "../platform/api.generated.ts";
import { createChip, decorateControl } from "../ui/components.ts";

export interface TemplatePickerOptions {
  load: () => Promise<readonly Template[]>;
  onPick: (template: Template) => void;
}

/** A template that carries a whole document; patch templates only change an existing one. */
export function templateDocument(template: Template): unknown {
  return template.body.kind === "document" ? template.body.document : undefined;
}

export function closeTemplatePicker(host: HTMLElement): void {
  host.querySelector("[data-template-picker]")?.remove();
}

export function openTemplatePicker(host: HTMLElement, options: TemplatePickerOptions): void {
  closeTemplatePicker(host);
  const returnFocus = document.activeElement;
  const dialog = document.createElement("section");
  dialog.className = "nw-template-picker";
  dialog.setAttribute("data-template-picker", "");
  dialog.setAttribute("role", "dialog");
  dialog.setAttribute("aria-label", "Start from an example");
  const heading = document.createElement("h2");
  heading.textContent = "Start from an example";
  const close = document.createElement("button");
  close.type = "button";
  close.className = "nw-button nw-button--quiet nw-button--small";
  close.textContent = "Close";
  const search = document.createElement("input");
  search.type = "search";
  search.placeholder = "Filter examples";
  search.setAttribute("aria-label", "Filter examples");
  decorateControl(search);
  const status = document.createElement("p");
  status.setAttribute("role", "status");
  status.textContent = "Loading examples…";
  const list = document.createElement("ul");
  dialog.append(heading, close, search, status, list);
  host.appendChild(dialog);
  search.focus();

  const dismiss = (): void => {
    dialog.remove();
    if (returnFocus instanceof HTMLElement) returnFocus.focus();
  };
  close.addEventListener("click", dismiss);
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "Escape") dismiss();
  });
  const filter = (): void => {
    const query = search.value.trim().toLowerCase();
    for (const item of list.children) {
      (item as HTMLElement).hidden = query !== "" && !(item.textContent ?? "").toLowerCase().includes(query);
    }
  };
  search.addEventListener("input", filter);

  options.load().then(
    (templates) => {
      const documents = templates.filter((template) => templateDocument(template) !== undefined);
      status.textContent = documents.length === 0 ? "This application offers no examples." : `${documents.length} examples`;
      for (const template of documents) list.appendChild(renderTemplate(template, () => {
        dismiss();
        options.onPick(template);
      }));
      filter();
    },
    (error: unknown) => {
      status.textContent = `The examples could not be loaded: ${error instanceof Error ? error.message : String(error)}`;
    }
  );
}

function renderTemplate(template: Template, onPick: () => void): HTMLElement {
  const item = document.createElement("li");
  const pick = document.createElement("button");
  pick.type = "button";
  pick.className = "nw-button nw-button--secondary nw-button--small";
  pick.textContent = template.title;
  pick.setAttribute("data-template", template.id);
  pick.addEventListener("click", onPick);
  item.appendChild(pick);
  if (usesExperimentalOptions(template)) item.append(" ", createChip("Experimental", "warning"));
  if (template.validation_status !== "valid") item.append(" ", createChip(template.validation_status, "neutral"));
  const source = template["source_path"];
  const description = document.createElement("small");
  description.className = "nw-field__hint";
  description.textContent = [template.description, typeof source === "string" ? source : ""].filter(Boolean).join(" ");
  item.appendChild(description);
  return item;
}

function usesExperimentalOptions(template: Template): boolean {
  if (template["maturity"] === "experimental") return true;
  const document = templateDocument(template) as { allow_experimental?: unknown } | null | undefined;
  return document?.allow_experimental === true;
}
