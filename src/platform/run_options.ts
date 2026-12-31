/**
 * How a run is started: backend, number of processes, launcher, devices.
 *
 * Run options are not part of the document. A service from protocol 1.1 on describes what the
 * selected application accepts and what this machine offers; older services refuse a request
 * that carries options, so nothing is sent to them.
 */

import type { Diagnostic, SemanticVersion, SupportMaturity } from "./api.generated.ts";
import { capabilityRequest, getNegotiatedProtocol } from "./capability_client.ts";
import { jsonEqual } from "./document_store.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { ApiRequestError } from "../tauri.ts";

export type RunOptionValues = Record<string, unknown>;

export interface RunOptionChoice {
  value: string;
  title?: string;
  maturity?: SupportMaturity;
  available?: boolean;
  unavailable_reason?: string;
  max_processes?: number | null;
}

export interface RunOptionsDescriptor {
  app_id: string;
  supported: boolean;
  unsupported_reason?: string;
  options_schema?: JsonSchema;
  defaults?: RunOptionValues;
  backends?: RunOptionChoice[];
  launchers?: RunOptionChoice[];
  machine?: { cpu_count?: number; gpu_count?: number } | null;
}

export type RunOptionsStatus = "unsupported" | "loading" | "ready" | "failed";

export interface RunOptionsState {
  appId: string | null;
  status: RunOptionsStatus;
  /** Why there are no options, or why they could not be read. */
  message: string;
  descriptor: RunOptionsDescriptor | null;
  values: RunOptionValues;
  diagnostics: Diagnostic[];
}

export interface RunOptionsController {
  getState(): RunOptionsState;
  subscribe(listener: () => void): () => void;
  /** Read the options of an application; `refresh` looks at the machine again. */
  load(appId: string | null, refresh?: boolean): Promise<void>;
  setValues(values: RunOptionValues): void;
  /** Findings about the options of one application; ignored when another one is shown. */
  setDiagnostics(appId: string, diagnostics: Diagnostic[]): void;
  /**
   * The options to send for an application; undefined starts with the service's defaults. Waits
   * for a running read when the user has chosen options, and rejects when they cannot be used.
   */
  forRequest(appId: string): Promise<RunOptionValues | undefined>;
}

export interface RunOptionsControllerInput {
  request?: <T>(path: string) => Promise<T>;
  protocol?: () => SemanticVersion | null;
}

const OLD_SERVICE = "This service has no run options. The backend comes from its TI_BACKEND environment variable.";

