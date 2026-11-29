import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import {
  isOpaqueResourceHandle,
  localPathFromArtifact,
  resolveContainedLocalPath,
} from "../../src/platform/run_artifacts.ts";
import { createRunController } from "../../src/platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
} from "../../src/platform/run_store.ts";
import type { RunArtifact } from "../../src/platform/api.generated.ts";

const ROOT = "/tmp/run-1";

function artifact(handle: string, kind = "file"): RunArtifact {
  return {
    name: "results",
    declared: true,
    handle: { handle, kind, label: "results", media_type: "text/plain", byte_length: 12 },
  };
}

describe("artifact containment", () => {
  it("accepts nested paths inside a service-approved root", () => {
    expect(resolveContainedLocalPath("/tmp/run-1/results/out.vtu", [ROOT])).toBe(
      "/tmp/run-1/results/out.vtu"
    );
    expect(resolveContainedLocalPath("results/out.vtu", [ROOT])).toBe("/tmp/run-1/results/out.vtu");
  });

  it("rejects traversal, absolute escapes, and NUL", () => {
    expect(resolveContainedLocalPath("/tmp/run-1/../secret", [ROOT])).toBeNull();
    expect(resolveContainedLocalPath("/etc/passwd", [ROOT])).toBeNull();
    expect(resolveContainedLocalPath("..\\..\\secret", [ROOT])).toBeNull();
    expect(resolveContainedLocalPath("/tmp/run-1/out\0.vtu", [ROOT])).toBeNull();
    expect(resolveContainedLocalPath("/tmp/run-1/out.vtu", [])).toBeNull();
  });

  it("does not treat opaque resource handles as filesystem paths", () => {
    expect(isOpaqueResourceHandle("artifact:run-1/results/out.vtu")).toBe(true);
    expect(localPathFromArtifact(artifact("artifact:run-1/results/out.vtu"), [ROOT])).toBeNull();
    expect(localPathFromArtifact(artifact("/tmp/run-1/out.vtu"), [ROOT])).toBe("/tmp/run-1/out.vtu");
  });

  it("refuses to open an uncontained or opaque artifact", async () => {
    const opened: string[] = [];
    const controller = createRunController({
      opener: {
        resolveContainedPath: async (path) => path,
        openPath: async (path) => {
          opened.push(path);
        },
      },
      transport: {
        request: async () => {
          throw new Error("unused");
        },
        stream: async () => {
          throw new Error("unused");
        },
      },
    });
    controller.store.replace({
      ...controller.store.getState(),
      artifactRoots: [ROOT],
    });
    const opaque = await controller.openArtifact({
      name: "results",
      declared: true,
      handle: artifact("artifact:run-1/out.vtu").handle,
      localPath: null,
    });
    expect(opaque.ok).toBe(false);
    const escaped = await controller.openArtifact({
      name: "secret",
      declared: true,
      handle: artifact("/etc/passwd").handle,
      localPath: "/etc/passwd",
    });
    expect(escaped.ok).toBe(false);
    const ok = await controller.openArtifact({
      name: "results",
      declared: true,
      handle: artifact("/tmp/run-1/out.vtu").handle,
      localPath: "/tmp/run-1/out.vtu",
    });
    expect(ok).toEqual({ ok: true, path: "/tmp/run-1/out.vtu" });
    expect(opened).toEqual(["/tmp/run-1/out.vtu"]);
    await getRunController()?.shutdown();
    _resetRunControllerForTest();
  });

  it("resolves a service-issued opaque artifact immediately before native open", async () => {
    const opened: string[] = [];
    const requests: Array<{ path: string; body: unknown }> = [];
    const controller = createRunController({
      opener: {
        resolveContainedPath: async () => {
          throw new Error("service-issued handles must not use caller-provided roots");
        },
        openPath: async (path) => {
          opened.push(path);
        },
      },
      transport: {
        request: async <T>(path: string, body?: unknown) => {
          requests.push({ path, body });
          return { path: "/private/tmp/nw-capabilities-runs/run-1/results/out.vtu" } as T;
        },
        stream: async () => {
          throw new Error("unused");
        },
      },
    });
    const opaque = {
      name: "results",
      declared: true,
      handle: artifact("artifact:run-1/results/out.vtu").handle,
      localPath: null,
    };

    await expect(controller.openArtifact(opaque)).resolves.toEqual({
      ok: true,
      path: "/private/tmp/nw-capabilities-runs/run-1/results/out.vtu",
    });
    expect(requests).toEqual([{
      path: "/api/runs/artifacts/resolve",
      body: { handle: "artifact:run-1/results/out.vtu" },
    }]);
    expect(opened).toEqual(["/private/tmp/nw-capabilities-runs/run-1/results/out.vtu"]);
    await getRunController()?.shutdown();
    _resetRunControllerForTest();
  });
});
