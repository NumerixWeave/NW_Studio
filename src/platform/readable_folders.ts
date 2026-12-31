/** The folders that the service may read, from protocol 1.4 on: the home folder and those the user added. */

import { getNegotiatedProtocol, protocolRangeContains } from "./capability_client.ts";
import { displayNameFromPath } from "./path_privacy.ts";
import { ApiRequestError } from "../tauri.ts";

const FOLDERS_SINCE = { major: 1, minor: 4, patch: 0 };

export function serviceReadsFolders(): boolean {
  const protocol = getNegotiatedProtocol()?.protocol;
  return protocol !== undefined && protocolRangeContains(protocol, FOLDERS_SINCE);
}

/**
 * How the service gets to know where a document is. With the full path it finds the files beside
 * the document. A service before protocol 1.4 refuses a full path, so it gets the name only.
 */
export function pathForService(path: string): string {
  return serviceReadsFolders() || !/^(\/|\\\\|[A-Za-z]:)/.test(path) ? path : displayNameFromPath(path);
}

export interface ReadableFolders {
  /** Always readable. */
  home: string;
  added: string[];
}

/** Commands of the desktop shell. A change counts from the next start of the service on. */
export interface ReadableFoldersShell {
  list(): Promise<ReadableFolders>;
  add(folder: string): Promise<void>;
  remove(folder: string): Promise<void>;
}

/** The folder that the user would have to add, when that is why the service refused; else "". */
export function refusedFolder(error: unknown): string {
  const body = error instanceof ApiRequestError ? parsed(error.body) : null;
  if (!isRecord(body) || body["code"] !== "path_outside_allowed_root" || !isRecord(body["details"])) return "";
  const folder = body["details"]["folder"];
  return typeof folder === "string" ? folder : "";
}

function parsed(body: unknown): unknown {
  if (typeof body !== "string") return body;
  try {
    return JSON.parse(body) as unknown;
  } catch {
    return null;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
