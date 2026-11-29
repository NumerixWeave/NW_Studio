/**
 * Revisioned provider catalogs. Studio renders options; it does not own values
 * and must not silently replace unknown existing document values.
 */

import type { Catalog, CatalogEntry, EvidenceRef } from "./api.generated.ts";
import { jsonEqual } from "./document_store.ts";
import { catalogUnknownDiagnostic } from "./patch_preview.ts";
import type { Diagnostic } from "./api.generated.ts";

export interface CatalogChoiceView {
  id: string;
  entries: ReadonlyArray<{
    label: string;
    value: unknown;
    available?: boolean;
  }>;
}

export interface CatalogLike {
  id: string;
  revision?: string;
  entries: ReadonlyArray<Partial<CatalogEntry> & { label: string; value: unknown }>;
}

export interface CatalogOption {
  label: string;
  value: unknown;
  available: boolean;
  unavailableReason: string;
  description: string;
  evidence: EvidenceRef[];
  unknown: boolean;
}

export interface ResolvedCatalogOptions {
  catalogId: string;
  revision: string;
  options: CatalogOption[];
  current: unknown;
  currentKnown: boolean;
  stale: boolean;
  diagnostic: Diagnostic | null;
}

export interface CatalogRefreshResult {
  catalogIds: string[];
  revisionChanged: string[];
}

export interface CatalogStore {
  list(): Catalog[];
  get(id: string): Catalog | null;
  replace(catalogs: readonly Catalog[]): CatalogRefreshResult;
  refresh(catalogs: readonly Catalog[]): CatalogRefreshResult;
  revision(id: string): string | null;
  previousRevision(id: string): string | null;
  resolve(catalogId: string, current: unknown, pointer?: string): ResolvedCatalogOptions;
  toChoices(): CatalogChoiceView[];
}

interface CatalogRecord {
  catalog: Catalog;
  previousRevision: string | null;
}

export function createCatalogStore(initial: readonly Catalog[] = []): CatalogStore {
  let records = new Map<string, CatalogRecord>();
  load(initial, false);

  return {
    list() {
      return [...records.values()].map((record) => record.catalog);
    },
    get(id: string) {
      return records.get(id)?.catalog ?? null;
    },
    replace(catalogs) {
      return load(catalogs, false);
    },
    refresh(catalogs) {
      return load(catalogs, true);
    },
    revision(id: string) {
      return records.get(id)?.catalog.revision ?? null;
    },
    previousRevision(id: string) {
      return records.get(id)?.previousRevision ?? null;
    },
    resolve(catalogId, current, pointer = "") {
      const record = records.get(catalogId);
      if (!record) {
        return resolveCatalogOptions(
          { id: catalogId, revision: "", entries: [] },
          current,
          { pointer }
        );
      }
      return resolveCatalogOptions(record.catalog, current, {
        pointer,
        previousRevision: record.previousRevision,
      });
    },
    toChoices() {
      return [...records.values()].map((record) => ({
        id: record.catalog.id,
        entries: record.catalog.entries.map((entry) => ({
          label: entry.label,
          value: entry.value,
          available: entry.available,
        })),
      }));
    },
  };

  function load(catalogs: readonly Catalog[], keepPrevious: boolean): CatalogRefreshResult {
    const next = new Map<string, CatalogRecord>();
    const revisionChanged: string[] = [];
    for (const catalog of catalogs) {
      const previous = records.get(catalog.id);
      const previousRevision = keepPrevious
        ? (previous?.catalog.revision ?? null)
        : null;
      if (keepPrevious && previousRevision !== null && previousRevision !== catalog.revision) {
        revisionChanged.push(catalog.id);
      }
      next.set(catalog.id, { catalog, previousRevision });
    }
    records = next;
    return {
      catalogIds: [...records.keys()],
      revisionChanged,
    };
  }
}

export function catalogEntryMatches(entry: { value: unknown }, current: unknown): boolean {
  return jsonEqual(entry.value, current);
}

export function resolveCatalogOptions(
  catalog: CatalogLike | null | undefined,
  current: unknown,
  options: { pointer?: string; previousRevision?: string | null } = {}
): ResolvedCatalogOptions {
  const catalogId = catalog?.id ?? "";
  const revision = catalog?.revision ?? "";
  const previousRevision = options.previousRevision ?? null;
  const stale = previousRevision !== null && previousRevision !== revision;
  const pointer = options.pointer ?? "";
  const mapped = (catalog?.entries ?? []).map((entry) => toOption(entry, false));
  const currentSet = current !== undefined;
  const currentKnown = !currentSet || mapped.some((entry) => catalogEntryMatches(entry, current));
  const diagnostic =
    currentSet && !currentKnown
      ? catalogUnknownDiagnostic(catalogId, revision, current, pointer)
      : null;
  const optionsList = currentSet && !currentKnown
    ? [unknownOption(current), ...mapped]
    : mapped;
  return {
    catalogId,
    revision,
    options: optionsList,
    current,
    currentKnown,
    stale,
    diagnostic,
  };
}

function toOption(
  entry: Partial<CatalogEntry> & { label: string; value: unknown },
  unknown: boolean
): CatalogOption {
  return {
    label: entry.label,
    value: entry.value,
    available: entry.available !== false,
    unavailableReason: entry.unavailable_reason ?? "",
    description: entry.description ?? "",
    evidence: Array.isArray(entry.evidence) ? entry.evidence : [],
    unknown,
  };
}

function unknownOption(current: unknown): CatalogOption {
  return {
    label: `${stringifyCatalogValue(current)} (not in catalog)`,
    value: current,
    available: true,
    unavailableReason: "",
    description: "",
    evidence: [],
    unknown: true,
  };
}

export function stringifyCatalogValue(value: unknown): string {
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}
