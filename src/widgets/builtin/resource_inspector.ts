/**
 * Generic inspection renderer. Facts, diagnostics, tables, and catalogs are
 * painted before any optional preview. Studio does not interpret preview bytes.
 */

import type {
  Catalog,
  Diagnostic,
  ResourceFact,
  ResourceInspection,
  ResourcePreview,
  ResourceReference,
  ResourceTable,
} from "../../platform/api.generated.ts";
import { getResourceController } from "../../platform/resource_controller.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";

export const resourceInspectorFactory: WidgetFactory = {
  name: "resource-inspector",
  major: 1,
  minor: 0,
  acceptedOptions: ["kind", "resourceKind"],
  mount(host, context) {
    return mountResourceInspector(host, context);
  },
};

export function mountResourceInspector(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const root = document.createElement("section");
  root.className = "nw-widget-inspect";
  root.setAttribute("data-resource-inspector", "");
  const heading = document.createElement("h3");
  heading.textContent = context.profile.label || "Resource inspection";
  root.appendChild(heading);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    root.appendChild(hint);
  }
  const body = document.createElement("div");
  body.className = "nw-widget-inspect__body";
  root.appendChild(body);
  host.appendChild(root);

  let currentValue = context.value;
  const paint = (): void => {
    const controller = getResourceController();
    const inspection =
      controller?.inspectionForValue(currentValue) ?? controller?.activeInspection() ?? null;
    const catalogs = controller?.catalogs() ?? [];
    renderResourceInspection(body, inspection, catalogs);
  };

  paint();
  const controller = getResourceController();
  const unsubscribe = controller?.store.subscribe(paint);
  if (unsubscribe) context.lifecycle.onDestroy(unsubscribe);

  return {
    update(next) {
      if (next.value !== undefined) currentValue = next.value;
      paint();
    },
    destroy() {
      root.replaceChildren();
      root.remove();
    },
  };
}

export function renderResourceInspection(
  host: HTMLElement,
  inspection: ResourceInspection | null,
  catalogs: readonly Catalog[] = []
): void {
  host.replaceChildren();
  if (!inspection) {
    const empty = document.createElement("p");
    empty.className = "nw-field__hint";
    empty.setAttribute("data-resource-inspect-empty", "");
    empty.textContent = "No resource inspection is available.";
    host.appendChild(empty);
    return;
  }

  host.appendChild(renderFacts(inspection.facts ?? []));
  host.appendChild(renderDiagnostics(inspection.diagnostics ?? []));
  host.appendChild(renderTables(inspection.tables ?? []));
  host.appendChild(renderCatalogsAndReferences(inspection.references ?? [], catalogs));
  host.appendChild(renderPreview(inspection.preview));
}

function renderFacts(facts: readonly ResourceFact[]): HTMLElement {
  const section = document.createElement("section");
  section.setAttribute("data-resource-inspect-section", "facts");
  const title = document.createElement("h4");
  title.textContent = "Facts";
  section.appendChild(title);
  if (facts.length === 0) {
    section.appendChild(emptyNote("No facts."));
    return section;
  }
  const list = document.createElement("dl");
  list.className = "nw-widget-inspect__facts";
  for (const fact of facts) {
    const dt = document.createElement("dt");
    dt.textContent = fact.label;
    const dd = document.createElement("dd");
    dd.textContent = fact.unit ? `${stringify(fact.value)} ${fact.unit}` : stringify(fact.value);
    list.append(dt, dd);
  }
  section.appendChild(list);
  return section;
}

