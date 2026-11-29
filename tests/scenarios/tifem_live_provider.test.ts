import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { loadGenericClientArtifact } from "./gate_artifact.ts";

interface DocumentFileIo {
  pickOpenPath(): Promise<string | null>;
  pickSavePath(): Promise<string | null>;
  readText(path: string): Promise<string>;
  writeText(path: string, text: string): Promise<void>;
}

const baseUrl = process.env["STUDIO_TIFEM_BASE_URL"];
const token = process.env["STUDIO_TIFEM_TOKEN"];
const documentPath = process.env["STUDIO_TIFEM_DOCUMENT"];
const sourcePath = process.env["STUDIO_TIFEM_SOURCE_PATH"] ?? documentPath;
const repositoryRoot = process.env["STUDIO_TIFEM_REPOSITORY_ROOT"];

describe.skipIf(!(baseUrl && token && documentPath))("live TiFEM provider on the generic client path", () => {
  const temporary: string[] = [];

  afterEach(async () => {
    while (temporary.length > 0) {
      await rm(temporary.pop()!, { recursive: true, force: true });
    }
  });

  it("discovers, authors, validates, renders, reopens, and inspects through the built Studio", async () => {
    expect(existsSync(join(process.cwd(), "dist", "index.html"))).toBe(true);
    const {
      catalogFromAppsPayload,
      createAppSession,
      createDocumentStore,
      createResourceController,
      interpretAuthoringProfile,
      openDocument,
      saveDocument,
    } = await loadGenericClientArtifact();
    const transport = authenticatedTransport(baseUrl!, token!);
    const catalog = catalogFromAppsPayload(await transport.request("/api/apps"));
    expect(catalog.apps.map((app) => app.appId)).toContain("tifem");

    const session = createAppSession("tifem", transport.request);
    // Keep first-time Python provider import deterministic; later Studio calls
    // remain provider-neutral and may be concurrent in the application.
    const manifest = await session.loadManifest();
    const schemas = await session.loadSchemas();
    const catalogs = await session.loadCatalogs();
    const operations = await session.loadOperations();
    const profile = await session.loadAuthoringProfile();
    expect(manifest.app_id).toBe("tifem");
    expect(schemas.length).toBeGreaterThan(0);

    const outputDirectory = await mkdtemp(join(tmpdir(), "studio-tifem-live-"));
    temporary.push(outputDirectory);
    const savedPath = join(dirname(sourcePath!), "u3-12-saved.yaml");
    const savedHostPath = join(outputDirectory, "u3-12-saved.yaml");
    const io: DocumentFileIo = {
      pickOpenPath: async () => sourcePath!,
      pickSavePath: async () => savedPath,
      readText: (path) => readFile(path === sourcePath ? documentPath! : savedHostPath, "utf8"),
      writeText: (_path, text) => writeFile(savedHostPath, text, "utf8"),
    };
    const opened = await openDocument({ transport, io });
    if (!opened.ok) throw new Error(opened.message);
    expect(opened).toMatchObject({ ok: true, document: { appId: "tifem", valid: true } });

    const store = createDocumentStore(opened.document);
    const authoring = interpretAuthoringProfile(profile, {
      manifest,
      document: store.getState().authored,
    });
    expect(authoring.ok).toBe(true);
    expect(authoring.pages.length).toBeGreaterThan(0);
    expect((await saveDocument(store.getState(), { transport, io })).ok).toBe(true);
    const reopened = await openDocument({
      transport,
      io: { ...io, pickOpenPath: async () => savedPath },
    });
    expect(reopened).toMatchObject({ ok: true, document: { appId: "tifem", valid: true } });

    const meshPath = join(dirname(sourcePath!), "meshes", "block.inp");
    const meshHostPath = repositoryRoot ? join(repositoryRoot, meshPath) : meshPath;
    expect(existsSync(meshHostPath)).toBe(true);
    const resources = createResourceController({
      transport,
      dialog: { open: async () => meshPath },
    });
    resources.bindProvider({ appId: "tifem", capabilities: manifest.capabilities, catalogs, operations });
    const inspected = await resources.pickAndInspect({ kind: "mesh" });
    expect(inspected).toMatchObject({ ok: true, record: { handle: { kind: "mesh" } } });
    expect(resources.activeInspection()?.facts.length).toBeGreaterThan(0);
  }, 90_000);
});

function authenticatedTransport(serviceUrl: string, authToken: string) {
  return {
    request: async <T>(path: string, body?: unknown, init?: RequestInit): Promise<T> => {
      const response = await fetch(`${serviceUrl}${path}`, {
        ...init,
        method: init?.method ?? (body === undefined ? "GET" : "POST"),
        headers: {
          "content-type": "application/json",
          "X-Auth-Token": authToken,
          ...init?.headers,
        },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      if (!response.ok) throw new Error(`${response.status} ${await response.text()}`);
      return await response.json() as T;
    },
    stream: (path: string, init?: RequestInit): Promise<Response> =>
      fetch(`${serviceUrl}${path}`, {
        ...init,
        headers: { "X-Auth-Token": authToken, ...init?.headers },
      }),
  };
}