export function createRunOptionsController(input: RunOptionsControllerInput = {}): RunOptionsController {
  const request = input.request ?? (<T>(path: string) => capabilityRequest<T>(path));
  const protocol = input.protocol ?? (() => getNegotiatedProtocol()?.protocol ?? null);
  const listeners = new Set<() => void>();
  const chosen = new Map<string, RunOptionValues>();
  let generation = 0;
  let pending: Promise<void> = Promise.resolve();
  let state: RunOptionsState = emptyState(null, "unsupported", "");

  function update(next: Partial<RunOptionsState>): void {
    state = { ...state, ...next };
    for (const listener of listeners) listener();
  }

  return {
    getState: () => state,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    load(appId, refresh = false) {
      pending = read(appId, refresh);
      return pending;
    },
    setValues(values) {
      if (state.appId === null) return;
      chosen.set(state.appId, values);
      update({ values, diagnostics: [] });
    },
    setDiagnostics(appId, diagnostics) {
      if (state.appId === appId) update({ diagnostics });
    },
    async forRequest(appId) {
      if (!hasRunOptions(protocol())) return undefined;
      const values = Object.entries(chosen.get(appId) ?? {}).filter(([, value]) => value !== undefined && value !== null);
      if (values.length === 0) return undefined;
      if (state.appId !== appId) void this.load(appId);
      if (state.descriptor === null) await pending;
      if (state.appId !== appId || state.descriptor === null) {
        if (state.appId === appId && state.status === "unsupported") return undefined;
        throw new Error(`The run options could not be read, so the run was not started. ${state.message}`.trim());
      }
      const defaults = state.descriptor.defaults ?? {};
      const set = values.filter(([key, value]) => !jsonEqual(value, defaults[key]));
      return set.length === 0 ? undefined : Object.fromEntries(set);
    },
  };

  async function read(appId: string | null, refresh: boolean): Promise<void> {
    const token = ++generation;
    if (appId === null) {
      update(emptyState(null, "unsupported", ""));
      return;
    }
    if (!hasRunOptions(protocol())) {
      update(emptyState(appId, "unsupported", OLD_SERVICE));
      return;
    }
    // "Check again" keeps the form; the last description stays valid until a new one arrives.
    const descriptor = refresh && state.appId === appId ? state.descriptor : null;
    update({ ...emptyState(appId, "loading", ""), descriptor, values: chosen.get(appId) ?? {} });
    const path = `/api/apps/${encodeURIComponent(appId)}/run-options${refresh ? "?refresh=true" : ""}`;
    try {
      const descriptor = await request<RunOptionsDescriptor>(path);
      if (token !== generation) return;
      update(
        descriptor.supported
          ? { status: "ready", descriptor }
          : { status: "unsupported", descriptor: null, message: descriptor.unsupported_reason || "This application has no run options." }
      );
    } catch (error) {
      if (token !== generation) return;
      if (error instanceof ApiRequestError && (error.status === 404 || error.status === 405)) {
        update({ status: "unsupported", descriptor: null, message: OLD_SERVICE });
        return;
      }
      update({ status: "failed", message: refusalMessage(error) });
    }
  }
}

function hasRunOptions(version: SemanticVersion | null): boolean {
  return version !== null && version.major === 1 && version.minor >= 1;
}

function emptyState(appId: string | null, status: RunOptionsStatus, message: string): RunOptionsState {
  return { appId, status, message, descriptor: null, values: {}, diagnostics: [] };
}

/** The service explains a refusal in the body of its error response. */
export function refusalMessage(err: unknown): string {
  const fallback = err instanceof Error ? err.message : String(err);
  const body = err instanceof ApiRequestError ? err.body : null;
  if (body === null || typeof body !== "object") return fallback;
  const envelope = body as { message?: unknown; details?: unknown };
  if (typeof envelope.message !== "string" || envelope.message === "") return fallback;
  const details = envelope.details !== null && typeof envelope.details === "object" ? envelope.details : {};
  const reason = (details as { reason?: unknown }).reason;
  if (typeof reason !== "string" || reason === "") return envelope.message;
  return /[.!?]$/.test(envelope.message) ? `${envelope.message} ${reason}` : `${envelope.message}: ${reason}`;
}

/** Findings of a refused start; each names the option or the document field it is about. */
export function refusalDiagnostics(error: unknown): { options: Diagnostic[]; document: Diagnostic[] } {
  const body = error instanceof ApiRequestError ? error.body : null;
  const details = isRecord(body) && isRecord(body["details"]) ? body["details"] : {};
  const listed = Array.isArray(details["diagnostics"]) ? details["diagnostics"].filter(isDiagnostic) : [];
  return {
    options: listed.filter((item) => item["scope"] === "run_options"),
    document: listed.filter((item) => item["scope"] !== "run_options"),
  };
}

function isDiagnostic(value: unknown): value is Diagnostic {
  return isRecord(value) && typeof value["message"] === "string" && typeof value["pointer"] === "string";
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

let installed: RunOptionsController | null = null;

export function installRunOptions(controller: RunOptionsController | null): RunOptionsController | null {
  installed = controller;
  return controller;
}

/** The process-wide run options, shared by every view that shows them. */
export function getRunOptions(): RunOptionsController | null {
  return installed;
}
