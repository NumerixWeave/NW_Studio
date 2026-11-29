/**
 * Provider file-filter descriptors for native open/save dialogs.
 *
 * Filters are untrusted capability data. Invalid descriptors are dropped;
 * an empty result must not open an unfiltered OS dialog.
 */

import type { CapabilitySpec, OperationSpec, SourceFormat } from "./api.generated.ts";

export const MAX_FILE_FILTERS = 16;
export const MAX_EXTENSIONS_PER_FILTER = 32;
export const MAX_FILTER_LABEL = 80;

const EXTENSION = /^[A-Za-z0-9]{1,16}$/;
const MEDIA_TYPE =
  /^[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]{0,63}\/[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]{0,63}$/;

export interface FileFilterDescriptor {
  label: string;
  extensions: string[];
  mediaTypes: string[];
}

/** Tauri plugin-dialog filter: extensions without a leading dot. */
export interface NativeDialogFilter {
  name: string;
  extensions: string[];
}

export class FileFilterError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FileFilterError";
  }
}

/** Normalize one extension to a leading-dot-free alphanumeric token. */
export function normalizeExtension(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 17) return null;
  const withoutDot = trimmed.startsWith(".") ? trimmed.slice(1) : trimmed;
  if (!EXTENSION.test(withoutDot)) return null;
  return withoutDot.toLowerCase();
}

export function parseFileFilterDescriptors(raw: unknown): FileFilterDescriptor[] {
  if (!Array.isArray(raw)) return [];
  const out: FileFilterDescriptor[] = [];
  for (const item of raw) {
    if (out.length >= MAX_FILE_FILTERS) break;
    const parsed = parseOneFilter(item);
    if (parsed) out.push(parsed);
  }
  return out;
}

/** Require at least one valid filter. Throws rather than opening `*.*`. */
export function requireFileFilterDescriptors(raw: unknown): FileFilterDescriptor[] {
  const filters = parseFileFilterDescriptors(raw);
  if (filters.length === 0) {
    throw new FileFilterError("native file dialog refused unvalidated or empty file filters");
  }
  return filters;
}

export function toNativeDialogFilters(filters: readonly FileFilterDescriptor[]): NativeDialogFilter[] {
  return filters.map((filter) => ({
    name: filter.label,
    extensions: [...filter.extensions],
  }));
}

export function nativeDialogFiltersFromUnknown(raw: unknown): NativeDialogFilter[] {
  return toNativeDialogFilters(requireFileFilterDescriptors(raw));
}

export function intersectFileFilters(
  provider: readonly FileFilterDescriptor[],
  extra: readonly FileFilterDescriptor[]
): FileFilterDescriptor[] {
  if (extra.length === 0) return [...provider];
  const allowed = new Set(extra.flatMap((filter) => filter.extensions));
  const out: FileFilterDescriptor[] = [];
  for (const filter of provider) {
    const extensions = filter.extensions.filter((ext) => allowed.has(ext));
    if (extensions.length === 0) continue;
    out.push({ ...filter, extensions });
  }
  return out;
}

