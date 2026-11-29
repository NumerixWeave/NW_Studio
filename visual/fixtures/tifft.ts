/** TiFFT-shaped protocol fixture for generic Studio scenario and visual consumers. */

const V1 = { major: 1, minor: 0, patch: 0 };

export const TIFFT_YAML = `version: "1.0"
name: sim03_linear_elasticity_homogenization
grid:
  dims: [31, 31, 31]
microstructure:
  type: voxel_file
  params:
    type: voxel_file
    path: ./microstructure.npz
loading:
  control: strain
materials: []
solver: {}
`;

export const tifftFixture = {
  appId: "tifft",
  schemaId: "https://numerixweave.invalid/schemas/tifft/sim-config",
  authored: {
    version: "1.0",
    name: "sim03_linear_elasticity_homogenization",
    grid: { dims: [31, 31, 31] },
    microstructure: { type: "voxel_file", params: { type: "voxel_file", path: "./microstructure.npz" } },
    loading: { control: "strain" },
    materials: [],
    solver: {},
  },
  manifest: {
    app_id: "tifft",
    title: "TiFFT FFT-Galerkin micromechanics",
    description: "Fixture served through generic capability contracts.",
    versions: {
      protocol: V1,
      provider: V1,
      document_schema: V1,
      authoring_profile: V1,
      run_event: V1,
      widget: V1,
    },
    provider: {
      provider_id: "tifft-capability-provider",
      distribution: "tifft",
      distribution_version: "0.1.0",
      entry_point_group: "numerixweave.capability_providers",
      provider_api_version: V1,
      revision: "tifft-capability-provider-0.1.0",
    },
    document_formats: ["yaml"],
    document_schemas: [
      {
        schema_id: "https://numerixweave.invalid/schemas/tifft/sim-config",
        version: V1,
        revision: "sha256:tifft-fixture",
      },
    ],
    capabilities: [
      "document.recognize",
      "document.parse",
      "document.evaluate",
      "document.render",
      "authoring.profile",
      "catalog.list",
      "operation.invoke",
      "run.execute",
    ].map((id) => ({ id, title: id, contract_version: V1, maturity: "stable", available: true })),
  },
  schema: {
    schema_id: "https://numerixweave.invalid/schemas/tifft/sim-config",
    version: V1,
    revision: "sha256:tifft-fixture",
    dialect: "https://json-schema.org/draft/2020-12/schema",
    root: {
      type: "object",
      properties: {
        name: { type: "string" },
        grid: { type: "object", properties: { dims: { type: "array" } } },
        microstructure: { type: "object" },
        loading: { type: "object" },
      },
    },
  },
  profile: {
    app_id: "tifft",
    profile_version: V1,
    widget_vocabulary_version: V1,
    document_schema: {
      schema_id: "https://numerixweave.invalid/schemas/tifft/sim-config",
      version: V1,
      revision: "sha256:tifft-fixture",
    },
    views: [
      {
        id: "tifft-guided",
        title: "TiFFT guided configuration",
        pages: [
          {
            id: "grid",
            title: "Grid",
            actions: [],
            blocks: [
              {
                id: "grid-fields",
                kind: "field-group",
                title: "Grid",
                exposure: "essential",
                fields: [{ pointer: "/grid/dims", label: "Dimensions", exposure: "essential" }],
                completion: [],
              },
            ],
          },
        ],
      },
    ],
  },
  operation: {
    id: "resource.voxel.inspect",
    title: "Inspect TiFFT voxel archive",
    safety: "read_only",
    resource_kind: "voxel_grid",
    requires_capability: "operation.invoke",
    file_filters: [{ label: "TiFFT voxel archive", extensions: ["npz"], media_types: ["application/x-npz"] }],
  },
} as const;
