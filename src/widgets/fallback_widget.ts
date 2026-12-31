/**
 * Complete schema-editor fallback for unknown optional widgets.
 *
 * Render is observational: the caller's document is not mutated until the user
 * edits. Compatible unknown minor fields on the WidgetRef are ignored.
 */

import type { Diagnostic, UiStateRef } from "../platform/api.generated.ts";
import { renderSchemaEditor } from "../schema/schema_editor.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { editorDocument } from "./schema_at_pointer.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "./widget_contract.ts";
import { widgetIdOf } from "./widget_contract.ts";
import { paintDiagnostic } from "./widget_host.ts";

export function fallbackDiagnostic(name: string, major: number): string {
  return (
    `Unknown optional widget ${widgetIdOf(name, major)} fell back to the complete schema editor. ` +
    `Document revision is unchanged until you edit.`
  );
}

export function mountFallbackEditor(
  host: HTMLElement,
  context: Omit<WidgetMountContext, "lifecycle">,
  diagnostic?: string
): WidgetInstance {
  const schema = withTitle(context.schema, context.profile.label);
  const frame = document.createElement("div");
  frame.className = "nw-widget-fallback";
  frame.setAttribute("data-widget-fallback", "schema-editor");
  if (context.profile.description) {
    frame.setAttribute("aria-label", context.profile.description);
  }
  host.appendChild(frame);
  if (diagnostic) paintDiagnostic(host, diagnostic);

  const editorHost = document.createElement("div");
  editorHost.className = "nw-widget-fallback__editor";
  frame.appendChild(editorHost);

  const base = context.basePointer ?? basePointerOf(context.field.pointer);
  const documentValue = editorDocument(context.value, schema, base !== "");
  const binding = renderSchemaEditor({
    schema,
    rootSchema: context.schemaRoot,
    document: documentValue,
    basePointer: base,
    idScope: context.idScope,
    variantChoices: context.variantChoices,
    compact: context.compact,
    diagnostics: diagnosticsBelow(base, context.diagnostics ?? []),
    container: editorHost,
    uiState: context.uiState as readonly UiStateRef[] | undefined,
    onPatch: (ops) => context.onPatch(ops),
  });

  return {
    update(next) {
      if ("value" in next) binding.setValue(editorDocument(next.value, schema, base !== ""));
    },
    destroy() {
      editorHost.replaceChildren();
      binding.pathIndex.clear();
      frame.replaceChildren();
      frame.remove();
    },
  };
}

export const fallbackWidgetFactory: WidgetFactory = {
  name: "schema-editor-fallback",
  major: 1,
  minor: 0,
  mount(host, context) {
    return mountFallbackEditor(host, context);
  },
};

function diagnosticsBelow(base: string, diagnostics: readonly Diagnostic[]): Diagnostic[] {
  return diagnostics.filter((item) => item.pointer === base || item.pointer?.startsWith(`${base}/`));
}

function basePointerOf(pointer: string): string {
  return pointer.startsWith("/") && pointer !== "/" ? pointer : "";
}

function withTitle(schema: JsonSchema, title: string): JsonSchema {
  if (!title) return schema;
  if (schema === true || schema === false) return { title };
  if (typeof schema === "object" && schema !== null && !schema.title) {
    return { ...schema, title };
  }
  return schema;
}
