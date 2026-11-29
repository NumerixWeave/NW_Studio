import { afterEach, describe, expect, it } from "vitest";
import {
  containsAbsoluteFilesystemPath,
  isAbsoluteFilesystemPath,
  redactPathString,
  redactPathsDeep,
} from "../../src/platform/path_privacy.ts";
import {
  _resetResourceControllerForTest,
  createResourceController,
} from "../../src/platform/resource_controller.ts";
import { describeTelemetryTarget, sanitizeTelemetryValue } from "../../src/telemetry.ts";
import {
  meshInspectOperation,
  meshInspection,
  recordingTransport,
  successResult,
} from "./helpers.ts";

afterEach(() => {
  _resetResourceControllerForTest();
  document.body.replaceChildren();
});

describe("path privacy", () => {
  it("redacts absolute filesystem paths and leaves JSON pointers alone", () => {
    expect(isAbsoluteFilesystemPath("/Users/someone/secret/case.inp")).toBe(true); // publish-check: allow
    expect(isAbsoluteFilesystemPath("C:\\\\data\\\\volume.npy")).toBe(true);
    expect(isAbsoluteFilesystemPath("/mesh/path")).toBe(false);
    expect(isAbsoluteFilesystemPath("/boundary_conditions/0/region")).toBe(false);
    expect(redactPathString("/Users/someone/secret/case.inp")).toBe("[path]:case.inp"); // publish-check: allow
    expect(redactPathsDeep({ path: "/tmp/demo.inp", pointer: "/mesh/path" })).toEqual({
      path: "[path]:demo.inp",
      pointer: "/mesh/path",
    });
  });

  it("redacts absolute paths in telemetry values and control snapshots", () => {
    const sanitized = sanitizeTelemetryValue({
      sourcePath: "/Users/someone/secret/case.inp", // publish-check: allow
      pointer: "/mesh/path",
      nested: { file: "/data/volume.npy" },
    });
    expect(JSON.stringify(sanitized)).not.toContain("/Users/someone/secret"); // publish-check: allow
    expect(JSON.stringify(sanitized)).not.toContain("/data/volume.npy");
    expect(sanitized).toEqual({
      sourcePath: "[path]:case.inp",
      pointer: "/mesh/path",
      nested: { file: "[path]:volume.npy" },
    });

    const input = document.createElement("input");
    input.setAttribute("data-path", "mesh.path");
    input.value = "/Users/someone/secret/case.inp"; // publish-check: allow
    document.body.appendChild(input);
    expect(describeTelemetryTarget(input)?.value).toBe("[path]:case.inp");
  });

  it("keeps absolute paths out of resource telemetry snapshots", async () => {
    const mesh = meshInspection();
    const marks: unknown[] = [];
    const controller = createResourceController({
      transport: recordingTransport(() =>
        successResult("resource.mesh.inspect", mesh.inspection, mesh.output)
      ),
      dialog: { open: async () => "/Users/someone/secret/case.inp" }, // publish-check: allow
      telemetry: {
        mark(_name, data) {
          marks.push(data);
        },
      },
    });
    controller.bindProvider({
      appId: "meshapp",
      operations: [meshInspectOperation()],
    });
    const result = await controller.pickAndInspect();
    expect(result.ok).toBe(true);
    const snapshot = controller.snapshotForTelemetry();
    expect(containsAbsoluteFilesystemPath(snapshot)).toBe(false);
    expect(JSON.stringify(snapshot)).not.toContain("/Users/someone/secret"); // publish-check: allow
    expect(JSON.stringify(marks)).not.toContain("/Users/someone/secret"); // publish-check: allow
  });
});