export function fileFiltersFromOperations(
  operations: readonly OperationSpec[],
  kind?: string
): FileFilterDescriptor[] {
  const out: FileFilterDescriptor[] = [];
  const seen = new Set<string>();
  for (const operation of operations) {
    if (kind && !operationMatchesKind(operation, kind)) continue;
    for (const filter of parseFileFilterDescriptors(operationFileFilters(operation))) {
      const key = `${filter.label}:${filter.extensions.join(",")}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(filter);
    }
  }
  return out;
}

export function fileFiltersFromCapabilities(
  capabilities: readonly CapabilitySpec[],
  kind?: string
): FileFilterDescriptor[] {
  const out: FileFilterDescriptor[] = [];
  const seen = new Set<string>();
  for (const capability of capabilities) {
    if (kind && !capabilityMatchesKind(capability, kind)) continue;
    const details = capability.details;
    const raw =
      details && typeof details === "object"
        ? (details as Record<string, unknown>).file_filters ??
          (details as Record<string, unknown>).fileFilters
        : undefined;
    for (const filter of parseFileFilterDescriptors(raw)) {
      const key = `${filter.label}:${filter.extensions.join(",")}`;
      if (seen.has(key)) continue;
      seen.add(key);
      out.push(filter);
    }
  }
  return out;
}

/** Provider capability data first; extras may only narrow, never widen. */
export function resolveDialogFileFilters(options: {
  operations?: readonly OperationSpec[];
  capabilities?: readonly CapabilitySpec[];
  kind?: string;
  extras?: unknown;
}): FileFilterDescriptor[] {
  const fromOps = fileFiltersFromOperations(options.operations ?? [], options.kind);
  const fromCaps =
    fromOps.length > 0
      ? []
      : fileFiltersFromCapabilities(options.capabilities ?? [], options.kind);
  const provider = fromOps.length > 0 ? fromOps : fromCaps;
  const extra = parseFileFilterDescriptors(options.extras);
  if (provider.length === 0) return [];
  if (extra.length === 0) return provider;
  return intersectFileFilters(provider, extra);
}

export function filtersFromDocumentFormats(formats: readonly SourceFormat[]): FileFilterDescriptor[] {
  const filters: FileFilterDescriptor[] = [];
  if (formats.includes("yaml")) {
    filters.push({ label: "YAML", extensions: ["yaml", "yml"], mediaTypes: ["application/yaml"] });
  }
  if (formats.includes("json")) {
    filters.push({ label: "JSON", extensions: ["json"], mediaTypes: ["application/json"] });
  }
  return filters;
}

export function operationFileFilters(operation: OperationSpec): unknown {
  const extra = operation as OperationSpec & Record<string, unknown>;
  return extra.file_filters ?? extra.fileFilters ?? extra.filters;
}

export function operationResourceKind(operation: OperationSpec): string {
  const extra = operation as OperationSpec & Record<string, unknown>;
  const kind = extra.resource_kind ?? extra.resourceKind;
  return typeof kind === "string" ? kind.trim() : "";
}

export function operationMatchesKind(operation: OperationSpec, kind: string): boolean {
  const wanted = kind.trim().toLowerCase();
  if (!wanted) return true;
  const declared = operationResourceKind(operation).toLowerCase();
  if (declared && declared === wanted) return true;
  const id = operation.id.toLowerCase();
  return id.includes(`.${wanted}.`) || id.endsWith(`.${wanted}`) || id.startsWith(`${wanted}.`);
}

function capabilityMatchesKind(capability: CapabilitySpec, kind: string): boolean {
  const wanted = kind.trim().toLowerCase();
  if (!wanted) return true;
  const id = capability.id.toLowerCase();
  if (id.includes(`.${wanted}.`) || id.startsWith(`resource.${wanted}`)) return true;
  const details = capability.details;
  if (details && typeof details === "object") {
    const declared = (details as Record<string, unknown>).resource_kind ??
      (details as Record<string, unknown>).resourceKind;
    if (typeof declared === "string" && declared.trim().toLowerCase() === wanted) return true;
  }
  return false;
}

function parseOneFilter(raw: unknown): FileFilterDescriptor | null {
  if (typeof raw === "string") {
    const extension = normalizeExtension(raw);
    if (!extension) return null;
    return { label: extension, extensions: [extension], mediaTypes: [] };
  }
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const record = raw as Record<string, unknown>;
  const labelRaw = record.label ?? record.name;
  if (typeof labelRaw !== "string") return null;
  const label = sanitizeLabel(labelRaw);
  if (!label) return null;
  const extensionsRaw = record.extensions;
  if (!Array.isArray(extensionsRaw)) return null;
  const extensions: string[] = [];
  const seen = new Set<string>();
  for (const item of extensionsRaw) {
    if (extensions.length >= MAX_EXTENSIONS_PER_FILTER) break;
    const extension = normalizeExtension(item);
    if (!extension || seen.has(extension)) continue;
    seen.add(extension);
    extensions.push(extension);
  }
  if (extensions.length === 0) return null;
  const mediaRaw = record.media_types ?? record.mediaTypes;
  const mediaTypes: string[] = [];
  if (Array.isArray(mediaRaw)) {
    for (const item of mediaRaw) {
      if (typeof item !== "string") continue;
      const media = item.trim();
      if (!MEDIA_TYPE.test(media)) continue;
      mediaTypes.push(media);
    }
  }
  return { label, extensions, mediaTypes };
}

function sanitizeLabel(value: string): string {
  const compact = value.replace(/[\u0000-\u001f\u007f]/g, "").trim();
  if (!compact || compact.length > MAX_FILTER_LABEL) return "";
  if (/[/\\]/.test(compact)) return "";
  return compact;
}
