/**
 * Generic resource pick/inspect controller.
 *
 * Studio never parses mesh, voxel, restart, or material files. It opens a
 * validated native dialog, sends the chosen path to a provider operation, and
 * stores the returned handle plus inspection envelope.
 */

import { capabilityRequest } from "./capability_client.ts";
import type {
  CapabilitySpec,
  Catalog,
  CatalogEntry,
  OperationResult,
  OperationSpec,
  ResourceHandle,
  ResourceInspection,
} from "./api.generated.ts";
import {
  fileFiltersFromCapabilities,
  fileFiltersFromOperations,
  operationFileFilters,
  operationMatchesKind,
  operationResourceKind,
  resolveDialogFileFilters,
  type FileFilterDescriptor,
} from "./file_filters.ts";
import { refusedFolder } from "./readable_folders.ts";
import { refusalMessage } from "./run_options.ts";
import { displayNameFromPath, redactPathString, redactPathsDeep } from "./path_privacy.ts";
import {
  activeRecord,
  catalogById,
  catalogsFromState,
  createResourceStore,
  resourceLabel,
  resourceStateForTelemetry,
  type ResourceRecord,
  type ResourceStore,
} from "./resource_store.ts";

export type ResourceFailureReason =
  | "cancelled"
  | "no-resource-capability"
  | "no-filters"
  | "unavailable"
  | "inspect-failed"
  | "error";

export type PickResourceResult =
  | { ok: true; record: ResourceRecord; path: string; documentValue: string }
  | { ok: false; reason: ResourceFailureReason; message: string };

export interface ResourceTransport {
  request<T>(path: string, body?: unknown): Promise<T>;
}

export interface ResourceDialog {
  open(filters: FileFilterDescriptor[], options?: { title?: string }): Promise<string | null>;
}

export interface ResourceTelemetry {
  mark(name: string, data?: unknown): void;
}

export interface BindProviderOptions {
  appId: string;
  operations?: readonly OperationSpec[];
  capabilities?: readonly CapabilitySpec[];
  catalogs?: readonly Catalog[];
}

export interface InspectOptions {
  kind?: string;
  operationId?: string;
  /** When set, extras.filters may only narrow provider filters. */
  extraFilters?: unknown;
  title?: string;
}

export interface ReferenceResolution {
  catalog: Catalog | null;
  entries: CatalogEntry[];
  current: unknown;
  stale: boolean;
  unavailable: boolean;
  reason: string;
}

export interface ResourceControllerOptions {
  store?: ResourceStore;
  transport?: ResourceTransport;
  dialog?: ResourceDialog;
  telemetry?: ResourceTelemetry;
}

export interface ResourceController {
  readonly store: ResourceStore;
  bindProvider(options: BindProviderOptions): void;
  clearProvider(): void;
  close(): void;
  hasResourceCapabilities(): boolean;
  unavailableReason(): string;
  inspectOperations(kind?: string): OperationSpec[];
  fileFilters(kind?: string, extraFilters?: unknown): FileFilterDescriptor[];
  pickAndInspect(options?: InspectOptions): Promise<PickResourceResult>;
  inspectPath(path: string, options?: InspectOptions): Promise<PickResourceResult>;
  catalogById(id: string): Catalog | undefined;
  catalogs(): Catalog[];
  resolveReference(catalogId: string, current: unknown): ReferenceResolution;
  activeInspection(): ResourceInspection | null;
  inspectionForValue(value: unknown): ResourceInspection | null;
  recent(): ResourceRecord[];
  snapshotForTelemetry(): unknown;
}

let activeController: ResourceController | null = null;

export function bindResourceController(controller: ResourceController | null): void {
  activeController = controller;
}

export function getResourceController(): ResourceController | null {
  return activeController;
}

/** @internal */
export function _resetResourceControllerForTest(): void {
  activeController = null;
}

export function defaultResourceTransport(): ResourceTransport {
  return {
    request<T>(path: string, body?: unknown): Promise<T> {
      return capabilityRequest<T>(path, body);
    },
  };
}

export function defaultResourceDialog(): ResourceDialog {
  return {
    async open(filters, options) {
      const { openNativeFileDialog } = await import("../tauri.ts");
      return openNativeFileDialog({ filters, title: options?.title });
    },
  };
}