function renderDiagnostics(diagnostics: readonly Diagnostic[]): HTMLElement {
  const section = document.createElement("section");
  section.setAttribute("data-resource-inspect-section", "diagnostics");
  const title = document.createElement("h4");
  title.textContent = "Warnings";
  section.appendChild(title);
  const visible = diagnostics.filter(
    (item) => item.severity === "warning" || item.severity === "error"
  );
  if (visible.length === 0) {
    section.appendChild(emptyNote("No warnings."));
    return section;
  }
  const list = document.createElement("ul");
  list.className = "nw-widget-inspect__warnings";
  for (const item of visible) {
    const li = document.createElement("li");
    li.setAttribute("role", item.severity === "error" ? "alert" : "status");
    li.dataset["severity"] = item.severity;
    li.textContent = item.message;
    list.appendChild(li);
  }
  section.appendChild(list);
  return section;
}

function renderTables(tables: readonly ResourceTable[]): HTMLElement {
  const section = document.createElement("section");
  section.setAttribute("data-resource-inspect-section", "tables");
  const title = document.createElement("h4");
  title.textContent = "Tables";
  section.appendChild(title);
  if (tables.length === 0) {
    section.appendChild(emptyNote("No tables."));
    return section;
  }
  for (const table of tables) {
    const el = document.createElement("table");
    el.className = "nw-widget-inspect__table";
    const caption = document.createElement("caption");
    caption.textContent = table.title;
    el.appendChild(caption);
    const thead = document.createElement("thead");
    const headRow = document.createElement("tr");
    for (const column of table.columns) {
      const th = document.createElement("th");
      th.scope = "col";
      th.textContent = column.unit ? `${column.label} (${column.unit})` : column.label;
      headRow.appendChild(th);
    }
    thead.appendChild(headRow);
    el.appendChild(thead);
    const tbody = document.createElement("tbody");
    for (const row of table.rows) {
      const tr = document.createElement("tr");
      for (const cell of row) {
        const td = document.createElement("td");
        td.textContent = stringify(cell);
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    }
    el.appendChild(tbody);
    section.appendChild(el);
  }
  return section;
}

function renderCatalogsAndReferences(
  references: readonly ResourceReference[],
  catalogs: readonly Catalog[]
): HTMLElement {
  const section = document.createElement("section");
  section.setAttribute("data-resource-inspect-section", "catalogs");
  const title = document.createElement("h4");
  title.textContent = "Catalogs";
  section.appendChild(title);
  if (catalogs.length === 0 && references.length === 0) {
    section.appendChild(emptyNote("No catalogs."));
    return section;
  }
  if (catalogs.length > 0) {
    const list = document.createElement("ul");
    list.className = "nw-widget-inspect__catalogs";
    for (const catalog of catalogs) {
      const li = document.createElement("li");
      li.setAttribute("data-catalog-id", catalog.id);
      const count = catalog.entries?.length ?? 0;
      li.textContent = `${catalog.title} (${count})`;
      list.appendChild(li);
    }
    section.appendChild(list);
  }
  if (references.length > 0) {
    const list = document.createElement("ul");
    list.className = "nw-widget-inspect__references";
    for (const reference of references) {
      const li = document.createElement("li");
      li.textContent = reference.note ? `${reference.title} — ${reference.note}` : reference.title;
      list.appendChild(li);
    }
    section.appendChild(list);
  }
  return section;
}

function renderPreview(preview: ResourcePreview | null): HTMLElement {
  const section = document.createElement("section");
  section.setAttribute("data-resource-inspect-section", "preview");
  const title = document.createElement("h4");
  title.textContent = "Preview";
  section.appendChild(title);
  if (!preview) {
    section.appendChild(emptyNote("No preview."));
    return section;
  }
  const note = document.createElement("p");
  note.className = "nw-widget-inspect__preview";
  const label = preview.handle.label || preview.handle.handle;
  note.textContent = preview.note
    ? `${preview.kind}: ${label} — ${preview.note}`
    : `${preview.kind}: ${label}`;
  section.appendChild(note);
  return section;
}

function emptyNote(text: string): HTMLElement {
  const p = document.createElement("p");
  p.className = "nw-field__hint";
  p.textContent = text;
  return p;
}

function stringify(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}
