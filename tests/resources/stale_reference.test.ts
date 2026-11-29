import { afterEach, describe, expect, it } from "vitest";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "../widgets/helpers.ts";
import {
  bindResourceController,
  createResourceController,
  _resetResourceControllerForTest,
} from "../../src/platform/resource_controller.ts";
import {
  catalog,
  meshInspectOperation,
  meshInspection,
  recordingTransport,
  successResult,
} from "./helpers.ts";

afterEach(() => {
  _resetResourceControllerForTest();
  document.body.replaceChildren();
});

describe("stale resource references", () => {
  it("keeps an existing value visible when a new inspection omits it", async () => {
    const first = meshInspection();
    const secondCatalogs = [
      catalog("mesh.node_sets", "Node sets", ["outlet", "wall"]),
      catalog("mesh.volume_tags", "Volume tags", [1, 2]),
    ];
    const second = {
      ...first,
      catalogs: secondCatalogs,
      inspection: {
        ...first.inspection,
        tables: [
          {
            title: "Node sets",
            columns: [{ key: "name", label: "Node set", unit: "" }],
            rows: [["outlet"], ["wall"]],
          },
        ],
      },
      output: { resource_id: "mesh-demo", catalogs: secondCatalogs },
    };
    let calls = 0;
    const transport = recordingTransport(() => {
      calls += 1;
      return calls === 1
        ? successResult("resource.mesh.inspect", first.inspection, first.output)
        : successResult("resource.mesh.inspect", second.inspection, second.output);
    });
    const controller = createResourceController({ transport, dialog: { open: async () => null } });
    bindResourceController(controller);
    controller.bindProvider({
      appId: "meshapp",
      operations: [meshInspectOperation()],
    });

    await controller.inspectPath("/tmp/a.inp");
    const host = mountHost();
    const patches: unknown[] = [];
    const handle = createWidgetRegistry().mount(
      host,
      widgetArgs({
        ref: ref("resource-reference", 1),
        value: "inlet",
        pointer: "/boundary/region",
        extras: { catalogId: "mesh.node_sets" },
        onPatch: (ops) => patches.push(...ops),
      })
    );

    const select = host.querySelector<HTMLSelectElement>("select")!;
    expect(select.value).toBe("inlet");
    expect(host.querySelector("[data-resource-stale]")).toBeNull();

    await controller.inspectPath("/tmp/b.inp");
    const refreshed = host.querySelector<HTMLSelectElement>("select")!;
    expect(refreshed.value).toBe("inlet");
    expect(refreshed.getAttribute("aria-invalid")).toBe("true");
    expect(host.querySelector("[data-resource-stale='true']")).not.toBeNull();
    expect(host.querySelector("[data-stale-reference]")?.textContent).toContain("inlet");
    expect(host.querySelector("[data-resource-stale-message]")?.textContent).toMatch(/no longer/i);
    expect(patches).toEqual([]);
    handle.destroy();
  });
});
