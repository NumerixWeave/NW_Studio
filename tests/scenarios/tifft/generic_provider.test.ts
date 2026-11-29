import { describe, expect, it } from "vitest";
import { tifftFixture, TIFFT_YAML } from "../../../visual/fixtures/tifft.ts";
import { loadGenericClientArtifact } from "../gate_artifact.ts";

const V1 = { major: 1, minor: 0, patch: 0 };

describe("TiFFT-shaped provider through the generic built Studio boundary", () => {
  it("discovers, guides, saves/reopens, inspects, runs, cancels, and recovers after restart", async () => {
    const client = await loadGenericClientArtifact();
    let service = fakeTifftSidecar();
    const io = memoryIo(TIFFT_YAML);

    const catalog = client.catalogFromAppsPayload(await service.transport.request("/api/apps"));
    expect(catalog.apps.map((app: { appId: string }) => app.appId)).toContain("tifft");
    const session = client.createAppSession("tifft", service.transport.request);
    const [manifest, schemas, catalogs, operations, profile] = await Promise.all([
      session.loadManifest(),
      session.loadSchemas(),
      session.loadCatalogs(),
      session.loadOperations(),
      session.loadAuthoringProfile(),
    ]);
    expect(manifest.app_id).toBe("tifft");
    expect(schemas[0].root.properties.grid).toBeTruthy();

    const opened = await client.openDocument({ transport: service.transport, io: io.api });
    expect(opened).toMatchObject({ ok: true, document: { appId: "tifft", valid: true } });
    if (!opened.ok) throw new Error(opened.message);
    const store = client.createDocumentStore(opened.document);
    const guided = client.interpretAuthoringProfile(profile, { manifest, document: store.getState().authored });
    expect(guided.ok).toBe(true);
    expect(guided.pages.map((page: { title: string }) => page.title)).toContain("Grid");
    // The same neutral document store is the complete-editor payload.
    client.patchPointer(store, "/name", "tifft-saved");
    expect(store.getState().authored.name).toBe("tifft-saved");

    io.nextSavePath = "/cases/tifft-saved.yaml";
    const saved = await client.saveDocument(store.getState(), { transport: service.transport, io: io.api });
    expect(saved.ok).toBe(true);
    expect(io.files.get("/cases/tifft-saved.yaml")).toContain("name: tifft-saved");
    io.nextOpenPath = "/cases/tifft-saved.yaml";
    const reopened = await client.openDocument({ transport: service.transport, io: io.api });
    expect(reopened).toMatchObject({ ok: true, document: { appId: "tifft", valid: true } });

    const resources = client.createResourceController({
      transport: service.transport,
      dialog: { open: async () => "/cases/microstructure.npz" },
    });
    resources.bindProvider({ appId: "tifft", capabilities: manifest.capabilities, catalogs, operations });
    const inspected = await resources.pickAndInspect({ kind: "voxel_grid" });
    expect(inspected).toMatchObject({ ok: true, record: { handle: { kind: "voxel_grid" } } });

    const run = client.createRunController({ transport: service.transport });
    const completed = await run.start({
      documentAppId: "tifft",
      document: client.toDocumentEnvelopeInput(store.getState()),
      evaluation: { valid: true },
      capabilities: manifest.capabilities,
      artifactRoots: ["/tmp/tifft-run"],
    });
    expect(completed.ok).toBe(true);
    expect(run.store.getState()).toMatchObject({ phase: "completed", terminalKind: "completed" });
    expect(run.store.getState().artifacts[0].localPath).toBe("/tmp/tifft-run/results/manifest.json");

    const cancelling = client.createRunController({ transport: service.transport });
    const pending = cancelling.start({
      documentAppId: "tifft",
      document: { ...client.toDocumentEnvelopeInput(store.getState()), authored: { name: "cancel" } },
      evaluation: { valid: true },
      capabilities: manifest.capabilities,
    });
    await service.waitForRun();
    await cancelling.cancel();
    await pending;
    expect(cancelling.store.getState()).toMatchObject({ phase: "cancelled", terminalKind: "cancelled" });
    await run.shutdown();
    await cancelling.shutdown();

    // A fresh sidecar instance rediscovering the same provider data can reopen
    // the saved document without a Studio rebuild or a provider-specific path.
    service = fakeTifftSidecar();
    const recovered = client.createAppSession("tifft", service.transport.request);
    expect((await recovered.loadManifest()).app_id).toBe("tifft");
    const recoveredDocument = await client.openDocument({ transport: service.transport, io: io.api });
    expect(recoveredDocument).toMatchObject({ ok: true, document: { appId: "tifft", valid: true } });
  });
});

function memoryIo(initial: string) {
  const files = new Map([["/cases/tifft.yaml", initial]]);
  const state = {
    nextOpenPath: "/cases/tifft.yaml" as string | null,
    nextSavePath: null as string | null,
    files,
    api: {
      pickOpenPath: async () => state.nextOpenPath,
      pickSavePath: async () => state.nextSavePath,
      readText: async (path: string) => files.get(path) ?? "",
      writeText: async (path: string, text: string) => void files.set(path, text),
    },
  };
  return state;
}

