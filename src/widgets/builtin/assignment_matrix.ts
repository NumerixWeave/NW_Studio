/**
 * Generic row/column assignment matrix. Providers choose whether the value is
 * a plain map or a collection whose members own their assigned row values.
 * Resource-scoped catalogs provide rows; this module never knows what a row or
 * column represents.
 */

import { getResourceController } from "../../platform/resource_controller.ts";
import { decorateControl } from "../../ui/components.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraArray, extraBoolean, extraString } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

interface MatrixAxis {
  key: string;
  label: string;
  value: unknown;
}

interface MatrixModel {
  rows: MatrixAxis[];
  columns: MatrixAxis[];
  cells: Record<string, string[]>;
}

export const assignmentMatrixFactory: WidgetFactory = {
  name: "assignment-matrix",
  major: 1,
  minor: 0,
  acceptedOptions: [
    "rows",
    "columns",
    "rowLabel",
    "columnLabel",
    "multi",
    "assignmentMode",
    "assignmentField",
    "columnIdField",
    "rowCatalogMatch",
    "rowValueType",
  ],
  mount(host, context) {
    return mountAssignmentMatrix(host, context);
  },
};

export function mountAssignmentMatrix(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const wrap = document.createElement("fieldset");
  wrap.className = "nw-widget-matrix";
  const legend = document.createElement("legend");
  legend.textContent = context.profile.label || "Assignments";
  wrap.appendChild(legend);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
  }
  const table = document.createElement("table");
  table.className = "nw-widget-matrix__table";
  const caption = document.createElement("caption");
  caption.className = "visually-hidden";
  caption.textContent = context.profile.label || "Assignments";
  table.appendChild(caption);
  wrap.appendChild(table);
  host.appendChild(wrap);

  const multi = extraBoolean(context.profile.extras, "multi") === true;
  const collectionColumns = extraString(context.profile.extras, "assignmentMode") === "collection-columns";
  const rowLabel = extraString(context.profile.extras, "rowLabel") ?? "Row";
  const columnLabel = extraString(context.profile.extras, "columnLabel") ?? "Column";

  function model(): MatrixModel {
    return collectionColumns ? readCollectionColumns(context) : readMapModel(context.value, context.profile.extras);
  }

  function commit(row: MatrixAxis, selected: string[]): void {
    if (collectionColumns) {
      const next = writeCollectionColumns(context.value, context.profile.extras, row.value, selected, multi);
      context.onPatch([{ op: "replace", path: "", value: next }]);
      context.value = next;
      return;
    }
    const next = readMapModel(context.value, context.profile.extras);
    next.cells[row.key] = selected;
    const written = writeMapModel(next, multi);
    context.onPatch([{ op: "replace", path: "", value: written }]);
    context.value = written;
  }

  function paint(): void {
    const { rows, columns, cells } = model();
    table.replaceChildren(caption);
    const thead = document.createElement("thead");
    const headRow = document.createElement("tr");
    const corner = document.createElement("th");
    corner.scope = "col";
    corner.textContent = `${rowLabel} \\ ${columnLabel}`;
    headRow.appendChild(corner);
    if (multi) {
      for (const column of columns) {
        const th = document.createElement("th");
        th.scope = "col";
        th.textContent = column.label;
        headRow.appendChild(th);
      }
    } else {
      const th = document.createElement("th");
      th.scope = "col";
      th.textContent = columnLabel;
      headRow.appendChild(th);
    }
    thead.appendChild(headRow);
    table.appendChild(thead);
    const tbody = document.createElement("tbody");
    rows.forEach((row, rowIndex) => {
      const tr = document.createElement("tr");
      tr.setAttribute("data-matrix-row", row.key);
      const th = document.createElement("th");
      th.scope = "row";
      th.textContent = row.label;
      tr.appendChild(th);
      const assigned = cells[row.key] ?? [];
      if (multi) {
        columns.forEach((column, colIndex) => {
          const td = document.createElement("td");
          const input = document.createElement("input");
          input.type = "checkbox";
          input.id = controlId(context.field.pointer, `${rowIndex}-${colIndex}`);
          input.checked = assigned.includes(column.key);
          input.setAttribute("aria-label", `Assign ${row.label} to ${column.label}`);
          context.lifecycle.addListener(input, "change", () => {
            const next = new Set((model().cells[row.key] ?? []).map(String));
            if (input.checked) next.add(column.key);
            else next.delete(column.key);
            commit(row, [...next]);
            paint();
          });
          td.appendChild(input);
          tr.appendChild(td);
        });
      } else {
        const td = document.createElement("td");
        const select = document.createElement("select");
        select.id = controlId(context.field.pointer, `row-${rowIndex}`);
        select.setAttribute("aria-label", `Assign ${row.label}`);
        select.setAttribute("data-matrix-select", row.key);
        const empty = document.createElement("option");
        empty.value = "";
        empty.textContent = "—";
        select.appendChild(empty);
        for (const column of columns) {
          const option = document.createElement("option");
          option.value = column.key;
          option.textContent = column.label;
          select.appendChild(option);
        }
        select.value = assigned[0] ?? "";
        decorateControl(select);
        context.lifecycle.addListener(select, "change", () => {
          commit(row, select.value ? [select.value] : []);
          paint();
        });
        td.appendChild(select);
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    });
    table.appendChild(tbody);
    setEnabled(wrap, context.field.enabled, context.field.readOnly);
  }

  paint();
  const controller = getResourceController();
  const unsubscribe = controller?.store.subscribe(paint);
  if (unsubscribe) context.lifecycle.onDestroy(unsubscribe);

  return {
    update(next) {
      if (next.value !== undefined) {
        context.value = next.value;
        paint();
      }
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}

function readMapModel(value: unknown, extras: Record<string, unknown>): MatrixModel {
  const cells: Record<string, string[]> = {};
  if (value !== null && typeof value === "object" && !Array.isArray(value)) {
    const obj = value as Record<string, unknown>;
    const source = obj.cells && typeof obj.cells === "object" && !Array.isArray(obj.cells)
      ? (obj.cells as Record<string, unknown>)
      : obj;
    for (const [row, assigned] of Object.entries(source)) {
      if (row === "rows" || row === "columns") continue;
      cells[row] = asArray(assigned).map(stringify);
    }
  }
  const configuredRows = extraArray(extras, "rows") ?? [];
  const configuredColumns = extraArray(extras, "columns") ?? [];
  const rowKeys = configuredRows.length > 0 ? configuredRows : Object.keys(cells);
  const inferredColumns = new Set<string>();
  for (const assigned of Object.values(cells)) for (const column of assigned) inferredColumns.add(column);
  const columnKeys = configuredColumns.length > 0 ? configuredColumns : [...inferredColumns];
  return { rows: rowKeys.map(axis), columns: columnKeys.map(axis), cells };
}

function writeMapModel(model: MatrixModel, multi: boolean): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const row of model.rows) {
    const assigned = model.cells[row.key] ?? [];
    out[row.key] = multi ? assigned : (assigned[0] ?? "");
  }
  return out;
}

