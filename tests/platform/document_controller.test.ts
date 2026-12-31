import { describe, expect, it, vi } from "vitest";
import type {
  EvaluationResult,
  ParseResult,
  RecognitionResult,
  RenderResult,
} from "../../src/platform/api.generated.ts";
import { envelopeForService,
  openDocument,
  saveDocument,
  type DocumentFileIo,
  type ProtocolTransport,
} from "../../src/platform/document_controller.ts";
import { ApiRequestError } from "../../src/tauri.ts";
import { createEmptyDocument } from "../../src/platform/document_store.ts";

function candidate(app: string, score: number) {
  return {
    app_id: app,
    provider_id: `${app}-provider`,
    score,
    confidence: "high" as const,
    reasons: ["fixture"],
    schema_id: `${app}.schema`,
    schema_version: { major: 1, minor: 0, patch: 0 },
  };
}

function envelope(appId: string, authored: unknown) {
  return {
    app_id: appId,
    schema_id: `${appId}.schema`,
    schema_version: { major: 1, minor: 0, patch: 0 },
    authored,
    normalized: authored,
    provider_revision: "rev-1",
    source: {
      format: "yaml" as const,
      path: "doc.yaml",
      byte_length: 12,
      sha256: "",
    },
  };
}

function io(content = "name: demo\n"): DocumentFileIo & {
  written: { path: string; text: string } | null;
} {
  const handle: DocumentFileIo & { written: { path: string; text: string } | null } = {
    written: null,
    pickOpenPath: async () => "/tmp/doc.yaml",
    pickSavePath: async () => "/tmp/out.yaml",
    readText: async () => content,
    writeText: async (path, text) => {
      handle.written = { path, text };
    },
  };
  return handle;
}

describe("openDocument", () => {
  it("asks the user when recognition is ambiguous and never defaults an app id", async () => {
    const calls: string[] = [];
    const transport: ProtocolTransport = {
      async request<T>(path: string): Promise<T> {
        calls.push(path);
        if (path === "/api/documents/recognize") {
          const result: RecognitionResult = {
            ambiguity_threshold: 0.15,
            candidates: [candidate("mockapp", 0.55), candidate("other", 0.5)],
          };
          return result as T;
        }
        throw new Error(`unexpected ${path}`);
      },
    };
    const chooseApp = vi.fn().mockResolvedValue(null);
    const result = await openDocument({
      transport,
      io: io(),
      chooser: { chooseApp },
    });
    expect(chooseApp).toHaveBeenCalledOnce();
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.reason).toBe("ambiguous-cancelled");
    expect(calls).toEqual(["/api/documents/recognize"]);
    expect(calls.some((path) => path.includes("tifem"))).toBe(false);
  });

  it("does not open zero candidates as a hardcoded application", async () => {
    const calls: string[] = [];
    const transport: ProtocolTransport = {
      async request<T>(path: string): Promise<T> {
        calls.push(path);
        if (path === "/api/documents/recognize") {
          const result: RecognitionResult = { candidates: [], ambiguity_threshold: 0.15 };
          return result as T;
        }
        throw new Error(`unexpected ${path}`);
      },
    };
    const result = await openDocument({ transport, io: io() });
    expect(result.ok).toBe(false);
    if (!result.ok) expect(result.reason).toBe("unrecognized");
    expect(calls).toEqual(["/api/documents/recognize"]);
    expect(JSON.stringify(calls)).not.toContain("tifem");
  });

  it("parses and evaluates the chosen mockapp id", async () => {
    const calls: string[] = [];
    const bodies: unknown[] = [];
    const authored = { name: "opened-demo" };
    const transport: ProtocolTransport = {
      async request<T>(path: string, body?: unknown): Promise<T> {
        calls.push(path);
        bodies.push(body);
        if (path === "/api/documents/recognize") {
          return {
            ambiguity_threshold: 0.15,
            candidates: [candidate("mockapp", 0.9)],
          } as RecognitionResult as T;
        }
        if (path === "/api/apps/mockapp/documents/parse") {
          const parsed: ParseResult = {
            ok: true,
            document: envelope("mockapp", authored),
            diagnostics: [],
          };
          return parsed as T;
        }
        if (path === "/api/apps/mockapp/documents/evaluate") {
          const doc = (body as { document: { authored: unknown } }).document;
          expect(doc.authored).toEqual(authored);
          const evaluation: EvaluationResult = {
            valid: true,
            diagnostics: [],
            suggested_fixes: [],
            ui_state: [],
            document: envelope("mockapp", { name: "should-not-win" }),
          };
          return evaluation as T;
        }
        throw new Error(`unexpected ${path}`);
      },
    };
    const result = await openDocument({ transport, io: io() });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.document.appId).toBe("mockapp");
      expect(result.document.authored).toEqual(authored);
      expect(result.document.sourcePath).toBe("/tmp/doc.yaml");
      expect(result.document.source?.path).toBe("doc.yaml");
    }
    expect(calls).toEqual([
      "/api/documents/recognize",
      "/api/apps/mockapp/documents/parse",
      "/api/apps/mockapp/documents/evaluate",
    ]);
    expect(calls.some((path) => path.includes("/api/yaml"))).toBe(false);
    expect(bodies).not.toContainEqual(
      expect.objectContaining({ source: expect.objectContaining({ path: "/tmp/doc.yaml" }) })
    );
    expect(bodies[0]).toEqual(
      expect.objectContaining({ source: expect.objectContaining({ path: "doc.yaml" }) })
    );
    expect(bodies[1]).toEqual(
      expect.objectContaining({ source: expect.objectContaining({ path: "doc.yaml" }) })
    );
  });
});