export function createResourceController(
  options: ResourceControllerOptions = {}
): ResourceController {
  const store = options.store ?? createResourceStore();
  const transport = options.transport ?? defaultResourceTransport();
  const dialog = options.dialog ?? defaultResourceDialog();
  const telemetry = options.telemetry;
  const localPaths = new Map<string, string>();
  let closed = false;

  const controller: ResourceController = {
    store,
    bindProvider(next) {
      assertOpen();
      localPaths.clear();
      store.dispatch({
        type: "bind-provider",
        appId: next.appId,
        operations: [...(next.operations ?? [])],
        capabilities: [...(next.capabilities ?? [])],
        catalogs: [...(next.catalogs ?? [])],
      });
    },
    clearProvider() {
      localPaths.clear();
      store.dispatch({ type: "clear-provider" });
    },
    close() {
      closed = true;
      localPaths.clear();
      store.dispatch({ type: "reset" });
      if (activeController === controller) activeController = null;
    },
    hasResourceCapabilities() {
      const state = store.getState();
      return providerHasResourceCapabilities(state.operations, state.capabilities);
    },
    unavailableReason() {
      const state = store.getState();
      if (inspectOperationsFrom(state.operations).length > 0) return "";
      const unavailable = state.operations.find(
        (item) => isInspectOperation(item) && item.available === false && item.unavailable_reason.trim()
      );
      if (unavailable) return unavailable.unavailable_reason;
      return "This application does not declare resource inspection capabilities.";
    },
    inspectOperations(kind) {
      return inspectOperationsFrom(store.getState().operations, kind);
    },
    fileFilters(kind, extraFilters) {
      const state = store.getState();
      return resolveDialogFileFilters({
        operations: state.operations,
        capabilities: state.capabilities,
        kind,
        extras: extraFilters,
      });
    },
    async pickAndInspect(inspectOptions = {}) {
      assertOpen();
      const prepared = prepareInspect(store, inspectOptions);
      if (!prepared.ok) return prepared;
      let path: string | null;
      try {
        path = await dialog.open(prepared.filters, {
          title: inspectOptions.title ?? prepared.operation.title,
        });
      } catch (err) {
        return fail("error", String(err));
      }
      if (!path) return fail("cancelled", "resource pick cancelled");
      return invokeInspect(path, prepared.operation);
    },
    async inspectPath(path, inspectOptions = {}) {
      assertOpen();
      const prepared = prepareInspect(store, inspectOptions);
      if (!prepared.ok) return prepared;
      return invokeInspect(path, prepared.operation);
    },
    catalogById(id) {
      return catalogById(store.getState(), id);
    },
    catalogs() {
      return catalogsFromState(store.getState());
    },
    resolveReference(catalogId, current) {
      return resolveReferenceValue(catalogById(store.getState(), catalogId) ?? null, current);
    },
    activeInspection() {
      return activeRecord(store.getState())?.inspection ?? null;
    },
    inspectionForValue(value) {
      const state = store.getState();
      const token = stringifyValue(value);
      if (!token) return activeRecord(state)?.inspection ?? null;
      for (const record of state.records) {
        if (record.handle.handle === token) return record.inspection;
        const storedPath = localPaths.get(record.handle.handle);
        if (storedPath && storedPath === token) return record.inspection;
        if (record.handle.label && record.handle.label === token) return record.inspection;
      }
      return null;
    },
    recent() {
      return store.getState().records;
    },
    snapshotForTelemetry() {
      return resourceStateForTelemetry(store.getState());
    },
  };
  return controller;

  function assertOpen(): void {
    if (closed) throw new Error("resource controller is closed");
  }

  async function invokeInspect(path: string, operation: OperationSpec): Promise<PickResourceResult> {
    const state = store.getState();
    if (!state.appId) return fail("error", "no application is bound for resource inspection");
    if (operation.available === false) {
      return fail("unavailable", operation.unavailable_reason || `operation ${operation.id} is unavailable`);
    }
    if (operation.safety === "mutates_workspace") {
      return fail("error", `operation ${operation.id} mutates the workspace and is not used for inspection`);
    }

    const url = `/api/apps/${encodeURIComponent(state.appId)}/operations/${encodeURIComponent(operation.id)}`;
    let result: OperationResult;
    try {
      result = await transport.request<OperationResult>(url, {
        allow_side_effects: false,
        input: { path },
      });
    } catch (err) {
      telemetry?.mark("resource_inspect_failed", {
        operationId: operation.id,
        message: redactPathString(String(err)),
      });
      const reason = refusalMessage(err);
      if (refusedFolder(err) !== "") {
        return fail("inspect-failed", `${reason} Add it in Settings, restart the service and choose the file again.`);
      }
      return fail("inspect-failed", `The file could not be read. ${reason}`);
    }

    if (!result.ok) {
      const message =
        result.error?.message ||
        result.diagnostics.find((item) => item.severity === "error")?.message ||
        "resource inspection failed";
      telemetry?.mark("resource_inspect_failed", {
        operationId: operation.id,
        message: redactPathString(message),
      });
      return fail("inspect-failed", message);
    }

    const inspection = normalizeInspection(result.inspection, operation, path, result.output);
    const catalogs = catalogsFromResult(result);
    const record: ResourceRecord = {
      handle: inspection.resource,
      inspection,
      catalogs,
      operationId: operation.id,
      selectedAt: Date.now(),
      diagnostics: [
        ...(result.diagnostics ?? []),
        ...(inspection.diagnostics ?? []),
      ],
    };
    localPaths.set(record.handle.handle, path);
    store.dispatch({ type: "upsert-record", record, activate: true });
    telemetry?.mark("resource_inspected", {
      operationId: operation.id,
      handle: record.handle.handle,
      kind: record.handle.kind,
      label: record.handle.label,
      snapshot: controller.snapshotForTelemetry(),
    });
    return { ok: true, record, path, documentValue: path };
  }
}

