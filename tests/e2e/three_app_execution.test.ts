import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { createRunController, type RunTransport } from "../../src/platform/run_client.ts";
import {
  _resetRunControllerForTest,
  getRunController,
} from "../../src/platform/run_store.ts";
import type {
  DocumentEnvelopeInput,
  RunEvent,
  RunStatus,
} from "../../src/platform/api.generated.ts";
import {
  capability,
  responseFrom,
  runEvent,
  runStatus,
  sse,
  streamFrom,
  version,
} from "../runs/helpers.ts";

const APPS = ["tifem", "tifft", "tipf"] as const;

class ThreeAppTransport implements RunTransport {
  readonly starts: string[] = [];
  readonly resolutions: string[] = [];
  private activeRun = "";
  private activeApp = "";

  async request<T>(path: string, body?: unknown): Promise<T> {
    if (path === "/api/runs") {
      const appId = (body as { app_id: string }).app_id;
      this.starts.push(appId);
      this.activeApp = appId;
      this.activeRun = `run-${appId}`;
      return runStatus({ run_id: this.activeRun }) as T;
    }
    if (path === "/api/runs/artifacts/resolve") {
      const handle = (body as { handle: string }).handle;
      this.resolutions.push(handle);
      return {
        path: `/private/tmp/nw-capabilities-runs/${this.activeRun}/results/${this.activeApp}.dat`,
      } as T;
    }
    throw new Error(`unexpected request ${path}`);
  }

  async stream(): Promise<Response> {
    const event = (over: Partial<RunEvent>): RunEvent => runEvent({ run_id: this.activeRun, ...over });
    const artifact = event({
      kind: "artifact",
      sequence: 2,
      artifact: {
        name: "results",
        declared: true,
        handle: {
          handle: `artifact:${this.activeRun}/results/${this.activeApp}.dat`,
          kind: "file",
          label: "results",
          media_type: "application/octet-stream",
          byte_length: 8,
        },
      },
    });
    return responseFrom(streamFrom([
      sse(event({ kind: "started", sequence: 0 })),
      sse(event({
        kind: "progress",
        sequence: 1,
        progress: { fraction: 1, stage: "finished", message: "", step: 1, total_steps: 1 },
      })),
      sse(artifact),
      sse(event({ kind: "completed", sequence: 3, exit_code: 0 })),
    ]));
  }
}

function document(appId: string): DocumentEnvelopeInput {
  return {
    app_id: appId,
    authored: { name: `${appId}-golden` },
    schema_id: `https://numerixweave.invalid/${appId}/case`,
    schema_version: version(),
    provider_revision: `${appId}-provider-r1`,
  };
}

afterEach(async () => {
  await getRunController()?.shutdown();
  _resetRunControllerForTest();
});

describe("packaged three-app generic run pane", () => {
  it("runs and opens artifacts for all installed apps without changing endpoints", async () => {
    const transport = new ThreeAppTransport();
    const opened: string[] = [];
    const controller = createRunController({
      transport,
      opener: {
        resolveContainedPath: async () => {
          throw new Error("service-issued artifacts do not use caller roots");
        },
        openPath: async (path) => {
          opened.push(path);
        },
      },
      reconnectDelayMs: 0,
    });

    for (const appId of APPS) {
      const result = await controller.start({
        documentAppId: appId,
        document: document(appId),
        evaluation: { valid: true },
        capabilities: [capability("run.execute")],
      });
      expect(result).toEqual({ ok: true, runId: `run-${appId}` });
      expect(controller.store.getState()).toMatchObject({
        phase: "completed",
        terminalKind: "completed",
        exitCode: 0,
      });
      const [artifact] = controller.store.getState().artifacts;
      expect(artifact?.localPath).toBeNull();
      await expect(controller.openArtifact(artifact!)).resolves.toEqual({
        ok: true,
        path: `/private/tmp/nw-capabilities-runs/run-${appId}/results/${appId}.dat`,
      });
    }

    expect(transport.starts).toEqual(APPS);
    expect(transport.resolutions).toEqual(APPS.map(
      (appId) => `artifact:run-${appId}/results/${appId}.dat`
    ));
    expect(opened).toHaveLength(3);
  });
});
