/**
 * Bridge between the front-end and the Tauri shell / sidecar. The only module
 * that knows the backend URL and auth token: all sidecar HTTP goes through `api<T>()`.
 */

import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  nativeDialogFiltersFromUnknown,
  type FileFilterDescriptor,
} from "./platform/file_filters.ts";

export interface BackendInfo {
  port: number;
  token: string;
  providers: string[];
}

export interface ApiError {
  status: number;
  body: unknown;
  message: string;
}

export class ApiRequestError extends Error {
  readonly status: number;
  readonly body: unknown;

  constructor(err: ApiError) {
    super(err.message);
    this.name = "ApiRequestError";
    this.status = err.status;
    this.body = err.body;
  }
}

let _backendCache: BackendInfo | null = null;

/** Call `get_backend` once (cached); throws `"sidecar not ready"` while the sidecar starts. */
export async function getBackend(): Promise<BackendInfo> {
  if (_backendCache !== null) return _backendCache;
  const result = await invoke<BackendInfo>("get_backend");
  _backendCache = result;
  return result;
}

/** Clear the backend cache and invoke `restart_backend`. */
export async function restartBackend(): Promise<void> {
  _backendCache = null;
  await invoke("restart_backend");
}

/** The error string the Rust shell emits while the sidecar is still starting. */
const SIDECAR_NOT_READY_MSG = "sidecar not ready";

function isSidecarNotReady(err: unknown): boolean {
  if (err instanceof Error) {
    return err.message.toLowerCase().includes(SIDECAR_NOT_READY_MSG);
  }
  if (typeof err === "string") {
    return err.toLowerCase().includes(SIDECAR_NOT_READY_MSG);
  }
  return false;
}

/**
 * Poll `get_backend` until the sidecar is up (the shell emits no ready event).
 * Only the "sidecar not ready" rejection keeps polling; other errors are re-thrown.
 */
export async function getBackendReady(
  opts: { intervalMs?: number; maxAttempts?: number } = {}
): Promise<BackendInfo> {
  if (_backendCache !== null) return _backendCache;

  const intervalMs = opts.intervalMs ?? 1000;
  const maxAttempts = opts.maxAttempts ?? 0; // 0 = unlimited

  const LOG_EVERY = 10; // log on attempt 1, then every Nth attempt

  let attempt = 0;
  while (true) {
    attempt++;
    try {
      return await getBackend();
    } catch (err) {
      if (!isSidecarNotReady(err)) {
        console.error("[tauri] getBackendReady: unexpected error on attempt", attempt, err);
        throw err;
      }

      if (attempt === 1 || attempt % LOG_EVERY === 0) {
        console.log(
          `[tauri] getBackendReady: sidecar not ready yet (attempt ${attempt}${maxAttempts > 0 ? `/${maxAttempts}` : ""})…`
        );
      }

      if (maxAttempts > 0 && attempt >= maxAttempts) {
        throw new Error(
          `Backend not ready after ${attempt} attempt(s). Is the sidecar running?`
        );
      }
      await new Promise<void>((resolve) => setTimeout(resolve, intervalMs));
    }
  }
}

/** Fetch a sidecar `path` (e.g. `/api/apps`) with the auth header; throws `ApiRequestError` on non-2xx. */
export async function api<T>(
  path: string,
  body?: unknown,
  init?: RequestInit
): Promise<T> {
  const { port, token } = await getBackend();
  const url = `http://127.0.0.1:${port}${path}`;

  // Caller headers go first so they cannot override X-Auth-Token or Content-Type.
  const headers: Record<string, string> = {
    ...((init?.headers as Record<string, string>) ?? {}),
    "X-Auth-Token": token,
  };
  if (body !== undefined && !headers["Content-Type"]) {
    headers["Content-Type"] = "application/json";
  }

  const response = await fetch(url, {
    ...init,
    headers,
    body: body !== undefined ? JSON.stringify(body) : init?.body,
    method: init?.method ?? (body !== undefined ? "POST" : "GET"),
  });

  if (!response.ok) {
    let parsed: unknown = null;
    const ct = response.headers.get("content-type") ?? "";
    if (ct.includes("application/json")) {
      try {
        parsed = await response.json();
      } catch {
        parsed = null;
      }
    } else {
      parsed = await response.text().catch(() => null);
    }
    throw new ApiRequestError({
      status: response.status,
      body: parsed,
      message: `API ${response.status} at ${path}`,
    });
  }

  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    return response.json() as Promise<T>;
  }
  return response.text() as unknown as Promise<T>;
}