export function providerHasResourceCapabilities(
  operations: readonly OperationSpec[] = [],
  capabilities: readonly CapabilitySpec[] = []
): boolean {
  if (inspectOperationsFrom(operations).length > 0) return true;
  return capabilities.some((capability) => capability.id.startsWith("resource."));
}

export function inspectOperationsFrom(
  operations: readonly OperationSpec[],
  kind?: string
): OperationSpec[] {
  return operations.filter((operation) => {
    if (!isInspectOperation(operation)) return false;
    return !kind || operationMatchesKind(operation, kind);
  });
}

export function isInspectOperation(operation: OperationSpec): boolean {
  if (operationFileFilters(operation) != null) return true;
  if (operationResourceKind(operation)) return true;
  const id = operation.id.toLowerCase();
  return id.startsWith("resource.") && id.includes(".inspect");
}

export function resolveReferenceValue(catalog: Catalog | null, current: unknown): ReferenceResolution {
  const entries = catalog?.entries ?? [];
  const currentToken = stringifyValue(current);
  if (!currentToken) {
    return {
      catalog,
      entries,
      current,
      stale: false,
      unavailable: false,
      reason: "",
    };
  }
  const match = entries.find((entry) => stringifyValue(entry.value) === currentToken);
  if (!match) {
    return {
      catalog,
      entries,
      current,
      stale: catalog != null,
      unavailable: false,
      reason:
        catalog != null
          ? "This value is no longer in the provider catalog."
          : "",
    };
  }
  if (match.available === false) {
    return {
      catalog,
      entries,
      current,
      stale: false,
      unavailable: true,
      reason: match.unavailable_reason || "This catalog entry is unavailable.",
    };
  }
  return { catalog, entries, current, stale: false, unavailable: false, reason: "" };
}

