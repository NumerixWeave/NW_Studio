import { afterEach, describe, expect, it } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { applyWidgetPatches } from "../../src/authoring/authoring_runtime.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

const OPTICS_SCHEMA = {
  type: "object",
  properties: {
    wavelength: { type: "array", items: { type: "number" }, minItems: 3, maxItems: 3 },
    polarizer: {
      type: "object",
      additionalProperties: { type: "string" },
    },
    routing: { type: "object", additionalProperties: { type: "string" } },
    stages: {
      type: "array",
      items: {
        type: "object",
        properties: { name: { type: "string" }, gain: { type: "number" } },
      },
    },
    source: { type: "string" },
    jones: { type: "array", items: { type: "array", items: { type: "number" } } },
    run: { type: "object" },
  },
} as const;

describe("cross-app widget fixtures", () => {
  it("renders non-FEM optics data through the same built-in widgets", () => {
    const store = createDocumentStore();
    store.dispatch({
      type: "replace",
      document: {
        ...store.getState(),
        authored: {
          wavelength: [1, 0, 0],
          polarizer: { s: "horizontal", p: "vertical" },
          routing: { input: "fiber-a", output: "sensor-1" },
          stages: [{ name: "preamp", gain: 2 }],
          source: "laser-a",
          jones: [
            [1, 0],
            [0, 1],
          ],
          run: { status: "idle" },
        },
      },
    });
    const registry = createWidgetRegistry();
    const host = mountHost();
    const handles = [
      registry.mount(
        host,
        widgetArgs({
          ref: ref("vector", 1),
          schema: OPTICS_SCHEMA.properties.wavelength,
          value: (store.getState().authored as { wavelength: number[] }).wavelength,
          pointer: "/wavelength",
          extras: { labels: ["Ex", "Ey", "Ez"] },
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("key-value-table", 1),
          schema: OPTICS_SCHEMA.properties.polarizer,
          value: (store.getState().authored as { polarizer: Record<string, string> }).polarizer,
          pointer: "/polarizer",
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("assignment-matrix", 1),
          schema: OPTICS_SCHEMA.properties.routing,
          value: (store.getState().authored as { routing: Record<string, string> }).routing,
          pointer: "/routing",
          extras: { rows: ["input", "output"], columns: ["fiber-a", "fiber-b", "sensor-1"] },
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("collection-card", 1),
          schema: OPTICS_SCHEMA.properties.stages,
          value: (store.getState().authored as { stages: unknown[] }).stages,
          pointer: "/stages",
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("resource-reference", 1),
          schema: OPTICS_SCHEMA.properties.source,
          value: "laser-a",
          pointer: "/source",
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("tensor", 1),
          schema: OPTICS_SCHEMA.properties.jones,
          value: (store.getState().authored as { jones: number[][] }).jones,
          pointer: "/jones",
          extras: { rows: 2, columns: 2 },
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("run-panel", 1),
          schema: OPTICS_SCHEMA.properties.run,
          value: { status: "idle" },
          pointer: "/run",
          onPatch: (ops) => applyWidgetPatches(store, ops),
        })
      ),
    ];

    expect(host.querySelector("[data-widget-id='vector@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='key-value-table@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='assignment-matrix@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='collection-card@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='resource-reference@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='tensor@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-id='run-panel@1']")).not.toBeNull();

    const x = host.querySelector<HTMLInputElement>("[data-pointer='/wavelength/0']")!;
    x.value = "2";
    x.dispatchEvent(new Event("change"));
    expect((store.getState().authored as { wavelength: number[] }).wavelength[0]).toBe(2);

    host.querySelector<HTMLButtonElement>("[data-run-action='run']")!.click();
    expect((store.getState().authored as { run: { action: string } }).run.action).toBe("run");

    for (const handle of handles) handle.destroy();
  });

  it("mounts resource-picker with the current handle value", () => {
    const registry = createWidgetRegistry();
    expect(registry.has("resource-picker@1")).toBe(true);
    const host = mountHost();
    const handle = registry.mount(
      host,
      widgetArgs({
        ref: ref("resource-picker", 1),
        schema: { type: "string" },
        value: "voxel://vol-1",
        pointer: "/volume",
      })
    );
    expect(host.querySelector("[data-widget='resource-picker']")).not.toBeNull();
    expect(host.querySelector<HTMLInputElement>("[data-pointer='/volume']")?.value).toBe("voxel://vol-1");
    handle.destroy();
  });

  it("uses resource-scoped catalogs with collection-column assignments without app-specific code", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    const catalogs = [
      {
        id: "mesh.example.volume_tags",
        entries: [
          { label: "Body", value: 1 },
          { label: "Clamp", value: 2 },
        ],
      },
      {
        id: "mesh.example.node_sets",
        entries: [{ label: "Fixed edge", value: "fixed-edge" }],
      },
    ] as const;
    let matrixPatch: unknown;
    let referencePatch: unknown;
    const matrix = registry.mount(
      host,
      widgetArgs({
        ref: ref("assignment-matrix", 1),
        schema: { type: "array" },
        value: [
          { id: "steel", regions: [1] },
          { id: "alloy", regions: [] },
        ],
        pointer: "/materials",
        catalogs,
        extras: {
          assignmentMode: "collection-columns",
          assignmentField: "regions",
          columnIdField: "id",
          rowCatalogMatch: "volume_tags",
          rowValueType: "number",
          multi: false,
        },
        onPatch: (ops) => {
          matrixPatch = ops;
        },
      })
    );
    const reference = registry.mount(
      host,
      widgetArgs({
        ref: ref("resource-reference", 1),
        schema: { type: "string" },
        value: "",
        pointer: "/boundary_conditions/0/region",
        catalogs,
        extras: { catalogMatch: "node_sets" },
        onPatch: (ops) => {
          referencePatch = ops;
        },
      })
    );

    const assignment = host.querySelector<HTMLSelectElement>("[data-matrix-row='1'] select")!;
    expect(assignment).not.toBeNull();
    expect(assignment.value).toBe("steel");
    assignment.value = "alloy";
    assignment.dispatchEvent(new Event("change"));
    expect(matrixPatch).toEqual([
      {
        op: "replace",
        path: "/materials",
        value: [
          { id: "steel", regions: [] },
          { id: "alloy", regions: [1] },
        ],
      },
    ]);

    const nodeSet = host.querySelector<HTMLSelectElement>("[data-pointer='/boundary_conditions/0/region']")!;
    expect(nodeSet).not.toBeNull();
    expect(nodeSet.options).toHaveLength(2);
    nodeSet.value = "fixed-edge";
    nodeSet.dispatchEvent(new Event("change", { bubbles: true }));
    expect(referencePatch).toEqual([
      { op: "replace", path: "/boundary_conditions/0/region", value: "fixed-edge" },
    ]);

    matrix.destroy();
    reference.destroy();
  });

  it("mounts provider-declared nested controls for every generic collection item", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    let patch: unknown;
    const collection = registry.mount(
      host,
      widgetArgs({
        ref: ref("collection-card", 1),
        schema: {
          type: "array",
          items: {
            type: "object",
            properties: { field: { type: "string" }, region: { type: "string" } },
          },
        },
        value: [
          { field: "u", region: "edge-a" },
          { field: "v", region: "edge-b" },
        ],
        pointer: "/boundary_conditions/dirichlet",
        catalogs: [
          {
            id: "mesh.example.node_sets",
            entries: [
              { label: "Fixed edge", value: "fixed-edge" },
              { label: "Loaded edge", value: "loaded-edge" },
            ],
          },
        ],
        widgets: registry,
        extras: {
          itemLabel: "Condition",
          itemLabelField: "field",
          itemWidgets: [
            {
              pointer: "region",
              name: "resource-reference",
              major: 1,
              catalogMatch: "node_sets",
              label: "Node set",
            },
          ],
        },
        onPatch: (ops) => {
          patch = ops;
        },
      })
    );

    expect([...host.querySelectorAll("[data-resource-reference] select")]).toHaveLength(2);
    expect(host.querySelector("h4")?.textContent).toBe("u");
    expect(host.querySelector("[data-pointer='/region']")).toBeNull();
    const first = host.querySelectorAll<HTMLSelectElement>("[data-resource-reference] select")[0]!;
    expect(first.getAttribute("data-pointer")).toBe("/boundary_conditions/dirichlet/0/region");
    first.value = "fixed-edge";
    first.dispatchEvent(new Event("change", { bubbles: true }));
    expect(patch).toEqual([
      {
        op: "replace",
        path: "/boundary_conditions/dirichlet",
        value: [
          { field: "u", region: "fixed-edge" },
          { field: "v", region: "edge-b" },
        ],
      },
    ]);

    collection.destroy();
  });

  it("keeps nested collection control ids and pointers unique across parent collections", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    const args = (pointer: string) =>
      widgetArgs({
        ref: ref("collection-card", 1),
        schema: { type: "array", items: { type: "object", properties: { region: { type: "string" } } } },
        value: [{ region: "edge-a" }],
        pointer,
        catalogs: [{ id: "mesh.example.node_sets", entries: [{ label: "Edge", value: "edge-a" }] }],
        widgets: registry,
        extras: {
          itemWidgets: [
            { pointer: "region", name: "resource-reference", major: 1, catalogMatch: "node_sets" },
          ],
        },
      });
    const dirichlet = registry.mount(host, args("/boundary_conditions/dirichlet"));
    const loads = registry.mount(host, args("/boundary_conditions/loads"));
    const controls = [...host.querySelectorAll<HTMLSelectElement>("[data-resource-reference] select")];
    expect(controls.map((control) => control.id)).toEqual([
      "nw-widget-boundary_conditions-dirichlet-0-region-resource",
      "nw-widget-boundary_conditions-loads-0-region-resource",
    ]);
    expect(controls.map((control) => control.getAttribute("data-pointer"))).toEqual([
      "/boundary_conditions/dirichlet/0/region",
      "/boundary_conditions/loads/0/region",
    ]);
    dirichlet.destroy();
    loads.destroy();
  });

  it("toggles collection-card feature fields from extras", () => {
    const store = createDocumentStore();
    store.dispatch({
      type: "replace",
      document: {
        ...store.getState(),
        authored: { stages: [{ name: "preamp", Elastic: { E: 1 } }] },
      },
    });
    const host = mountHost();
    const handle = createWidgetRegistry().mount(
      host,
      widgetArgs({
        ref: ref("collection-card", 1),
        schema: OPTICS_SCHEMA.properties.stages,
        value: (store.getState().authored as { stages: unknown[] }).stages,
        pointer: "/stages",
        extras: { itemLabelField: "name", featureFields: ["Elastic", "Plastic"] },
        onPatch: (ops) => applyWidgetPatches(store, ops),
      })
    );
    const elastic = host.querySelector("[data-feature-field='Elastic']");
    expect(elastic).not.toBeNull();
    expect(elastic?.getAttribute("data-feature-state")).toBe("present");
    host.querySelector<HTMLButtonElement>("[data-feature-field='Plastic']")!.click();
    expect(
      (store.getState().authored as { stages: Array<Record<string, unknown>> }).stages[0]?.Plastic
    ).toEqual({});
    handle.destroy();
  });
});
