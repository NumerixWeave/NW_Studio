/** Artifact path containment. Opaque resource handles are not filesystem paths. */

import type { ResourceHandle, RunArtifact } from "./api.generated.ts";

const WINDOWS_DRIVE = /^[a-zA-Z]:/;

export interface ContainedPath {
  path: string;
}

export function isOpaqueResourceHandle(value: string): boolean {
  const trimmed = value.trim();
  if (!trimmed) return false;
  if (WINDOWS_DRIVE.test(trimmed) && (trimmed[2] === "/" || trimmed[2] === "\\")) {
    return false;
  }
  return /^[a-z][a-z0-9+.-]*:/i.test(trimmed);
}

export function resolveContainedLocalPath(
  candidate: string,
  roots: readonly string[]
): string | null {
  if (!candidate.trim() || roots.length === 0) return null;
  if (isOpaqueResourceHandle(candidate)) return null;
  for (const root of roots) {
    const resolved = containAgainstRoot(candidate, root);
    if (resolved !== null) return resolved;
  }
  return null;
}

export function localPathFromArtifact(
  artifact: RunArtifact,
  roots: readonly string[]
): string | null {
  const handle = artifact.handle;
  if (!handle || typeof handle.handle !== "string") return null;
  return localPathFromHandle(handle, roots);
}

export function localPathFromHandle(
  handle: ResourceHandle,
  roots: readonly string[]
): string | null {
  const raw = handle.handle;
  if (typeof raw !== "string" || !raw.trim()) return null;
  if (isOpaqueResourceHandle(raw)) return null;
  return resolveContainedLocalPath(raw, roots);
}

interface ParsedPath {
  abs: boolean;
  drive: string;
  parts: string[];
}

function containAgainstRoot(candidate: string, root: string): string | null {
  if (!root.trim()) return null;
  const rootPath = parsePath(root);
  const candidatePath = parsePath(candidate);
  if (rootPath === null || candidatePath === null) return null;
  const resolved =
    !candidatePath.abs && candidatePath.drive === ""
      ? {
          abs: rootPath.abs,
          drive: rootPath.drive,
          parts: [...rootPath.parts, ...candidatePath.parts],
        }
      : candidatePath;
  if (resolved.drive !== rootPath.drive) return null;
  if (rootPath.abs !== resolved.abs) return null;
  if (resolved.parts.length < rootPath.parts.length) return null;
  for (let i = 0; i < rootPath.parts.length; i += 1) {
    if (resolved.parts[i] !== rootPath.parts[i]) return null;
  }
  return formatPath(resolved);
}

function parsePath(path: string): ParsedPath | null {
  if (path.includes("\0")) return null;
  let normalized = path.trim().replace(/\\/g, "/");
  if (!normalized) return null;
  let drive = "";
  let abs = false;
  const driveMatch = normalized.match(/^([a-zA-Z]:)(\/.*)?$/);
  if (driveMatch) {
    drive = driveMatch[1]!.toLowerCase();
    normalized = driveMatch[2] ?? "/";
    abs = true;
  } else if (normalized.startsWith("/")) {
    abs = true;
  }
  const parts: string[] = [];
  for (const part of normalized.split("/")) {
    if (part === "" || part === ".") continue;
    if (part === "..") return null;
    parts.push(part);
  }
  return { abs, drive, parts };
}

function formatPath(path: ParsedPath): string {
  const joined = path.parts.join("/");
  if (path.drive) return joined ? `${path.drive}/${joined}` : `${path.drive}/`;
  if (path.abs) return `/${joined}`;
  return joined;
}