function prepareInspect(
  store: ResourceStore,
  options: InspectOptions
):
  | { ok: true; operation: OperationSpec; filters: FileFilterDescriptor[] }
  | { ok: false; reason: ResourceFailureReason; message: string } {
  const state = store.getState();
  const operations = inspectOperationsFrom(state.operations, options.kind);
  if (operations.length === 0) {
    return fail("no-resource-capability", "This application does not declare resource inspection capabilities.");
  }
  const operation = options.operationId
    ? operations.find((item) => item.id === options.operationId) ??
      state.operations.find((item) => item.id === options.operationId)
    : operations[0];
  if (!operation) {
    return fail("unavailable", `operation ${options.operationId} is not declared`);
  }
  if (operation.available === false) {
    return fail("unavailable", operation.unavailable_reason || `operation ${operation.id} is unavailable`);
  }
  const filters = resolveDialogFileFilters({
    operations: [operation],
    capabilities: state.capabilities,
    kind: options.kind ?? operationResourceKind(operation),
    extras: options.extraFilters,
  });
  const fallback =
    filters.length > 0
      ? filters
      : fileFiltersFromOperations(state.operations, options.kind).concat(
          fileFiltersFromCapabilities(state.capabilities, options.kind)
        );
  if (fallback.length === 0) {
    return fail("no-filters", "The provider declared a resource operation without usable file filters.");
  }
  return { ok: true, operation, filters: filters.length > 0 ? filters : fallback };
}

function fail(reason: ResourceFailureReason, message: string): { ok: false; reason: ResourceFailureReason; message: string } {
  return { ok: false, reason, message };
}

function catalogsFromResult(result: OperationResult): Catalog[] {
  const fromOutput = catalogsFromUnknown((result.output as { catalogs?: unknown } | null)?.catalogs);
  if (fromOutput.length > 0) return fromOutput;
  return catalogsFromUnknown((result.output as { catalog?: unknown } | null)?.catalog);
}

function catalogsFromUnknown(raw: unknown): Catalog[] {
  const items = Array.isArray(raw) ? raw : raw ? [raw] : [];
  const out: Catalog[] = [];
  for (const item of items) {
    const catalog = asCatalog(item);
    if (catalog) out.push(catalog);
  }
  return out;
}

function asCatalog(raw: unknown): Catalog | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const record = raw as Record<string, unknown>;
  if (typeof record.id !== "string" || !record.id.trim()) return null;
  if (typeof record.title !== "string" || !record.title.trim()) return null;
  if (typeof record.revision !== "string" || !record.revision.trim()) return null;
  const entries = Array.isArray(record.entries)
    ? record.entries.map(asCatalogEntry).filter((entry): entry is CatalogEntry => entry !== null)
    : [];
  return {
    id: record.id,
    title: record.title,
    revision: record.revision,
    description: typeof record.description === "string" ? record.description : "",
    parameter_schema: (record.parameter_schema as Catalog["parameter_schema"]) ?? null,
    entries,
  };
}

function asCatalogEntry(raw: unknown): CatalogEntry | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const record = raw as Record<string, unknown>;
  if (typeof record.label !== "string" || !record.label.trim()) return null;
  return {
    label: record.label,
    value: record.value,
    available: record.available === false ? false : true,
    description: typeof record.description === "string" ? record.description : "",
    unavailable_reason: typeof record.unavailable_reason === "string" ? record.unavailable_reason : "",
    evidence: Array.isArray(record.evidence) ? (record.evidence as CatalogEntry["evidence"]) : [],
  };
}

function normalizeInspection(
  inspection: ResourceInspection | null,
  operation: OperationSpec,
  path: string,
  output: unknown
): ResourceInspection {
  if (inspection && inspection.resource?.handle) {
    return {
      ...inspection,
      facts: inspection.facts ?? [],
      tables: inspection.tables ?? [],
      references: inspection.references ?? [],
      diagnostics: inspection.diagnostics ?? [],
      preview: inspection.preview ?? null,
      resource: {
        ...inspection.resource,
        label: resourceLabel(inspection.resource, path),
      },
    };
  }
  const resourceId =
    output && typeof output === "object" && typeof (output as { resource_id?: unknown }).resource_id === "string"
      ? String((output as { resource_id: string }).resource_id)
      : `inspected:${displayNameFromPath(path)}`;
  const handle: ResourceHandle = {
    handle: resourceId.startsWith("resource:") ? resourceId : `resource:${resourceId}`,
    kind: operationResourceKind(operation) || "file",
    label: displayNameFromPath(path),
    media_type: "",
    byte_length: null,
  };
  return {
    resource: handle,
    facts: [],
    tables: [],
    references: [],
    preview: null,
    diagnostics: [],
  };
}

function stringifyValue(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export function redactResourceEvent(data: unknown): unknown {
  return redactPathsDeep(data);
}
