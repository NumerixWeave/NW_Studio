/** "Find any setting": a search box that leads to a field, wherever it is shown. */

import { searchFields } from "../schema/field_index.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { decorateControl } from "../ui/components.ts";

export interface FieldSearchOptions {
  schema: () => JsonSchema | null;
  onPick: (pointer: string) => void;
}

export interface FieldSearch {
  root: HTMLElement;
  /** Clear the query, and hide the box when there is no schema to search. */
  reset(): void;
}

export function createFieldSearch(options: FieldSearchOptions): FieldSearch {
  const root = document.createElement("div");
  root.className = "nw-field-search";
  root.setAttribute("role", "search");
  const label = document.createElement("label");
  label.htmlFor = "nw-field-search-input";
  label.textContent = "Find any setting";
  const input = document.createElement("input");
  input.id = "nw-field-search-input";
  input.type = "search";
  input.autocomplete = "off";
  input.setAttribute("data-field-search", "");
  decorateControl(input);
  const status = document.createElement("p");
  status.className = "nw-field-search__status";
  status.setAttribute("role", "status");
  const list = document.createElement("ul");
  list.className = "nw-field-search__results";
  root.append(label, input, status, list);

  function paint(): void {
    list.replaceChildren();
    const schema = options.schema();
    const query = input.value.trim();
    if (schema === null || query.length < 2) {
      status.textContent = "";
      return;
    }
    const { hits, total } = searchFields(schema, query);
    status.textContent =
      total === 0 ? "No setting found" : total > hits.length ? `First ${hits.length} of ${total}` : "";
    for (const hit of hits) {
      const item = document.createElement("li");
      const button = document.createElement("button");
      button.type = "button";
      button.setAttribute("data-field-hit", hit.pointer);
      if (hit.description) button.title = hit.description;
      const name = document.createElement("strong");
      name.textContent = hit.label;
      const path = document.createElement("small");
      path.textContent = hit.path;
      button.append(name, path);
      button.addEventListener("click", () => options.onPick(hit.pointer));
      item.appendChild(button);
      list.appendChild(item);
    }
  }

  function reset(): void {
    input.value = "";
    root.hidden = options.schema() === null;
    paint();
  }

  input.addEventListener("input", paint);
  input.addEventListener("keydown", (event) => {
    if (event.key === "Escape") reset();
    if (event.key === "Enter") list.querySelector<HTMLButtonElement>("button")?.click();
  });
  reset();
  return { root, reset };
}
