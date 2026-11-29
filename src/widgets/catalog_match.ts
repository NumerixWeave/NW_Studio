/**
 * Catalog lookup used by built-in widgets. Matching is by exact id or a
 * suffix after a dot so providers can mint resource-scoped catalog ids
 * without Studio knowing application names.
 */

export function catalogIdMatches(catalogId: string, match: string): boolean {
  if (!match) return false;
  return catalogId === match || catalogId.endsWith(`.${match}`);
}

export function findCatalog<T extends { id: string }>(
  catalogs: readonly T[] | undefined,
  id?: string,
  match?: string
): T | undefined {
  if (!catalogs || catalogs.length === 0) return undefined;
  if (id) {
    const exact = catalogs.find((item) => item.id === id);
    if (exact) return exact;
  }
  if (match) {
    return catalogs.find((item) => catalogIdMatches(item.id, match));
  }
  return undefined;
}

export function catalogEntryValues(catalog: { entries?: ReadonlyArray<{ value: unknown; label?: string }> } | undefined): string[] {
  if (!catalog?.entries) return [];
  return catalog.entries.map((entry) => stringifyCatalogValue(entry.value));
}

export function stringifyCatalogValue(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") {
    return String(value);
  }
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}
