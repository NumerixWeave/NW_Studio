import { describe, expect, it } from "vitest";
import { createAppSession } from "../../src/platform/app_session.ts";
import type { AppManifest, SchemaBundle } from "../../src/platform/api.generated.ts";

describe("AppSession", () => {
  it("loads nested protocol routes lazily and drops them on close", async () => {
    const calls: string[] = [];
    const request = async <T>(path: string): Promise<T> => {
      calls.push(path);
      if (path.endsWith("/manifest")) {
        return {
          app_id: "mockapp",
          title: "Mock App",
          authoring_profile_id: "",
          capabilities: [],
          description: "",
          document_formats: ["yaml"],
          document_schemas: [],
          provider: {
            distribution: "mock",
            distribution_version: "0",
            entry_point_group: "numerixweave.capability_providers",
            provider_api_version: { major: 1, minor: 0, patch: 0 },
            provider_id: "mockapp-provider",
            revision: "rev-9",
          },
          versions: {
            authoring_profile: { major: 1, minor: 0, patch: 0 },
            document_schema: { major: 1, minor: 0, patch: 0 },
            protocol: { major: 1, minor: 0, patch: 0 },
            provider: { major: 1, minor: 0, patch: 0 },
            run_event: { major: 1, minor: 0, patch: 0 },
            widget: { major: 1, minor: 0, patch: 0 },
          },
        } as AppManifest as T;
      }
      if (path.endsWith("/schemas")) {
        return [
          {
            dialect: "https://json-schema.org/draft/2020-12/schema",
            revision: "r1",
            root: {},
            schema_id: "mock.schema",
            version: { major: 1, minor: 0, patch: 0 },
          },
        ] as SchemaBundle[] as T;
      }
      throw new Error(`unexpected ${path}`);
    };

    const session = createAppSession("mockapp", request);
    expect(session.manifest).toBeNull();
    expect(session.schemas).toBeNull();

    const manifest = await session.loadManifest();
    expect(manifest.app_id).toBe("mockapp");
    expect(session.revision).toBe("rev-9");
    await session.loadManifest();
    const schemas = await session.loadSchemas();
    expect(schemas[0]?.schema_id).toBe("mock.schema");
    expect(calls).toEqual([
      "/api/apps/mockapp/manifest",
      "/api/apps/mockapp/schemas",
    ]);

    session.close();
    expect(session.manifest).toBeNull();
    expect(session.schemas).toBeNull();
    expect(session.catalogs).toBeNull();
    expect(session.templates).toBeNull();
    expect(session.operations).toBeNull();
    expect(session.authoringProfile).toBeNull();
    await expect(session.loadManifest()).rejects.toThrow(/closed/);
  });
});