function readCollectionColumns(context: WidgetMountContext): MatrixModel {
  const match = extraString(context.profile.extras, "rowCatalogMatch") ?? "";
  const rows = matchingCatalog(context, match).map((entry) => ({
    key: stringify(entry.value),
    label: entry.label,
    value: entry.value,
  }));
  const idField = extraString(context.profile.extras, "columnIdField") ?? "id";
  const assignmentField = extraString(context.profile.extras, "assignmentField") ?? "assignments";
  const items = Array.isArray(context.value) ? context.value : [];
  const columns = items.map((item, index) => {
    const record = asRecord(item);
    const value = record?.[idField] ?? index;
    return { key: stringify(value), label: stringify(value), value };
  });
  const cells: Record<string, string[]> = {};
  for (const row of rows) {
    cells[row.key] = columns
      .filter((_, index) => rowAssigned(items[index], assignmentField, row.value))
      .map((column) => column.key);
  }
  return { rows, columns, cells };
}

function writeCollectionColumns(
  value: unknown,
  extras: Record<string, unknown>,
  rowValue: unknown,
  selected: readonly string[],
  multi: boolean
): unknown[] {
  const idField = extraString(extras, "columnIdField") ?? "id";
  const assignmentField = extraString(extras, "assignmentField") ?? "assignments";
  const items = Array.isArray(value) ? value : [];
  return items.map((item, index) => {
    const record = asRecord(item);
    if (!record) return item;
    const columnKey = stringify(record[idField] ?? index);
    const values = asArray(record[assignmentField]).filter((candidate) => !sameValue(candidate, rowValue));
    if (selected.includes(columnKey) && (multi || !selected.some((key) => key !== columnKey))) {
      values.push(rowValue);
    }
    return { ...record, [assignmentField]: values };
  });
}

function matchingCatalog(context: WidgetMountContext, match: string): Array<{ label: string; value: unknown }> {
  const controller = getResourceController();
  const live = controller?.catalogs().find((catalog) => catalogMatches(catalog.id, match));
  if (live) return live.entries.map((entry) => ({ label: entry.label, value: entry.value }));
  const injected = context.catalogs?.find((catalog) => catalogMatches(catalog.id, match));
  return injected ? injected.entries.map((entry) => ({ label: entry.label, value: entry.value })) : [];
}

function catalogMatches(id: string, match: string): boolean {
  return Boolean(match) && (id === match || id.endsWith(`.${match}`));
}

function rowAssigned(item: unknown, field: string, rowValue: unknown): boolean {
  const record = asRecord(item);
  return Boolean(record && asArray(record[field]).some((candidate) => sameValue(candidate, rowValue)));
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function asArray(value: unknown): unknown[] {
  return Array.isArray(value) ? value : value == null || value === "" ? [] : [value];
}

function axis(value: string): MatrixAxis {
  return { key: value, label: value, value };
}

function stringify(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") return String(value);
  return JSON.stringify(value);
}

function sameValue(left: unknown, right: unknown): boolean {
  return stringify(left) === stringify(right);
}