/** Authenticated streaming fetch that preserves the response body (protocol SSE). */
export async function apiStreamRequest(
  path: string,
  init: RequestInit = {}
): Promise<Response> {
  const { port, token } = await getBackend();
  const url = `http://127.0.0.1:${port}${path}`;
  const headers: Record<string, string> = {
    ...((init.headers as Record<string, string>) ?? {}),
    "X-Auth-Token": token,
  };
  const response = await fetch(url, {
    method: "GET",
    ...init,
    headers,
  });
  if (!response.ok) {
    const parsed = await response.text().catch(() => null);
    throw new ApiRequestError({
      status: response.status,
      body: parsed,
      message: `API ${response.status} at ${path}`,
    });
  }
  return response;
}

/** Canonicalize `path` and reject anything outside `allowedRoots`. */
export async function resolveContainedPath(
  path: string,
  allowedRoots: readonly string[]
): Promise<string> {
  return invoke<string>("resolve_contained_path", {
    path,
    allowedRoots: [...allowedRoots],
  });
}

/** Open a path already accepted by containment checks. */
export async function openContainedPath(path: string): Promise<void> {
  const { openPath } = await import("@tauri-apps/plugin-opener");
  await openPath(path);
}

const YAML_FILTERS: FileFilterDescriptor[] = [
  { label: "YAML", extensions: ["yaml", "yml"], mediaTypes: ["application/yaml"] },
];
const MESH_FILTERS: FileFilterDescriptor[] = [
  { label: "Mesh", extensions: ["inp", "msh", "vtu"], mediaTypes: [] },
];

export interface NativeOpenDialogOptions {
  filters: unknown;
  multiple?: boolean;
  title?: string;
}

export interface NativeSaveDialogOptions {
  filters: unknown;
  defaultPath?: string;
  title?: string;
}

/** Native open dialog with validated filters; empty or invalid filters are refused so the OS never shows `*.*`. */
export async function openNativeFileDialog(
  options: NativeOpenDialogOptions
): Promise<string | null> {
  const filters = nativeDialogFiltersFromUnknown(options.filters);
  const result = await open({
    multiple: options.multiple ?? false,
    title: options.title,
    filters,
  });
  if (result === null || result === undefined) return null;
  if (Array.isArray(result)) return result[0] ?? null;
  return result;
}

/** Native save dialog with validated provider file filters. */
export async function saveNativeFileDialog(
  options: NativeSaveDialogOptions
): Promise<string | null> {
  const filters = nativeDialogFiltersFromUnknown(options.filters);
  const result = await save({
    defaultPath: options.defaultPath,
    title: options.title,
    filters,
  });
  return result ?? null;
}

/** Mesh file picker (.inp, .msh, .vtu); `null` if cancelled. */
export async function openMeshDialog(): Promise<string | null> {
  return openNativeFileDialog({ filters: MESH_FILTERS });
}

/** YAML config picker; `null` if cancelled. */
export async function openYamlDialog(): Promise<string | null> {
  return openNativeFileDialog({ filters: YAML_FILTERS });
}

/** YAML save dialog; `null` if cancelled. */
export async function saveYamlDialog(
  defaultName = "config.yaml"
): Promise<string | null> {
  return saveNativeFileDialog({
    defaultPath: defaultName,
    filters: YAML_FILTERS,
  });
}

export async function readTextFile(path: string): Promise<string> {
  return invoke<string>("read_text_file", { path });
}

export async function writeTextFile(path: string, contents: string): Promise<void> {
  await invoke("write_text_file", { path, contents });
}

export type WorkspaceStatus =
  | "ready"
  | "missing_python"
  | "needs_picker";

export async function ensureWorkspaceReady(): Promise<WorkspaceStatus> {
  return invoke<WorkspaceStatus>("ensure_workspace_ready");
}

/** Set the NumerixWeave workspace root; returns the resolved path. */
export async function selectWorkspace(folder: string): Promise<string> {
  return invoke<string>("select_workspace", { folder });
}

/** Set the folder containing `.venv/`; returns the resolved Python binary path. */
export async function selectPython(folder: string): Promise<string> {
  return invoke<string>("select_python", { folder });
}

/** @internal Reset the backend cache. */
export function _resetBackendCache(): void {
  _backendCache = null;
}
