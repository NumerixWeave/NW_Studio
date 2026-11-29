/** Numeric vector and tensor grids. Same factory family; tensor is 2-D. */

import { decorateControl } from "../../ui/components.ts";
import { classifySchema } from "../../schema/schema_features.ts";
import type { JsonSchema } from "../../schema/schema_types.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraArray, extraNumber } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

export const vectorFactory: WidgetFactory = {
  name: "vector",
  major: 1,
  minor: 0,
  acceptedOptions: ["labels", "length", "components", "unit"],
  mount(host, context) {
    return mountVectorTensor(host, context, "vector");
  },
};

export const tensorFactory: WidgetFactory = {
  name: "tensor",
  major: 1,
  minor: 0,
  acceptedOptions: ["labels", "rows", "columns", "unit"],
  mount(host, context) {
    return mountVectorTensor(host, context, "tensor");
  },
};

export function mountVectorTensor(
  host: HTMLElement,
  context: WidgetMountContext,
  kind: "vector" | "tensor"
): WidgetInstance {
  const wrap = document.createElement("fieldset");
  wrap.className = `nw-widget-vector${kind === "tensor" ? " nw-widget-tensor" : ""}`;
  wrap.setAttribute("data-widget-kind", kind);
  const legend = document.createElement("legend");
  legend.textContent = context.profile.label || (kind === "tensor" ? "Tensor" : "Vector");
  wrap.appendChild(legend);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.id = controlId(context.field.pointer, "hint");
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
    wrap.setAttribute("aria-describedby", hint.id);
  }
  const grid = document.createElement("div");
  grid.className = "nw-widget-vector__grid";
  grid.setAttribute("role", "group");
  wrap.appendChild(grid);
  host.appendChild(wrap);

  let data: number[] | number[][] =
    kind === "tensor" ? asTensor(context.value, context) : asVector(context.value, context);

  function commit(next: number[] | number[][]): void {
    data = next;
    context.onPatch([{ op: "replace", path: "", value: next }]);
  }

  function paint(): void {
    grid.replaceChildren();
    if (kind === "tensor") {
      const matrix = data as number[][];
      const table = document.createElement("table");
      table.className = "nw-widget-tensor__table";
      const caption = document.createElement("caption");
      caption.className = "visually-hidden";
      caption.textContent = context.profile.label || "Tensor";
      table.appendChild(caption);
      matrix.forEach((row, i) => {
        const tr = document.createElement("tr");
        row.forEach((cell, j) => {
          const td = document.createElement("td");
          td.appendChild(
            numberInput(context, `${i}-${j}`, `Row ${i + 1} column ${j + 1}`, cell, (next) => {
              const copy = (data as number[][]).map((r) => r.slice());
              copy[i]![j] = next;
              commit(copy);
            })
          );
          tr.appendChild(td);
        });
        table.appendChild(tr);
      });
      grid.appendChild(table);
    } else {
      const values = data as number[];
      const labels = vectorLabels(values.length, context);
      values.forEach((cell, i) => {
        grid.appendChild(
          numberInput(context, String(i), labels[i] ?? `Component ${i + 1}`, cell, (next) => {
            const copy = (data as number[]).slice();
            copy[i] = next;
            commit(copy);
          })
        );
      });
    }
    setEnabled(wrap, context.field.enabled, context.field.readOnly);
  }

  paint();

  return {
    update(next) {
      if (next.value !== undefined) {
        data = kind === "tensor" ? asTensor(next.value, context) : asVector(next.value, context);
        paint();
      }
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}

function numberInput(
  context: WidgetMountContext,
  suffix: string,
  labelText: string,
  value: number,
  onChange: (value: number) => void
): HTMLElement {
  const id = controlId(context.field.pointer, suffix);
  const field = document.createElement("div");
  field.className = "nw-field";
  const label = document.createElement("label");
  label.className = "nw-field__label";
  label.htmlFor = id;
  label.textContent = labelText;
  const input = document.createElement("input");
  input.id = id;
  input.type = "number";
  input.step = "any";
  input.value = Number.isFinite(value) ? String(value) : "";
  input.setAttribute("data-pointer", remapDisplay(context.field.pointer, suffix));
  decorateControl(input);
  context.lifecycle.addListener(input, "change", () => {
    const next = input.value === "" ? 0 : Number(input.value);
    if (Number.isNaN(next)) return;
    onChange(next);
  });
  field.append(label, input);
  return field;
}

function remapDisplay(pointer: string, suffix: string): string {
  const parts = suffix.split("-");
  const base = pointer === "/" ? "" : pointer;
  return `${base}/${parts.join("/")}`;
}

function asVector(value: unknown, context: WidgetMountContext): number[] {
  const length = extraNumber(context.profile.extras, "length") ?? schemaLength(context.schema) ?? (Array.isArray(value) ? value.length : 3);
  const source = Array.isArray(value) ? value : [];
  const out: number[] = [];
  for (let i = 0; i < Math.max(length, 1); i += 1) {
    const item = source[i];
    out.push(typeof item === "number" && Number.isFinite(item) ? item : 0);
  }
  return out;
}

function asTensor(value: unknown, context: WidgetMountContext): number[][] {
  const rows = extraNumber(context.profile.extras, "rows") ?? (Array.isArray(value) ? value.length : 3);
  const cols =
    extraNumber(context.profile.extras, "columns") ??
    extraNumber(context.profile.extras, "cols") ??
    (Array.isArray(value) && Array.isArray(value[0]) ? (value[0] as unknown[]).length : 3);
  const source = Array.isArray(value) ? value : [];
  const out: number[][] = [];
  for (let i = 0; i < Math.max(rows, 1); i += 1) {
    const row = Array.isArray(source[i]) ? (source[i] as unknown[]) : [];
    const next: number[] = [];
    for (let j = 0; j < Math.max(cols, 1); j += 1) {
      const item = row[j];
      next.push(typeof item === "number" && Number.isFinite(item) ? item : 0);
    }
    out.push(next);
  }
  return out;
}

function vectorLabels(length: number, context: WidgetMountContext): string[] {
  const labels = extraArray(context.profile.extras, "labels") ?? extraArray(context.profile.extras, "components");
  if (labels && labels.length) return labels;
  if (length === 3) return ["x", "y", "z"];
  if (length === 2) return ["x", "y"];
  return Array.from({ length }, (_, i) => String(i));
}

function schemaLength(schema: JsonSchema): number | undefined {
  const classified = classifySchema(schema, "");
  if (classified.kind === "tuple") return classified.prefix.length;
  if (classified.kind === "array") return classified.minItems ?? classified.maxItems;
  if (typeof schema === "object" && schema && typeof schema.minItems === "number") return schema.minItems;
  return undefined;
}
