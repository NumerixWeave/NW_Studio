/**
 * Recent resource handles and inspection envelopes.
 *
 * This is not an application document. Authored YAML stays in DocumentStore.
 * Studio stores opaque handles plus provider-returned inspections/catalogs.
 */

import type {
  CapabilitySpec,
  Catalog,
  Diagnostic,
  OperationSpec,
  ResourceHandle,
  ResourceInspection,
} from "./api.generated.ts";
import { displayNameFromPath, redactPathsDeep } from "./path_privacy.ts";

export const MAX_RECENT_RESOURCES = 12;

export interface ResourceRecord {
  handle: ResourceHandle;
  inspection: ResourceInspection | null;
  catalogs: Catalog[];
  operationId: string;
  selectedAt: number;
  diagnostics: Diagnostic[];
}

export interface ResourceState {
  appId: string | null;
  operations: OperationSpec[];
  capabilities: CapabilitySpec[];
  providerCatalogs: Catalog[];
  records: ResourceRecord[];
  activeHandle: string | null;
}

export type ResourceAction =
  | {
      type: "bind-provider";
      appId: string;
      operations: OperationSpec[];
      capabilities: CapabilitySpec[];
      catalogs?: Catalog[];
    }
  | { type: "clear-provider" }
  | { type: "upsert-record"; record: ResourceRecord; activate?: boolean }
  | { type: "set-active"; handle: string | null }
  | { type: "reset" };

export interface ResourceStore {
  getState(): ResourceState;
  dispatch(action: ResourceAction): ResourceState;
  subscribe(listener: () => void): () => void;
}

export function createEmptyResourceState(): ResourceState {
  return {
    appId: null,
    operations: [],
    capabilities: [],
    providerCatalogs: [],
    records: [],
    activeHandle: null,
  };
}

export function createResourceStore(initial?: ResourceState): ResourceStore {
  let state = initial ? cloneState(initial) : createEmptyResourceState();
  const listeners = new Set<() => void>();
  return {
    getState: () => state,
    dispatch(action: ResourceAction): ResourceState {
      state = reduceResourceState(state, action);
      for (const listener of listeners) listener();
      return state;
    },
    subscribe(listener: () => void): () => void {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
  };
}

export function reduceResourceState(state: ResourceState, action: ResourceAction): ResourceState {
  switch (action.type) {
    case "bind-provider":
      return {
        appId: action.appId,
        operations: cloneJson(action.operations),
        capabilities: cloneJson(action.capabilities),
        providerCatalogs: cloneJson(action.catalogs ?? []),
        records: [],
        activeHandle: null,
      };
    case "clear-provider":
    case "reset":
      return createEmptyResourceState();
    case "upsert-record": {
      const next = cloneState(state);
      const handle = action.record.handle.handle;
      const record = cloneJson(action.record);
      const index = next.records.findIndex((item) => item.handle.handle === handle);
      if (index >= 0) next.records.splice(index, 1);
      next.records.unshift(record);
      if (next.records.length > MAX_RECENT_RESOURCES) {
        next.records.length = MAX_RECENT_RESOURCES;
      }
      if (action.activate !== false) next.activeHandle = handle;
      return next;
    }
    case "set-active":
      return { ...cloneState(state), activeHandle: action.handle };
    default:
      return state;
  }
}

export function catalogsFromState(state: ResourceState): Catalog[] {
  const byId = new Map<string, Catalog>();
  for (const catalog of state.providerCatalogs) {
    if (catalog.id) byId.set(catalog.id, catalog);
  }
  for (const record of [...state.records].reverse()) {
    for (const catalog of record.catalogs) {
      if (catalog.id) byId.set(catalog.id, catalog);
    }
  }
  return [...byId.values()];
}

export function catalogById(state: ResourceState, id: string): Catalog | undefined {
  if (!id) return undefined;
  for (const record of state.records) {
    const found = record.catalogs.find((item) => item.id === id);
    if (found) return found;
  }
  return state.providerCatalogs.find((item) => item.id === id);
}

export function recordByHandle(state: ResourceState, handle: string): ResourceRecord | undefined {
  return state.records.find((item) => item.handle.handle === handle);
}

export function activeRecord(state: ResourceState): ResourceRecord | undefined {
  if (!state.activeHandle) return state.records[0];
  return recordByHandle(state, state.activeHandle) ?? state.records[0];
}

export function resourceLabel(handle: ResourceHandle, fallbackPath?: string): string {
  if (handle.label.trim()) return handle.label.trim();
  if (fallbackPath) return displayNameFromPath(fallbackPath);
  return handle.handle;
}

/** Telemetry-safe projection: handles and inspections, never absolute paths. */
export function resourceStateForTelemetry(state: ResourceState): unknown {
  return redactPathsDeep({
    appId: state.appId,
    activeHandle: state.activeHandle,
    operationIds: state.operations.map((item) => item.id),
    capabilityIds: state.capabilities.map((item) => item.id),
    catalogIds: catalogsFromState(state).map((item) => item.id),
    records: state.records.map((record) => ({
      handle: record.handle.handle,
      kind: record.handle.kind,
      label: record.handle.label,
      operationId: record.operationId,
      factCount: record.inspection?.facts.length ?? 0,
      tableCount: record.inspection?.tables.length ?? 0,
      catalogIds: record.catalogs.map((item) => item.id),
    })),
  });
}

function cloneState(state: ResourceState): ResourceState {
  return cloneJson(state);
}

function cloneJson<T>(value: T): T {
  return value === undefined ? value : (JSON.parse(JSON.stringify(value)) as T);
}
