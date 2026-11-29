/**
 * Path privacy for telemetry and resource snapshots.
 *
 * Absolute filesystem paths may appear in authored documents and native-dialog
 * results. They must not leak into telemetry beyond a redacted token.
 */

export const REDACTED_PATH = "[path]";

const WELL_KNOWN_ROOT = /(^|\/)(Users|home|tmp|var|private|opt|etc|Volumes|mnt|root)(\/|$)/;
const WINDOWS_DRIVE = /^[A-Za-z]:[\\/]/;
const FILE_URL = /^file:\/\//i;
const UNC = /^\\\\/;
const FILE_SUFFIX = /\.[A-Za-z0-9]{1,16}$/;

/** True for an absolute filesystem path, not a JSON pointer or URL path. */
export function isAbsoluteFilesystemPath(value: string): boolean {
  const text = value.trim();
  if (text.length < 2 || text.length > 4096) return false;
  if (WINDOWS_DRIVE.test(text) || UNC.test(text) || FILE_URL.test(text)) return true;
  if (!text.startsWith("/") || text.startsWith("//")) return false;
  if (WELL_KNOWN_ROOT.test(text)) return true;
  const parts = text.split("/").filter(Boolean);
  if (parts.length < 2) return false;
  const last = parts[parts.length - 1] ?? "";
  return FILE_SUFFIX.test(last);
}

/** Basename only — never a directory prefix. */
export function displayNameFromPath(path: string): string {
  const parts = path.split(/[/\\]/).filter(Boolean);
  const last = parts[parts.length - 1] ?? "";
  return last || REDACTED_PATH;
}

/** Replace an absolute path with `[path]` plus an optional basename. */
export function redactPathString(value: string): string {
  if (!isAbsoluteFilesystemPath(value)) return value;
  const base = displayNameFromPath(value);
  if (!base || base === REDACTED_PATH) return REDACTED_PATH;
  if (value.trim() === base) return value;
  return `${REDACTED_PATH}:${base}`;
}

/**
 * Walk JSON-like values and redact absolute filesystem paths.
 * Does not treat JSON pointers such as `/mesh/path` as files.
 */
export function redactPathsDeep(value: unknown, seen: WeakSet<object> = new WeakSet<object>()): unknown {
  if (typeof value === "string") return redactPathString(value);
  if (value === null || typeof value !== "object") return value;
  if (seen.has(value)) return "[circular]";
  seen.add(value);
  if (Array.isArray(value)) {
    return value.map((item) => redactPathsDeep(item, seen));
  }
  const result: Record<string, unknown> = {};
  for (const [key, item] of Object.entries(value as Record<string, unknown>)) {
    result[key] = redactPathsDeep(item, seen);
  }
  return result;
}

export function containsAbsoluteFilesystemPath(value: unknown): boolean {
  if (typeof value === "string") return isAbsoluteFilesystemPath(value);
  if (value === null || typeof value !== "object") return false;
  if (Array.isArray(value)) return value.some(containsAbsoluteFilesystemPath);
  return Object.values(value as Record<string, unknown>).some(containsAbsoluteFilesystemPath);
}
