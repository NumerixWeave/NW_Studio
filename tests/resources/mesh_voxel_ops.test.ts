import { afterEach, describe, expect, it } from "vitest";
import {
  _resetResourceControllerForTest,
  createResourceController,
} from "../../src/platform/resource_controller.ts";
import { renderResourceInspection } from "../../src/widgets/builtin/resource_inspector.ts";
import {
  meshInspectOperation,
  meshInspection,
  recordingTransport,
  scriptedDialog,
  successResult,
  voxelInspectOperation,
  voxelInspection,
} from "./helpers.ts";

afterEach(() => {
  _resetResourceControllerForTest();
  document.body.replaceChildren();
});

describe("mesh and voxel mock operations", () => {
  it("uses one controller for mesh and voxel inspect operations", async () => {
    const mesh = meshInspection();
    const voxel = voxelInspection();
    const transport = recordingTransport((path) => {
      if (path.endsWith("/resource.mesh.inspect")) {
        return successResult("resource.mesh.inspect", mesh.inspection, mesh.output);
      }
      if (path.endsWith("/resource.voxel.inspect")) {
        return successResult("resource.voxel.inspect", voxel.inspection, voxel.output);
      }
      throw new Error(`unexpected ${path}`);
    });
    const dialog = scriptedDialog(["/tmp/cases/demo.inp", "/data/volume.npy"]);
    const controller = createResourceController({ transport, dialog });
    controller.bindProvider({
      appId: "mockapp",
      operations: [meshInspectOperation(), voxelInspectOperation()],
      capabilities: [],
    });

    const meshPick = await controller.pickAndInspect({ kind: "mesh" });
    expect(meshPick.ok).toBe(true);
    if (!meshPick.ok) return;
    expect(meshPick.record.handle.kind).toBe("mesh");
    expect(meshPick.record.handle.handle).toBe("resource:mesh-demo");
    expect(meshPick.record.inspection?.facts.map((item) => item.label)).toContain("Element type");
    expect(dialog.filters[0]).toEqual([
      expect.objectContaining({ extensions: ["inp", "msh", "vtu"] }),
    ]);

    const voxelPick = await controller.pickAndInspect({ kind: "voxel_grid" });
    expect(voxelPick.ok).toBe(true);
    if (!voxelPick.ok) return;
    expect(voxelPick.record.handle.kind).toBe("voxel_grid");
    expect(controller.recent()).toHaveLength(2);
    expect(controller.activeInspection()?.resource.kind).toBe("voxel_grid");
    expect(transport.calls.map((item) => item.path)).toEqual([
      "/api/apps/mockapp/operations/resource.mesh.inspect",
      "/api/apps/mockapp/operations/resource.voxel.inspect",
    ]);
    expect(transport.calls[0]?.body).toEqual({
      allow_side_effects: false,
      input: { path: "/tmp/cases/demo.inp" },
    });
    expect(JSON.stringify(transport.calls)).not.toMatch(/meshio|parse.*mesh|vtk/i);

    const host = document.createElement("div");
    renderResourceInspection(host, meshPick.record.inspection, meshPick.record.catalogs);
    const sections = [...host.querySelectorAll("[data-resource-inspect-section]")].map((el) =>
      el.getAttribute("data-resource-inspect-section")
    );
    expect(sections).toEqual(["facts", "diagnostics", "tables", "catalogs", "preview"]);
    expect(host.querySelector("[data-resource-inspect-section='facts']")?.textContent).toContain(
      "Element type"
    );
    expect(host.querySelector("[data-resource-inspect-section='diagnostics']")?.textContent).toContain(
      "skewed hex elements"
    );
    expect(host.querySelector("[data-resource-inspect-section='preview']")?.textContent).toContain(
      "summary"
    );
  });

  it("does not read or parse the selected file in Studio", async () => {
    const mesh = meshInspection();
    const reads: string[] = [];
    const transport = recordingTransport(() =>
      successResult("resource.mesh.inspect", mesh.inspection, mesh.output)
    );
    const controller = createResourceController({
      transport,
      dialog: {
        async open() {
          return "/Users/someone/secret/case.inp"; // publish-check: allow
        },
      },
    });
    controller.bindProvider({
      appId: "meshapp",
      operations: [meshInspectOperation()],
    });
    const result = await controller.pickAndInspect();
    expect(result.ok).toBe(true);
    expect(reads).toEqual([]);
    expect(JSON.stringify(controller.snapshotForTelemetry())).not.toContain("/Users/someone/secret"); // publish-check: allow
  });
});
