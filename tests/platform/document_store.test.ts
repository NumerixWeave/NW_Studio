import { describe, expect, it } from "vitest";
import type { EvaluationResult, MigrationResult } from "../../src/platform/api.generated.ts";
import {
  createDocumentStore,
  createEmptyDocument,
  reduceDocument,
  type SimulationDocument,
} from "../../src/platform/document_store.ts";

function envelopeAuthored(authored: unknown) {
  return {
    app_id: "mockapp",
    schema_id: "mock.schema",
    schema_version: { major: 1, minor: 0, patch: 0 },
    authored,
    normalized: { normalized: true },
    provider_revision: "rev-1",
    source: null,
  };
}

function sample(authored: unknown = { name: "keep-me" }): SimulationDocument {
  return {
    ...createEmptyDocument(),
    appId: "mockapp",
    schemaId: "mock.schema",
    schemaVersion: { major: 1, minor: 0, patch: 0 },
    authored,
    providerRevision: "rev-0",
  };
}

describe("document reducer immutability", () => {
  it("clones on replace, patch, and close", () => {
    const store = createDocumentStore();
    const first = store.dispatch({ type: "replace", document: sample({ a: 1 }) });
    const prev = store.getState();
    expect(prev).toBe(first);

    const next = store.dispatch({
      type: "patch",
      ops: [{ op: "replace", path: "/a", value: 2 }],
    });
    expect(next).not.toBe(prev);
    expect(prev.authored).toEqual({ a: 1 });
    expect(next.authored).toEqual({ a: 2 });
    expect(next.dirty).toBe(true);

    const closed = store.dispatch({ type: "close" });
    expect(closed.appId).toBeNull();
    expect(closed.authored).toEqual({});
    expect(closed.mesh).toBeNull();
    expect(next.authored).toEqual({ a: 2 });
  });

  it("evaluate does not rewrite authored", () => {
    const before = sample({ name: "keep-me", extra: ["x"] });
    const result: EvaluationResult = {
      valid: false,
      diagnostics: [
        {
          code: "schema",
          message: "missing field",
          pointer: "/name",
          normalized_pointer: null,
          severity: "error",
          source: "schema",
          span: null,
          fixes: [],
        },
      ],
      suggested_fixes: [],
      ui_state: [],
      document: envelopeAuthored({ name: "rewritten-by-provider" }),
    };
    const after = reduceDocument(before, { type: "evaluate", result });
    expect(after.authored).toEqual({ name: "keep-me", extra: ["x"] });
    expect(after.authored).not.toBe(before.authored);
    expect(after.normalized).toEqual({ normalized: true });
    expect(after.valid).toBe(false);
    expect(after.diagnostics).toHaveLength(1);
    expect(after.evaluationRevision).toBe(before.evaluationRevision + 1);
  });

  it("supports add/remove/replace/test and rejects copy/move", () => {
    let state = sample({ items: ["a"], flag: true });
    state = reduceDocument(state, {
      type: "patch",
      ops: [
        { op: "test", path: "/flag", value: true },
        { op: "add", path: "/items/-", value: "b" },
        { op: "replace", path: "/items/0", value: "A" },
        { op: "remove", path: "/flag" },
      ],
    });
    expect(state.authored).toEqual({ items: ["A", "b"] });

    expect(() =>
      reduceDocument(state, {
        type: "patch",
        ops: [{ op: "copy", path: "/items/0", from: "/items/1" } as never],
      })
    ).toThrow(/unsupported JSON Patch op/);
  });

  it("migrate can rewrite authored; unsupported does not", () => {
    const before = sample({ v: 1 });
    const unsupported: MigrationResult = {
      document: null,
      error: null,
      from_app_id: "mockapp",
      from_version: { major: 1, minor: 0, patch: 0 },
      identity_change_reason: "",
      lossless: true,
      outcome: "unsupported",
      patch: null,
      to_app_id: "mockapp",
      to_version: { major: 2, minor: 0, patch: 0 },
      warnings: [],
    };
    const same = reduceDocument(before, { type: "migrate", result: unsupported });
    expect(same.authored).toEqual({ v: 1 });
    expect(same.migration?.outcome).toBe("unsupported");

    const migrated: MigrationResult = {
      ...unsupported,
      outcome: "migrated",
      document: envelopeAuthored({ v: 2 }),
    };
    const after = reduceDocument(before, { type: "migrate", result: migrated });
    expect(after.authored).toEqual({ v: 2 });
    expect(after.dirty).toBe(true);
  });
});
