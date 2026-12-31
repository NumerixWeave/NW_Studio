/** One-line summary and state of a provider page, for the pages that are not open. */

import type { SimulationDocument } from "../platform/document_store.ts";
import { leafText, readable, short } from "../platform/value_summary.ts";
import { resolveSchema } from "../schema/schema_resolver.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { schemaAtPointer } from "../widgets/schema_at_pointer.ts";
import type { AuthoringPage } from "./authoring_types.ts";
import { isWithin } from "./page_fields.ts";
import { pointerExists, resolvePointer } from "./pointers.ts";

export interface PageStatus {
  tone: "ok" | "problem";
  text: string;
}

const MAX_PARTS = 4;

/** The page that shows a pointer: the one with the closest field, the first one when several do. */
export function pageOf(pages: readonly AuthoringPage[], pointer: string): AuthoringPage | undefined {
  let best: { page: AuthoringPage; length: number } | undefined;
  for (const page of pages) {
    for (const field of page.blocks.flatMap((block) => block.fields)) {
      if (!isWithin(pointer, field.pointer)) continue;
      if (!best || field.pointer.length > best.length) best = { page, length: field.pointer.length };
    }
  }
  if (best || pointer === "") return best?.page;
  // An error of a whole section belongs to the first page that shows a part of it.
  return pages.find((page) => page.blocks.some((block) => block.fields.some((field) => isWithin(field.pointer, pointer))));
}

/** Null when nothing is known: the document has changed since the last check, or was never checked. */
export function pageStatus(
  pages: readonly AuthoringPage[],
  page: AuthoringPage,
  document: SimulationDocument
): PageStatus | null {
  if (document.valid === null) return null;
  const errors = document.diagnostics.filter(
    (item) => item.severity === "error" && item.pointer != null && pageOf(pages, item.pointer) === page
  );
  if (errors.length > 0) return { tone: "problem", text: `${errors.length} to fix` };
  return document.valid ? { tone: "ok", text: "Valid" } : null;
}

export function pageSummary(page: AuthoringPage, document: unknown, schema: JsonSchema | undefined): string {
  const parts: string[] = [];
  const seen: string[] = [];
  const fields = page.blocks.flatMap((block) => block.fields);
  const ordered = [
    ...fields.filter((field) => field.exposure === "essential"),
    ...fields.filter((field) => field.exposure !== "essential"),
  ];
  for (const field of ordered) {
    if (parts.length >= MAX_PARTS) break;
    if (seen.some((pointer) => isWithin(field.pointer, pointer) || isWithin(pointer, field.pointer))) continue;
    if (!pointerExists(document, field.pointer)) continue;
    const text = describe(resolvePointer(document, field.pointer), field.label, labelsBelow(schema, field.pointer));
    if (!text) continue;
    seen.push(field.pointer);
    parts.push(text);
  }
  return parts.length > 0 ? parts.join(" · ") : "Nothing set yet";
}

type LabelOf = (name: string) => string;

function labelsBelow(schema: JsonSchema | undefined, pointer: string): LabelOf {
  let properties: Record<string, JsonSchema> = {};
  if (schema !== undefined) {
    try {
      const at = schemaAtPointer(schema, pointer);
      const resolved = resolveSchema(schema, at, { schemaPointer: "" }).schema;
      if (typeof resolved === "object") properties = resolved.properties ?? {};
    } catch {
      /* The summary then uses the names in the document. */
    }
  }
  return (name) => {
    const child = properties[name];
    return (typeof child === "object" && child.title) || readable(name);
  };
}

function describe(value: unknown, label: string, labelOf: LabelOf): string {
  if (value === null || value === undefined || value === "") return "";
  if (Array.isArray(value)) {
    if (value.length === 0) return "";
    if (value.every((item) => item === null || typeof item !== "object")) return `${label}: ${short(value.join(", "))}`;
    const kinds = [...new Set(value.map(kindOfItem).filter((kind) => kind !== ""))];
    return `${label}: ${value.length}${kinds.length > 0 ? ` (${short(kinds.join(", "))})` : ""}`;
  }
  if (typeof value === "object") {
    const entries = Object.entries(value as Record<string, unknown>);
    const plain = entries.filter(([, item]) => item !== null && typeof item !== "object").slice(0, 2);
    if (plain.length === 0) return entries.length > 0 ? label : "";
    return `${label}: ${plain.map(([name, item]) => leafText(item, labelOf(name))).join(", ")}`;
  }
  return leafText(value, label);
}

function kindOfItem(item: unknown): string {
  if (typeof item === "string") return item;
  if (item === null || typeof item !== "object") return "";
  const record = item as Record<string, unknown>;
  for (const key of ["name", "type", "kind", "field"]) {
    if (typeof record[key] === "string" && record[key] !== "") return record[key] as string;
  }
  return "";
}
