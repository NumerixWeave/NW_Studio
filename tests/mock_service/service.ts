import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import { mkdir, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";

export const ONBOARDING_APP_ID = "org.example.starlight-42";

const V1 = { major: 1, minor: 0, patch: 0 };

export interface MockProviderPackage {
  appId: string;
  manifest: Record<string, unknown>;
  schemas: unknown[];
  presentation: Record<string, unknown> | null;
  catalogs: unknown[];
  templates: unknown[];
  operations: unknown[];
}

export interface MockCapabilityService {
  readonly baseUrl: string;
  stop(): Promise<void>;
}

export function onboardingProvider(
  overrides: Partial<MockProviderPackage> = {}
): MockProviderPackage {
  const appId = overrides.appId ?? ONBOARDING_APP_ID;
  const schemaId = "https://example.invalid/starlight/case.schema.json";
  const capabilities = [
    "document.recognize",
    "document.parse",
    "document.evaluate",
    "document.render",
    "authoring.profile",
    "catalog.list",
    "operation.invoke",
    "simulation.run.local",
  ].map((id) => ({
    id,
    title: id,
    contract_version: V1,
    available: true,
    unavailable_reason: "",
    maturity: "stable",
    input_schema: null,
    output_schema: null,
  }));
  const manifest = {
    app_id: appId,
    title: "Post-build Starlight provider",
    description: "Installed after the Studio build",
    versions: {
      protocol: V1,
      provider: V1,
      document_schema: V1,
      authoring_profile: V1,
      run_event: V1,
      widget: V1,
    },
    provider: {
      provider_id: `${appId}.provider`,
      distribution: "starlight-provider",
      distribution_version: "1.0.0",
      entry_point_group: "example.protocol.providers",
      provider_api_version: V1,
      revision: "starlight-r1",
    },
    document_formats: ["json"],
    document_schemas: [{ schema_id: schemaId, version: V1, revision: "schema-r1" }],
    capabilities,
    authoring_profile_id: "starlight-authoring",
  };
  const schemas = [{
    schema_id: schemaId,
    version: V1,
    revision: "schema-r1",
    dialect: "https://json-schema.org/draft/2020-12/schema",
    root: {
      $schema: "https://json-schema.org/draft/2020-12/schema",
      type: "object",
      properties: {
        mode: { type: "string", enum: ["draft", "complete", "cancel"] },
        resource: { type: "string" },
      },
      required: ["mode"],
      additionalProperties: false,
    },
  }];
  const presentation = {
    app_id: appId,
    profile_version: V1,
    widget_vocabulary_version: V1,
    document_schema: { schema_id: schemaId, version: V1, revision: "schema-r1" },
    views: [{
      id: "case",
      title: "Case",
      pages: [{
        id: "setup",
        title: "Setup",
        actions: [],
        blocks: [{
          id: "main",
          kind: "field-group",
          title: "Main",
          exposure: "essential",
          fields: [{
            pointer: "/mode",
            label: "Mode",
            exposure: "essential",
            catalog_id: "modes",
          }],
          completion: [],
        }],
      }],
    }],
  };
  const catalogs = [{
    id: "modes",
    title: "Modes",
    description: "Provider-owned modes",
    revision: "catalog-r1",
    parameter_schema: null,
    entries: ["draft", "complete", "cancel"].map((value) => ({
      value,
      label: value,
      description: "",
      available: true,
      unavailable_reason: "",
      evidence: [],
    })),
  }];
  const operations = [{
    id: "resource.starlight.inspect",
    title: "Inspect Starlight resource",
    description: "",
    available: true,
    unavailable_reason: "",
    requires_capability: "operation.invoke",
    safety: "read_only",
    input_schema: null,
    output_schema: null,
    resource_kind: "starlight_grid",
    file_filters: [{
      label: "Starlight grid",
      extensions: ["star"],
      media_types: ["application/x-starlight-grid"],
    }],
  }];
  return {
    appId,
    manifest,
    schemas,
    presentation,
    catalogs,
    templates: [],
    operations,
    ...overrides,
  };
}

export async function installMockProvider(
  providerDirectory: string,
  provider: MockProviderPackage
): Promise<void> {
  await mkdir(providerDirectory, { recursive: true });
  await writeFile(
    join(providerDirectory, `${encodeURIComponent(provider.appId)}.json`),
    `${JSON.stringify(provider)}\n`,
    "utf8"
  );
}

/** Remove one installed mock provider so callers prove discovery is live. */
export async function removeMockProvider(providerDirectory: string, appId: string): Promise<void> {
  await rm(join(providerDirectory, `${encodeURIComponent(appId)}.json`), { force: true });
}

export async function startMockCapabilityService(
  providerDirectory: string
): Promise<MockCapabilityService> {
  const streams = new Map<string, ServerResponse>();
  const states = new Map<string, Record<string, unknown>>();
  let nextRun = 1;
  const server = createServer(async (request, response) => {
    try {
      const url = new URL(request.url ?? "/", "http://127.0.0.1");
      const providers = await loadProviders(providerDirectory);
      const appMatch = url.pathname.match(/^\/api\/apps\/([^/]+)(?:\/(.*))?$/);

      if (request.method === "GET" && url.pathname === "/api/apps") {
        return json(response, 200, {
          apps: providers.map((provider) => ({
            app_id: provider.appId,
            status: "live",
            manifest: provider.manifest,
            error: null,
          })),
        });
      }

      if (request.method === "POST" && url.pathname === "/api/documents/recognize") {
        const body = await readJson(request);
        const content = String(body.content ?? "");
        const provider = providers.find((candidate) => content.includes("\"mode\""));
        return json(response, 200, {
          candidates: provider ? [{
            app_id: provider.appId,
            provider_id: `${provider.appId}.provider`,
            score: 1,
            confidence: "high",
            reasons: ["provider recognized its document shape"],
            schema_id: (provider.schemas[0] as { schema_id: string }).schema_id,
            schema_version: V1,
          }] : [],
          diagnostics: [],
        });
      }

      if (appMatch) {
        const appId = decodeURIComponent(appMatch[1] ?? "");
        const leaf = appMatch[2] ?? "";
        const provider = providers.find((candidate) => candidate.appId === appId);
        if (!provider) {
          return json(response, 404, {
            code: "capability_unavailable",
            message: `no installed capability provider claims app id '${appId}'`,
            details: { app_id: appId, stage: "provider-selection" },
          });
        }
        if (request.method === "GET") {
          if (leaf === "manifest") return json(response, 200, provider.manifest);
          if (leaf === "schemas") return json(response, 200, provider.schemas);
          if (leaf === "catalogs") return json(response, 200, provider.catalogs);
          if (leaf === "templates") return json(response, 200, provider.templates);
          if (leaf === "operations") return json(response, 200, provider.operations);
          if (leaf === "presentation") {
            return provider.presentation === null
              ? json(response, 404, { message: "provider has no authoring profile" })
              : json(response, 200, provider.presentation);
          }
        }
        if (request.method === "POST" && leaf === "documents/parse") {
          const body = await readJson(request);
          const authored = JSON.parse(String(body.content));
          return json(response, 200, {
            ok: true,
            document: envelope(provider, authored, body.source),
            diagnostics: [],
          });
        }
        if (request.method === "POST" && leaf === "documents/evaluate") {
          const body = await readJson(request);
          const document = body.document as { authored?: { mode?: unknown } };
          const valid = typeof document.authored?.mode === "string";
          return json(response, 200, {
            valid,
            document,
            diagnostics: valid ? [] : [diagnostic("mode must be a string")],
            suggested_fixes: [],
            ui_state: [],
          });
        }
        if (request.method === "POST" && leaf === "documents/render") {
          const body = await readJson(request);
          return json(response, 200, {
            profile: "canonical",
            provider_revision: "starlight-r1",
            format: body.format ?? "json",
            text: `${JSON.stringify(body.document.authored, null, 2)}\n`,
          });
        }
        if (request.method === "POST" && leaf.startsWith("operations/")) {
          const body = await readJson(request);
          const selectedPath = String(body.input?.path ?? "resource.star");
          const fileName = selectedPath.split(/[\\/]/).pop() ?? "resource.star";
          const resource = {
            handle: `resource:${appId}:starlight-grid`,
            kind: "starlight_grid",
            label: fileName,
            media_type: "application/x-starlight-grid",
            byte_length: null,
          };
          return json(response, 200, {
            operation_id: decodeURIComponent(leaf.slice("operations/".length)),
            ok: true,
            output: { resource_id: "starlight-grid", catalogs: [] },
            error: null,
            diagnostics: [],
            inspection: {
              resource,
              facts: [{ label: "Cells", value: 64, unit: "", pointer: "" }],
              tables: [],
              references: [],
              preview: { kind: "summary", handle: resource, note: "provider summary" },
              diagnostics: [],
            },
          });
        }
      }

      if (request.method === "POST" && url.pathname === "/api/runs") {
        const body = await readJson(request);
        const runId = `run-${nextRun++}`;
        const cancelMode = body.document?.authored?.mode === "cancel";
        const status = runStatus(runId, true, "");
        states.set(runId, { ...status, cancelMode });
        return json(response, 202, status);
      }

      const eventMatch = url.pathname.match(/^\/api\/runs\/([^/]+)\/events$/);
      if (request.method === "GET" && eventMatch) {
        const runId = decodeURIComponent(eventMatch[1] ?? "");
        const state = states.get(runId);
        if (!state) return json(response, 404, { message: "unknown run" });
        response.writeHead(200, {
          "content-type": "text/event-stream",
          "cache-control": "no-cache",
          connection: "keep-alive",
        });
        writeEvent(response, runEvent(runId, 0, "started"));
        if (state.cancelMode === true) {
          streams.set(runId, response);
          return;
        }
        writeEvent(response, runEvent(runId, 1, "progress", {
          progress: { fraction: 0.5, stage: "provider run" },
        }));
        writeEvent(response, runEvent(runId, 2, "artifact", {
          artifact: {
            name: "result",
            declared: true,
            handle: {
              handle: "result.json",
              kind: "run_artifact",
              label: "result.json",
              media_type: "application/json",
              byte_length: null,
            },
          },
        }));
        writeEvent(response, runEvent(runId, 3, "completed", { exit_code: 0 }));
        states.set(runId, runStatus(runId, false, "completed"));
        response.end();
        return;
      }

      const runMatch = url.pathname.match(/^\/api\/runs\/([^/]+)$/);
      if (runMatch) {
        const runId = decodeURIComponent(runMatch[1] ?? "");
        const state = states.get(runId);
        if (!state) return json(response, 404, { message: "unknown run" });
        if (request.method === "GET") return json(response, 200, state);
        if (request.method === "DELETE") {
          const cancelled = runStatus(runId, false, "cancelled");
          states.set(runId, cancelled);
          const stream = streams.get(runId);
          if (stream) {
            writeEvent(stream, runEvent(runId, 1, "cancelled", { reason: "client requested cancellation" }));
            stream.end();
            streams.delete(runId);
          }
          return json(response, 200, cancelled);
        }
      }

      return json(response, 404, { message: `no mock route for ${request.method} ${url.pathname}` });
    } catch (error) {
      return json(response, 500, { message: error instanceof Error ? error.message : String(error) });
    }
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  const address = server.address();
  if (address === null || typeof address === "string") throw new Error("mock service did not bind TCP");
  return {
    baseUrl: `http://127.0.0.1:${address.port}`,
    async stop() {
      for (const stream of streams.values()) stream.end();
      streams.clear();
      await closeServer(server);
    },
  };
}

async function loadProviders(providerDirectory: string): Promise<MockProviderPackage[]> {
  try {
    const descriptors = (await readdir(providerDirectory))
      .filter((name) => name.endsWith(".json"))
      .sort();
    return await Promise.all(descriptors.map(async (name) =>
      JSON.parse(await readFile(join(providerDirectory, name), "utf8")) as MockProviderPackage
    ));
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return [];
    throw error;
  }
}

function envelope(provider: MockProviderPackage, authored: unknown, source: unknown): Record<string, unknown> {
  return {
    app_id: provider.appId,
    schema_id: (provider.schemas[0] as { schema_id: string }).schema_id,
    schema_version: V1,
    provider_revision: "starlight-r1",
    authored,
    source,
  };
}

function diagnostic(message: string): Record<string, unknown> {
  return {
    code: "starlight.mode",
    severity: "error",
    message,
    source: "provider",
    pointer: "/mode",
    normalized_pointer: null,
    span: null,
    fixes: [],
    details: {},
  };
}

function runStatus(runId: string, active: boolean, terminalKind: string): Record<string, unknown> {
  return {
    run_id: runId,
    state: terminalKind || "running",
    active,
    terminal_kind: terminalKind,
    event_count: 0,
    exit_code: terminalKind === "completed" ? 0 : null,
    created_at: "2026-08-26T00:00:00Z",
  };
}

function runEvent(
  runId: string,
  sequence: number,
  kind: string,
  extras: Record<string, unknown> = {}
): Record<string, unknown> {
  return {
    run_id: runId,
    sequence,
    kind,
    version: V1,
    timestamp: "2026-08-26T00:00:00Z",
    artifact: null,
    diagnostic: null,
    error: null,
    exit_code: null,
    log: null,
    progress: null,
    reason: "",
    ...extras,
  };
}

function writeEvent(response: ServerResponse, event: Record<string, unknown>): void {
  response.write(`id: ${event.sequence}\nevent: ${event.kind}\ndata: ${JSON.stringify(event)}\n\n`);
}

async function readJson(request: IncomingMessage): Promise<Record<string, any>> {
  const chunks: Buffer[] = [];
  for await (const chunk of request) chunks.push(Buffer.from(chunk));
  if (chunks.length === 0) return {};
  return JSON.parse(Buffer.concat(chunks).toString("utf8")) as Record<string, any>;
}

function json(response: ServerResponse, status: number, body: unknown): void {
  response.writeHead(status, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
}

function closeServer(server: Server): Promise<void> {
  return new Promise((resolve, reject) => {
    server.close((error) => error ? reject(error) : resolve());
  });
}
