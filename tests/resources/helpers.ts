import type {
  CapabilitySpec,
  Catalog,
  CatalogEntry,
  Diagnostic,
  OperationResult,
  OperationSpec,
  ResourceHandle,
  ResourceInspection,
} from "../../src/platform/api.generated.ts";
import type { ResourceDialog, ResourceTransport } from "../../src/platform/resource_controller.ts";

export function capability(id: string, extras: Partial<CapabilitySpec> = {}): CapabilitySpec {
  return {
    available: true,
    contract_version: { major: 1, minor: 0, patch: 0 },
    id,
    input_schema: null,
    maturity: "stable",
    output_schema: null,
    title: id,
    unavailable_reason: "",
    ...extras,
  };
}

export function operation(
  id: string,
  extras: Record<string, unknown> = {}
): OperationSpec {
  return {
    available: true,
    description: "",
    id,
    input_schema: null,
    output_schema: null,
    requires_capability: "operation.invoke",
    safety: "read_only",
    title: extras.title as string ?? id,
    unavailable_reason: "",
    ...extras,
  } as OperationSpec;
}

export function meshInspectOperation(): OperationSpec {
  return operation("resource.mesh.inspect", {
    title: "Inspect finite-element mesh",
    resource_kind: "mesh",
    file_filters: [
      {
        label: "Finite-element mesh",
        extensions: [".inp", ".msh", ".vtu"],
        media_types: ["application/vnd.abaqus", "application/vnd.gmsh", "model/vnd.vtu"],
      },
    ],
  });
}

export function voxelInspectOperation(): OperationSpec {
  return operation("resource.voxel.inspect", {
    title: "Inspect voxel volume",
    resource_kind: "voxel_grid",
    file_filters: [
      {
        label: "Voxel volume",
        extensions: [".npy", ".h5", ".tif"],
        media_types: ["application/octet-stream", "image/tiff"],
      },
    ],
  });
}

export function handle(kind: string, id: string, label: string): ResourceHandle {
  return {
    byte_length: null,
    handle: `resource:${id}`,
    kind,
    label,
    media_type: "",
  };
}

export function warning(message: string): Diagnostic {
  return {
    code: "resource.warning",
    details: {},
    fixes: [],
    message,
    normalized_pointer: null,
    pointer: "",
    severity: "warning",
    source: "provider",
    span: null,
  };
}

export function catalog(id: string, title: string, values: unknown[]): Catalog {
  const entries: CatalogEntry[] = values.map((value) => ({
    available: true,
    description: "",
    evidence: [],
    label: String(value),
    unavailable_reason: "",
    value,
  }));
  return {
    id,
    title,
    revision: `rev-${id}`,
    description: title,
    parameter_schema: null,
    entries,
  };
}

export function meshInspection(path = "/tmp/demo.inp"): {
  inspection: ResourceInspection;
  catalogs: Catalog[];
  output: { resource_id: string; catalogs: Catalog[] };
} {
  const resource = handle("mesh", "mesh-demo", "demo.inp");
  const catalogs = [
    catalog("mesh.node_sets", "Node sets", ["inlet", "outlet"]),
    catalog("mesh.volume_tags", "Volume tags", [1, 2]),
  ];
  const inspection: ResourceInspection = {
    resource,
    facts: [
      { label: "Element type", value: "hex8", unit: "", pointer: "" },
      { label: "Volume tag count", value: 2, unit: "", pointer: "" },
    ],
    tables: [
      {
        title: "Node sets",
        columns: [{ key: "name", label: "Node set", unit: "" }],
        rows: [["inlet"], ["outlet"]],
      },
    ],
    references: [
      {
        title: "Node sets",
        handle: { ...handle("catalog", "mesh.node_sets", "Node sets") },
        pointer: "",
        note: "Revision rev-mesh.node_sets",
      },
    ],
    preview: {
      kind: "summary",
      handle: resource,
      note: "generic mesh summary",
    },
    diagnostics: [warning("skewed hex elements")],
  };
  void path;
  return { inspection, catalogs, output: { resource_id: "mesh-demo", catalogs } };
}

export function voxelInspection(path = "/data/volume.npy"): {
  inspection: ResourceInspection;
  catalogs: Catalog[];
  output: { resource_id: string; catalogs: Catalog[] };
} {
  const resource = handle("voxel_grid", "voxel-demo", "volume.npy");
  const catalogs = [catalog("voxel.components", "Components", ["density", "temperature"])];
  const inspection: ResourceInspection = {
    resource,
    facts: [
      { label: "Shape", value: "64 x 64 x 32", unit: "", pointer: "" },
      { label: "Spacing", value: 1.5e-6, unit: "m", pointer: "" },
    ],
    tables: [
      {
        title: "Axes",
        columns: [
          { key: "axis", label: "Axis", unit: "" },
          { key: "size", label: "Size", unit: "" },
        ],
        rows: [
          ["x", 64],
          ["y", 64],
          ["z", 32],
        ],
      },
    ],
    references: [],
    preview: {
      kind: "thumbnail",
      handle: resource,
      note: "mid-plane slice handle",
    },
    diagnostics: [warning("uneven voxel spacing")],
  };
  void path;
  return { inspection, catalogs, output: { resource_id: "voxel-demo", catalogs } };
}

export function successResult(
  operationId: string,
  inspection: ResourceInspection,
  output: unknown
): OperationResult {
  return {
    diagnostics: inspection.diagnostics ?? [],
    error: null,
    inspection,
    ok: true,
    operation_id: operationId,
    output,
  };
}

export function recordingTransport(
  handler: (path: string, body: unknown) => OperationResult
): ResourceTransport & { calls: Array<{ path: string; body: unknown }> } {
  const calls: Array<{ path: string; body: unknown }> = [];
  return {
    calls,
    async request<T>(path: string, body?: unknown): Promise<T> {
      calls.push({ path, body });
      return handler(path, body) as T;
    },
  };
}

export function scriptedDialog(paths: Array<string | null>): ResourceDialog & { filters: unknown[] } {
  const filters: unknown[] = [];
  return {
    filters,
    async open(next) {
      filters.push(next);
      if (paths.length === 0) return null;
      return paths.shift() ?? null;
    },
  };
}
