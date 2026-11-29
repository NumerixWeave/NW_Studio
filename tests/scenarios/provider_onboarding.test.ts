import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { randomUUID } from "node:crypto";
import { afterEach, describe, expect, it } from "vitest";
import {
  installMockProvider,
  onboardingProvider,
  removeMockProvider,
  startMockCapabilityService,
  type MockCapabilityService,
} from "../mock_service/service.ts";
import { loadGenericClientArtifact, type GenericClientArtifact } from "./gate_artifact.ts";

interface DocumentFileIo {
  pickOpenPath(): Promise<string | null>;
  pickSavePath(): Promise<string | null>;
  readText(path: string): Promise<string>;
  writeText(path: string, text: string): Promise<void>;
}

interface RunControllerHandle {
  store: { getState(): any };
  start(input: any): Promise<any>;
  cancel(): Promise<void>;
  shutdown(): Promise<void>;
}

describe("post-build provider onboarding", () => {
  const cleanup: Array<() => Promise<void>> = [];
  let runController: RunControllerHandle | null = null;
  let client: GenericClientArtifact | null = null;

  afterEach(async () => {
    await runController?.shutdown();
    runController = null;
    client?._resetRunControllerForTest();
    client = null;
    while (cleanup.length > 0) await cleanup.pop()?.();
  });

  it("discovers an arbitrary provider installed after build and completes the generic lifecycle", async () => {
    if (process.env["STUDIO_REQUIRE_BUILT_ARTIFACT"] === "1") {
      expect(existsSync(join(process.cwd(), "dist", "index.html"))).toBe(true);
    }
    client = await loadGenericClientArtifact();
    const {
      catalogFromAppsPayload,
      createAppSession,
      createDocumentStore,
      createResourceController,
      createRunController,
      interpretAuthoringProfile,
      openDocument,
      patchPointer,
      saveDocument,
      toDocumentEnvelopeInput,
    } = client;
    const providerDirectory = await mkdtemp(join(tmpdir(), "studio-provider-"));
    cleanup.push(() => rm(providerDirectory, { recursive: true, force: true }));
    const service = await startMockCapabilityService(providerDirectory);
    cleanup.push(() => service.stop());
    const transport = httpTransport(service);

    expect(catalogFromAppsPayload(await transport.request("/api/apps")).apps).toEqual([]);
    const appId = `org.example.runtime-${randomUUID()}`;
    const provider = onboardingProvider({ appId });
    await installMockProvider(providerDirectory, provider);

    const catalog = catalogFromAppsPayload(await transport.request("/api/apps"));
    expect(catalog.apps.map((app: any) => app.appId)).toEqual([appId]);

    const session = createAppSession(appId, transport.request);
    const [manifest, schemas, catalogs, operations, profile] = await Promise.all([
      session.loadManifest(),
      session.loadSchemas(),
      session.loadCatalogs(),
      session.loadOperations(),
      session.loadAuthoringProfile(),
    ]);
    expect(manifest.app_id).toBe(appId);
    expect(schemas[0]?.root).toMatchObject({ type: "object" });

    const files = memoryFiles({ "/cases/input.json": '{"mode":"draft"}' });
    const opened = await openDocument({ transport, io: files.io });
    expect(opened).toMatchObject({ ok: true, document: { appId, valid: true } });
    if (!opened.ok) throw new Error(opened.message);

    const store = createDocumentStore(opened.document);
    const authoring = interpretAuthoringProfile(profile, {
      manifest,
      document: store.getState().authored,
    });
    expect(authoring.ok).toBe(true);
    patchPointer(store, "/mode", "complete");
    expect(store.getState().authored).toEqual({ mode: "complete" });

    files.nextSavePath = "/cases/saved.json";
    const saved = await saveDocument(store.getState(), { transport, io: files.io });
    expect(saved.ok).toBe(true);
    expect(JSON.parse(await readFile(files.hostPath("/cases/saved.json"), "utf8"))).toEqual({ mode: "complete" });
    files.nextOpenPath = "/cases/saved.json";
    const reopened = await openDocument({ transport, io: files.io });
    expect(reopened).toMatchObject({ ok: true, document: { appId, valid: true } });

    const resources = createResourceController({
      transport,
      dialog: { open: async () => "/resources/grid.star" },
    });
    resources.bindProvider({
      appId,
      capabilities: manifest.capabilities,
      catalogs,
      operations,
    });
    const inspection = await resources.pickAndInspect({ kind: "starlight_grid" });
    expect(inspection).toMatchObject({
      ok: true,
      record: { handle: { kind: "starlight_grid" } },
    });
    expect(resources.activeInspection()?.facts[0]).toMatchObject({ label: "Cells", value: 64 });

    runController = createRunController({ transport });
    const completed = await runController.start({
      documentAppId: appId,
      document: toDocumentEnvelopeInput(store.getState()),
      evaluation: { valid: true },
      capabilities: manifest.capabilities,
      artifactRoots: ["/tmp/starlight-run"],
    });
    expect(completed.ok).toBe(true);
    expect(runController.store.getState()).toMatchObject({
      phase: "completed",
      terminalKind: "completed",
    });
    expect(runController.store.getState().artifacts[0]).toMatchObject({
      name: "result",
      localPath: "/tmp/starlight-run/result.json",
    });

    const cancelDocument = {
      ...toDocumentEnvelopeInput(store.getState()),
      authored: { mode: "cancel" },
    };
    runController = createRunController({ transport });
    const pending = runController.start({
      documentAppId: appId,
      document: cancelDocument,
      evaluation: { valid: true },
      capabilities: manifest.capabilities,
    });
    await eventually(() => runController?.store.getState().phase === "running");
    await runController.cancel();
    await pending;
    expect(runController.store.getState()).toMatchObject({
      phase: "cancelled",
      terminalKind: "cancelled",
    });

    const secondAppId = `org.example.second-${randomUUID()}`;
    await installMockProvider(providerDirectory, onboardingProvider({ appId: secondAppId }));
    const expanded = catalogFromAppsPayload(await transport.request("/api/apps"));
    expect(new Set(expanded.apps.map((app: any) => app.appId))).toEqual(new Set([appId, secondAppId]));
  });

  it("keeps no-profile providers usable and applies the optional/mandatory widget contract", async () => {
    client = await loadGenericClientArtifact();
    const { createAppSession, interpretAuthoringProfile } = client;
    const providerDirectory = await mkdtemp(join(tmpdir(), "studio-provider-matrix-"));
    cleanup.push(() => rm(providerDirectory, { recursive: true, force: true }));
    const service = await startMockCapabilityService(providerDirectory);
    cleanup.push(() => service.stop());
    const transport = httpTransport(service);
    const appId = `org.example.matrix-${randomUUID()}`;
    const base = onboardingProvider({ appId, presentation: null });
    await installMockProvider(providerDirectory, base);
    const noProfile = createAppSession(appId, transport.request);
    expect((await noProfile.loadSchemas()).length).toBe(1);
    await expect(noProfile.loadAuthoringProfile()).rejects.toThrow(/404/);

    const profile = onboardingProvider().presentation as Record<string, any>;
    const field = profile.views[0].pages[0].blocks[0].fields[0];
    field.widget = { name: "future-starlight", major: 7, fallback: "optional" };
    const optional = interpretAuthoringProfile(profile, { document: { mode: "draft" } });
    expect(optional.ok).toBe(true);
    expect(optional.notices).toEqual(expect.arrayContaining([
      expect.objectContaining({ kind: "unknown-optional-widget", widgetId: "future-starlight@7" }),
    ]));

    field.widget.fallback = "mandatory";
    const before = { mode: "draft" };
    const mandatory = interpretAuthoringProfile(profile, { document: before });
    expect(mandatory.ok).toBe(false);
    expect(mandatory.fatal).toMatchObject({
      code: "incompatible_widget_major",
      widgetId: "future-starlight@7",
    });
    expect(before).toEqual({ mode: "draft" });
  });

  it("rescans three providers without cache leakage, accepts same-major evolution, and preserves documents after removal", async () => {
    client = await loadGenericClientArtifact();
    const {
      catalogFromAppsPayload,
      createAppSession,
      createDocumentStore,
      saveDocument,
      toDocumentEnvelopeInput,
    } = client;
    const providerDirectory = await mkdtemp(join(tmpdir(), "studio-three-app-"));
    cleanup.push(() => rm(providerDirectory, { recursive: true, force: true }));
    const service = await startMockCapabilityService(providerDirectory);
    cleanup.push(() => service.stop());
    const transport = httpTransport(service);

    const appIds = ["tifem", "tifft", "tipf"];
    for (const appId of appIds) {
      const provider = onboardingProvider({ appId });
      provider.manifest = {
        ...provider.manifest,
        title: `${appId} provider`,
        provider: { ...(provider.manifest.provider as Record<string, unknown>), revision: `${appId}-r1` },
      };
      provider.catalogs = [{
        ...(provider.catalogs[0] as Record<string, unknown>),
        id: `${appId}.modes`,
        entries: [{ value: appId, label: `${appId} mode`, description: "", available: true, unavailable_reason: "", evidence: [] }],
      }];
      await installMockProvider(providerDirectory, provider);
    }
    expect(catalogFromAppsPayload(await transport.request("/api/apps")).apps.map((app: any) => app.appId))
      .toEqual(appIds);

    for (const appId of [...appIds, ...appIds]) {
      const session = createAppSession(appId, transport.request);
      const [manifest, schemas, catalogs] = await Promise.all([
        session.loadManifest(), session.loadSchemas(), session.loadCatalogs(),
      ]);
      expect(manifest.provider?.revision).toBe(`${appId}-r1`);
      expect(schemas[0]?.root).toMatchObject({ type: "object" });
      expect(catalogs).toMatchObject([{ id: `${appId}.modes`, entries: [{ value: appId }] }]);
      session.close();
    }

    const evolved = onboardingProvider({ appId: "tifft" });
    evolved.manifest = {
      ...evolved.manifest,
      provider: { ...(evolved.manifest.provider as Record<string, unknown>), revision: "tifft-r2" },
    };
    evolved.schemas = [{
      ...(evolved.schemas[0] as Record<string, unknown>),
      revision: "schema-r2",
      root: {
        ...((evolved.schemas[0] as { root: Record<string, unknown> }).root),
        properties: {
          ...((evolved.schemas[0] as { root: { properties: Record<string, unknown> } }).root.properties),
          phase: { type: "string" },
        },
      },
    }];
    evolved.presentation = {
      ...evolved.presentation!,
      document_schema: { ...(evolved.presentation!.document_schema as Record<string, unknown>), revision: "schema-r2" },
    };
    evolved.catalogs = [{
      ...(evolved.catalogs[0] as Record<string, unknown>),
      revision: "catalog-r2",
      entries: [{ value: "draft", label: "draft", description: "", available: true, unavailable_reason: "", evidence: [] }, { value: "paused", label: "paused", description: "", available: true, unavailable_reason: "", evidence: [] }],
    }];
    await installMockProvider(providerDirectory, evolved);
    const evolvedSession = createAppSession("tifft", transport.request);
    expect((await evolvedSession.loadManifest()).provider?.revision).toBe("tifft-r2");
    expect((await evolvedSession.loadSchemas())[0]?.revision).toBe("schema-r2");
    expect((await evolvedSession.loadCatalogs())[0]?.revision).toBe("catalog-r2");
    expect((await evolvedSession.loadCatalogs())[0]?.entries.map((entry: any) => entry.value)).toContain("paused");

    const preserved = createDocumentStore({
      appId: "tipf",
      authored: { mode: "draft" },
      sourcePath: "/cases/tipf.json",
    });
    const beforeRemoval = toDocumentEnvelopeInput(preserved.getState());
    await removeMockProvider(providerDirectory, "tipf");
    expect(catalogFromAppsPayload(await transport.request("/api/apps")).apps.map((app: any) => app.appId))
      .toEqual(["tifem", "tifft"]);

    const files = memoryFiles({ "/cases/tipf.json": '{"mode":"draft"}' });
    files.nextSavePath = "/cases/tipf-after-removal.json";
    const unavailable = await saveDocument(preserved.getState(), { transport, io: files.io });
    expect(unavailable).toMatchObject({ ok: false, reason: "error" });
    if (unavailable.ok) throw new Error("removed provider unexpectedly rendered a document");
    expect(unavailable.message).toContain("no installed capability provider claims app id 'tipf'");
    expect(toDocumentEnvelopeInput(preserved.getState())).toEqual(beforeRemoval);
  });
});

