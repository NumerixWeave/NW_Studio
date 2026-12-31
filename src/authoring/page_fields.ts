/** Which fields of a provider page are shown, and which of them matter most. */

import type { AuthoringField, AuthoringPage } from "./authoring_types.ts";
import { classifySchema } from "../schema/schema_features.ts";
import { parsePointer } from "../schema/schema_pointer.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { schemaAtPointer } from "../widgets/schema_at_pointer.ts";

/** Widgets that show every field below their pointer. */
const WHOLE_BLOCK_WIDGETS = new Set(["field-group", "collection-card"]);

export function isBelow(pointer: string, ancestor: string): boolean {
  return pointer.startsWith(`${ancestor}/`);
}

export function isWithin(pointer: string, ancestor: string): boolean {
  return pointer === ancestor || isBelow(pointer, ancestor);
}

function kindAt(schema: JsonSchema | undefined, pointer: string): string | null {
  if (schema === undefined) return null;
  try {
    return classifySchema(schemaAtPointer(schema, pointer), "").kind;
  } catch {
    return null;
  }
}

/** Whether the control of this field already shows everything below it. */
export function showsWholeBlock(field: AuthoringField, schema: JsonSchema | undefined): boolean {
  if (field.widget) return WHOLE_BLOCK_WIDGETS.has(field.widget.name);
  return ["object", "map", "array", "tuple", "union"].includes(kindAt(schema, field.pointer) ?? "");
}

/** A widget made for one kind of value, which the plain form of a block does not have. */
export function hasOwnWidget(field: AuthoringField): boolean {
  return field.widget !== null && !WHOLE_BLOCK_WIDGETS.has(field.widget.name);
}

/**
 * Fields that another field of the page already contains. A field with a special widget stays,
 * unless the cards of its list have that widget themselves.
 */
export function repeatedFields(shown: readonly AuthoringField[], schema: JsonSchema | undefined): Set<AuthoringField> {
  const repeated = new Set<AuthoringField>();
  for (const field of shown) {
    const owner = shown.find((other) => isBelow(field.pointer, other.pointer) && showsWholeBlock(other, schema));
    if (owner && (!hasOwnWidget(field) || cardsHaveWidget(owner, field.pointer))) repeated.add(field);
  }
  return repeated;
}

function cardsHaveWidget(owner: AuthoringField, pointer: string): boolean {
  const widgets = owner.widget?.extras?.["itemWidgets"];
  if (owner.widget?.name !== "collection-card" || !Array.isArray(widgets)) return false;
  const inItem = parsePointer(pointer.slice(owner.pointer.length)).slice(1).join("/");
  return widgets.some((item) => String((item as { pointer?: unknown }).pointer ?? "").replace(/^\//, "") === inItem);
}

/**
 * Pointers the provider wants in view: essential fields, and the common fields it lists inside
 * an essential block. Positions in lists are left open, so a rule for the first item holds for all.
 */
export function essentialPointers(page: AuthoringPage): Set<string> {
  const fields = page.blocks.flatMap((block) => block.fields);
  const essential = fields.filter((field) => field.exposure === "essential");
  const listed = fields.filter(
    (field) =>
      field.exposure === "common" && essential.some((block) => isBelow(field.pointer, block.pointer))
  );
  return new Set([...essential, ...listed].map((field) => anyPosition(field.pointer)));
}

export function anyPosition(pointer: string): string {
  return parsePointer(pointer)
    .map((token) => (/^\d+$/.test(token) ? "*" : token))
    .join("/");
}
