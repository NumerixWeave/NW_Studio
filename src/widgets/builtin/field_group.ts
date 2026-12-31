/** Generic object field-group. Child properties are the complete schema editor. */

import { classifySchema } from "../../schema/schema_features.ts";
import type { JsonSchema } from "../../schema/schema_types.ts";
import { mountFallbackEditor } from "../fallback_widget.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraBoolean } from "../widget_contract.ts";
import { setEnabled } from "../widget_host.ts";

export const fieldGroupFactory: WidgetFactory = {
  name: "field-group",
  major: 1,
  minor: 0,
  acceptedOptions: ["collapsed"],
  mount(host, context) {
    return mountFieldGroup(host, context);
  },
};

export function mountFieldGroup(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const described = objectSchema(context.schema, context.profile.label);
  const collapsed = extraBoolean(context.profile.extras, "collapsed") === true;
  // The editor draws the frame of an object itself, with this title and description.
  const framed = !collapsed && classifySchema(described, "").kind === "object";
  const schema =
    framed && context.profile.description && typeof described === "object"
      ? { ...described, description: context.profile.description }
      : described;
  const fieldset = document.createElement(collapsed ? "details" : framed ? "div" : "fieldset");
  fieldset.className = framed ? "nw-widget-field-group" : "nw-widget-field-group nw-fieldset";
  if (collapsed) fieldset.setAttribute("data-field-group-collapsed", "");
  const legend = document.createElement(collapsed ? "summary" : "legend");
  legend.textContent = context.profile.label || "Group";
  if (!framed) fieldset.appendChild(legend);
  if (context.profile.description && !framed) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.id = `${fieldsetId(context)}-hint`;
    hint.textContent = context.profile.description;
    fieldset.appendChild(hint);
    fieldset.setAttribute("aria-describedby", hint.id);
  }
  const editorHost = document.createElement("div");
  fieldset.appendChild(editorHost);
  host.appendChild(fieldset);

  const inner = mountFallbackEditor(editorHost, { ...context, schema });
  setEnabled(fieldset, context.field.enabled, context.field.readOnly);

  return {
    update(next) {
      inner.update?.(next);
    },
    destroy() {
      inner.destroy();
      fieldset.replaceChildren();
      fieldset.remove();
    },
  };
}

function objectSchema(schema: JsonSchema, title: string): JsonSchema {
  const classified = classifySchema(schema, "");
  if (["object", "map", "json", "union"].includes(classified.kind)) {
    if (schema === true || schema === false) return { type: "object", title, additionalProperties: true };
    return { ...(typeof schema === "object" && schema ? schema : {}), title: title || (schema as { title?: string }).title };
  }
  return { type: "object", title, additionalProperties: true };
}

function fieldsetId(context: WidgetMountContext): string {
  const pointer = context.field.pointer || "root";
  return `${context.idScope ?? ""}nw-field-group${pointer.replace(/[^\w]+/g, "-")}`;
}
