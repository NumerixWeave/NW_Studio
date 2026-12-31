/** Search over every field of a provider schema, by name, path and description. */

import { ANY_TOKEN, childSchemas } from "./experimental.ts";
import { formatPointer } from "./schema_pointer.ts";
import type { JsonSchema, JsonSchemaObject } from "./schema_types.ts";

export interface FieldEntry {
  /** Pointer with `*` for list positions and map keys. */
  pointer: string;
  label: string;
  /** Names of the blocks around the field. */
  path: string;
  description: string;
}

/** Schemas that refer to themselves would otherwise give endless paths. */
const MAX_TOKENS = 12;

const indexed = new WeakMap<JsonSchemaObject, readonly FieldEntry[]>();

export function fieldIndex(root: JsonSchema): readonly FieldEntry[] {
  if (typeof root !== "object") return [];
  const known = indexed.get(root) ?? collect(root);
  indexed.set(root, known);
  return known;
}

function collect(root: JsonSchema): FieldEntry[] {
  const found = new Map<string, FieldEntry>();
  function visit(schema: JsonSchema, tokens: string[], stack: readonly JsonSchemaObject[]): void {
    if (tokens.length >= MAX_TOKENS) return;
    for (const child of childSchemas(root, schema)) {
      if (stack.includes(child.owner)) continue;
      const path = [...tokens, child.name];
      const pointer = formatPointer(path);
      if (child.name !== ANY_TOKEN && !found.has(pointer)) {
        found.set(pointer, {
          pointer,
          label: child.title || child.name.replace(/_/g, " "),
          path: tokens.filter((token) => token !== ANY_TOKEN).join(" › "),
          description: child.description,
        });
      }
      visit(child.schema, path, [...stack, child.owner]);
    }
  }
  visit(root, [], []);
  return [...found.values()];
}

/** Every word must occur. Matches in the name come first, matches in the description last. */
export function searchFields(root: JsonSchema, query: string, limit = 12): { hits: FieldEntry[]; total: number } {
  const words = query.toLowerCase().split(/[\s./_]+/).filter((word) => word !== "");
  if (words.length === 0) return { hits: [], total: 0 };
  const ranked: { entry: FieldEntry; rank: number }[] = [];
  for (const entry of fieldIndex(root)) {
    const name = `${entry.label} ${entry.pointer.slice(entry.pointer.lastIndexOf("/") + 1)}`.toLowerCase();
    const path = `${name} ${entry.pointer}`.toLowerCase();
    const all = `${path} ${entry.description}`.toLowerCase();
    if (!words.every((word) => all.includes(word))) continue;
    const rank = words.every((word) => name.includes(word)) ? 0 : words.every((word) => path.includes(word)) ? 1 : 2;
    ranked.push({ entry, rank });
  }
  ranked.sort((a, b) => a.rank - b.rank || a.entry.pointer.length - b.entry.pointer.length);
  return { hits: ranked.slice(0, limit).map((item) => item.entry), total: ranked.length };
}
