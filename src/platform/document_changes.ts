/** Which values differ between two versions of a configuration. */

import { formatPointer } from "../schema/schema_pointer.ts";
import { jsonEqual } from "./document_store.ts";

export interface DocumentChange {
  pointer: string;
  /** Undefined where a version does not have the value. */
  before: unknown;
  after: unknown;
}

export function documentChanges(before: unknown, after: unknown): DocumentChange[] {
  const changes: DocumentChange[] = [];
  const add = (tokens: string[], old: unknown, now: unknown): void =>
    void changes.push({ pointer: formatPointer(tokens), before: old, after: now });

  function visit(old: unknown, now: unknown, tokens: string[]): void {
    if (jsonEqual(old ?? null, now ?? null)) return;
    if (isRecord(old) && isRecord(now)) {
      for (const key of new Set([...Object.keys(old), ...Object.keys(now)])) visit(old[key], now[key], [...tokens, key]);
    } else if (Array.isArray(old) && Array.isArray(now) && [...old, ...now].some(isRecord)) {
      visitBlocks(old, now, tokens);
    } else {
      add(tokens, old, now);
    }
  }

  /** Blocks that were put in or taken out are found between those that are the same on both sides. */
  function visitBlocks(old: unknown[], now: unknown[], tokens: string[]): void {
    const shorter = Math.min(old.length, now.length);
    let start = 0;
    while (start < shorter && jsonEqual(old[start], now[start])) start += 1;
    let end = 0;
    if (old.length !== now.length) {
      while (end < shorter - start && jsonEqual(old[old.length - 1 - end], now[now.length - 1 - end])) end += 1;
    }
    const last = Math.max(old.length, now.length) - end;
    for (let index = start; index < last; index += 1) {
      const place = [...tokens, String(index)];
      if (index < old.length - end && index < now.length - end) visit(old[index], now[index], place);
      else if (index < old.length - end) add(place, old[index], undefined);
      else add(place, undefined, now[index]);
    }
  }

  visit(before, after, []);
  return changes;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
