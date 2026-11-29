import type { WidgetMountContext, WidgetProfileOptions, WidgetRefLike } from "../../src/widgets/widget_contract.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import type { JsonPatchOp } from "../../src/platform/document_store.ts";

export function mountHost(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

export function profile(label: string, extras: Record<string, unknown> = {}): WidgetProfileOptions {
  return {
    label,
    description: `${label} description`,
    exposure: "common",
    catalogId: "",
    extras,
  };
}

export function fieldState(pointer: string): WidgetMountContext["field"] {
  return {
    pointer,
    visible: true,
    enabled: true,
    required: false,
    readOnly: false,
    reason: "",
  };
}

export function widgetArgs(options: {
  ref: WidgetRefLike;
  schema?: JsonSchema;
  schemaRoot?: JsonSchema;
  value?: unknown;
  document?: unknown;
  pointer?: string;
  extras?: Record<string, unknown>;
  label?: string;
  catalogs?: WidgetMountContext["catalogs"];
  widgets?: WidgetMountContext["widgets"];
  onPatch?: (ops: JsonPatchOp[]) => void;
  onAction?: (actionId: string) => void;
}): Omit<WidgetMountContext, "lifecycle"> & { ref: WidgetRefLike } {
  const pointer = options.pointer ?? "/field";
  return {
    ref: options.ref,
    schema: options.schema ?? true,
    schemaRoot: options.schemaRoot,
    profile: profile(options.label ?? "Field", options.extras ?? options.ref.extras ?? {}),
    value: options.value,
    document: options.document,
    field: fieldState(pointer),
    catalogs: options.catalogs,
    widgets: options.widgets,
    onPatch: options.onPatch ?? (() => undefined),
    onAction: options.onAction,
  };
}

export function ref(
  name: string,
  major: number,
  fallback: "optional" | "mandatory" = "optional",
  extras?: Record<string, unknown>
): WidgetRefLike {
  return extras ? { name, major, fallback, extras } : { name, major, fallback };
}

export function accessibleName(el: Element): string {
  const labelled = el.getAttribute("aria-labelledby");
  if (labelled) {
    return labelled
      .split(/\s+/)
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .join(" ")
      .trim();
  }
  const aria = el.getAttribute("aria-label");
  if (aria) return aria;
  if (el.id) {
    const label = document.querySelector(`label[for="${el.id}"]`);
    if (label?.textContent) return label.textContent.trim();
  }
  return (el.textContent ?? "").replace(/\s+/g, " ").trim();
}