function httpTransport(service: MockCapabilityService) {
  return {
    request: async <T>(path: string, body?: unknown, init?: RequestInit): Promise<T> => {
      const response = await fetch(`${service.baseUrl}${path}`, {
        ...init,
        method: init?.method ?? (body === undefined ? "GET" : "POST"),
        headers: { "content-type": "application/json", ...init?.headers },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      if (!response.ok) throw new Error(`${response.status} ${await response.text()}`);
      return await response.json() as T;
    },
    stream: (path: string, init?: RequestInit): Promise<Response> => {
      // Vitest's jsdom AbortSignal is not accepted by Node's undici fetch.
      // Cancellation is still exercised through DELETE, which closes the stream.
      const { signal: _signal, ...nodeFetchInit } = init ?? {};
      return fetch(`${service.baseUrl}${path}`, nodeFetchInit);
    },
  };
}

function memoryFiles(initial: Record<string, string>) {
  const root = join(tmpdir(), `studio-onboarding-files-${process.pid}`);
  const map = new Map(Object.entries(initial));
  const api = {
    nextOpenPath: Object.keys(initial)[0] ?? null as string | null,
    nextSavePath: null as string | null,
    hostPath(path: string): string {
      return join(root, path.replace(/^\/+/, ""));
    },
    io: null as unknown as DocumentFileIo,
  };
  api.io = {
    pickOpenPath: async () => api.nextOpenPath,
    pickSavePath: async () => api.nextSavePath,
    readText: async (path) => map.get(path) ?? readFile(api.hostPath(path), "utf8"),
    writeText: async (path, text) => {
      map.set(path, text);
      await writeFile(api.hostPath(path), text, { encoding: "utf8", flag: "w" }).catch(async () => {
        const { mkdir } = await import("node:fs/promises");
        await mkdir(join(root, "cases"), { recursive: true });
        await writeFile(api.hostPath(path), text, "utf8");
      });
    },
  };
  return api;
}

async function eventually(predicate: () => boolean, timeoutMs = 2_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() >= deadline) throw new Error("condition did not become true");
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}