describe("saveDocument", () => {
  it("calls provider render and writes RenderResult.text verbatim", async () => {
    const calls: string[] = [];
    const renderedText = "name: from-provider\nphysics: {}\n";
    const files = io();
    const transport: ProtocolTransport = {
      async request<T>(path: string): Promise<T> {
        calls.push(path);
        if (path === "/api/apps/mockapp/documents/render") {
          const rendered: RenderResult = {
            format: "yaml",
            lossless: true,
            profile: "canonical",
            provider_revision: "rev-1",
            text: renderedText,
            warnings: [],
          };
          return rendered as T;
        }
        throw new Error(`unexpected ${path}`);
      },
    };
    const document = {
      ...createEmptyDocument(),
      appId: "mockapp",
      schemaId: "mock.schema",
      authored: { name: "demo" },
    };
    const result = await saveDocument(document, { transport, io: files });
    expect(result.ok).toBe(true);
    if (result.ok) {
      expect(result.text).toBe(renderedText);
      expect(result.path).toBe("/tmp/out.yaml");
      expect(result.document.sourcePath).toBe("/tmp/out.yaml");
      expect(result.document.source?.path).toBe("/tmp/out.yaml");
      // Without a service that reads folders, only the name leaves Studio.
      expect(envelopeForService(result.document).source?.path).toBe("out.yaml");
    }
    expect(files.written?.text).toBe(renderedText);
    expect(calls).toEqual(["/api/apps/mockapp/documents/render"]);
    expect(calls.some((path) => path.includes("/api/yaml"))).toBe(false);
  });
});

describe("a document that the application refuses", () => {
  const finding = { code: "x", severity: "error", pointer: "/materials/0", message: "PF_model is missing" };

  it("is not written, and the user learns which field is at fault", async () => {
    const files = io();
    const body = { code: "document_refused", message: "The document was refused.", details: { diagnostics: [finding] } };
    const transport: ProtocolTransport = {
      request: () => Promise.reject(new ApiRequestError({ status: 422, body, message: "API 422" })),
    };
    const result = await saveDocument({ ...createEmptyDocument(), appId: "mockapp", authored: {} }, { transport, io: files });
    expect(result).toMatchObject({ ok: false, message: "The document was refused. (/materials/0: PF_model is missing)" });
    expect(files.written).toBeNull();
  });

  it("names the reason when a file cannot be read", async () => {
    const transport: ProtocolTransport = {
      async request<T>(path: string): Promise<T> {
        if (path === "/api/documents/recognize") return { ambiguity_threshold: 0.15, candidates: [candidate("mockapp", 0.9)] } as T;
        return { ok: false, document: null, diagnostics: [{ ...finding, pointer: "", message: "line 3 repeats the key 'grid'" }] } as T;
      },
    };
    const result = await openDocument({ transport, io: io() });
    expect(result).toMatchObject({ ok: false, reason: "parse-failed", message: expect.stringContaining("line 3 repeats the key") });
  });
});