function fakeTifftSidecar() {
  let nextRun = 1;
  let pending: { resolve: () => void; controller: ReadableStreamDefaultController<Uint8Array> } | null = null;
  let runStarted: (() => void) | null = null;
  const waitForRun = () => new Promise<void>((resolve) => { runStarted = resolve; });
  const event = (runId: string, sequence: number, kind: string, payload: Record<string, unknown> = {}) =>
    `id: ${sequence}\nevent: ${kind}\ndata: ${JSON.stringify({ run_id: runId, sequence, kind, version: V1, ...payload })}\n\n`;
  const transport = {
    request: async <T>(path: string, body?: any, init?: RequestInit): Promise<T> => {
      if (path === "/api/apps") return { apps: [{ app_id: "tifft", status: "live", manifest: tifftFixture.manifest }] } as T;
      if (path === "/api/apps/tifft/manifest") return tifftFixture.manifest as T;
      if (path === "/api/apps/tifft/schemas") return [tifftFixture.schema] as T;
      if (path === "/api/apps/tifft/catalogs") return [] as T;
      if (path === "/api/apps/tifft/operations") return [tifftFixture.operation] as T;
      if (path === "/api/apps/tifft/presentation") return tifftFixture.profile as T;
      if (path === "/api/documents/recognize") return { candidates: [{ app_id: "tifft", provider_id: "tifft-capability-provider", score: 1, confidence: "high", reasons: [], schema_id: tifftFixture.schemaId, schema_version: V1 }], diagnostics: [] } as T;
      if (path === "/api/apps/tifft/documents/parse") return { ok: true, diagnostics: [], document: envelope(body.source) } as T;
      if (path === "/api/apps/tifft/documents/evaluate") return { valid: true, diagnostics: [], suggested_fixes: [], ui_state: [], document: body.document } as T;
      if (path === "/api/apps/tifft/documents/render") return { profile: "canonical", provider_revision: "tifft-capability-provider-0.1.0", format: "yaml", text: `name: ${body.document.authored.name}\n` } as T;
      if (path === "/api/apps/tifft/operations/resource.voxel.inspect") return { operation_id: "resource.voxel.inspect", ok: true, diagnostics: [], inspection: { resource: { handle: "resource:tifft-voxel", kind: "voxel_grid", label: "microstructure.npz", media_type: "application/x-npz", byte_length: 128 }, facts: [{ label: "Voxel count", value: 29791, unit: "", pointer: "" }], tables: [], references: [], diagnostics: [] } } as T;
      if (path === "/api/runs" && init?.method !== "DELETE") {
        const runId = `tifft-run-${nextRun++}`;
        return { run_id: runId, state: "running", active: true, terminal_kind: "", event_count: 1, created_at: "2026-08-26T00:00:00Z" } as T;
      }
      if (path.startsWith("/api/runs/") && init?.method === "DELETE") {
        pending?.controller.enqueue(new TextEncoder().encode(event("tifft-run-2", 1, "cancelled", { reason: "client requested cancellation" })));
        pending?.controller.close();
        pending?.resolve();
        pending = null;
        return { run_id: "tifft-run-2", state: "cancelled", active: false, terminal_kind: "cancelled", event_count: 2, created_at: "2026-08-26T00:00:00Z" } as T;
      }
      throw new Error(`unexpected generic protocol request ${path}`);
    },
    stream: async (path: string): Promise<Response> => {
      const runId = path.split("/")[3] ?? "tifft-run-1";
      const cancelling = runId === "tifft-run-2";
      return new Response(new ReadableStream<Uint8Array>({
        start(controller) {
          controller.enqueue(new TextEncoder().encode(event(runId, 0, "started")));
          if (cancelling) {
            pending = { resolve: () => {}, controller };
            runStarted?.();
            return;
          }
          controller.enqueue(new TextEncoder().encode(event(runId, 1, "progress", { progress: { fraction: 0.5, stage: "solve" } })));
          controller.enqueue(new TextEncoder().encode(event(runId, 2, "artifact", { artifact: { name: "results", declared: true, handle: { handle: "/tmp/tifft-run/results/manifest.json", kind: "file", label: "manifest.json", media_type: "application/json", byte_length: 12 } } })));
          controller.enqueue(new TextEncoder().encode(event(runId, 3, "completed", { exit_code: 0 })));
          controller.close();
        },
      }), { headers: { "content-type": "text/event-stream" } });
    },
  };
  return { transport, waitForRun };
}

function envelope(source: unknown) {
  return {
    app_id: "tifft",
    schema_id: tifftFixture.schemaId,
    schema_version: V1,
    authored: tifftFixture.authored,
    normalized: tifftFixture.authored,
    provider_revision: "tifft-capability-provider-0.1.0",
    source,
  };
}
