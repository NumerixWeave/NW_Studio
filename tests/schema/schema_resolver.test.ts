import { describe, expect, it, vi } from "vitest";
import {
  findUnsupportedMandatory,
  isRemoteRef,
  resolveSchema,
} from "../../src/schema/schema_resolver.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";

describe("schema_resolver", () => {
  it("resolves local $ref / $defs and allOf without fetching", () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const root: JsonSchema = {
      $id: "https://numerixweave.invalid/schemas/mockapp/case",
      $defs: {
        mesh: {
          type: "object",
          properties: { path: { type: "string" } },
        },
      },
      properties: {
        mesh: { $ref: "#/$defs/mesh", description: "case mesh" },
      },
    };
    const resolved = resolveSchema(root, { $ref: "#/$defs/mesh", description: "case mesh" }, {
      schemaPointer: "/properties/mesh",
    });
    expect(resolved.issues).toEqual([]);
    expect(resolved.schema).toMatchObject({
      type: "object",
      description: "case mesh",
      properties: { path: { type: "string" } },
    });
    expect(isRemoteRef("https://example.invalid/other.json", root.$id as string)).toBe(true);
    expect(isRemoteRef("#/$defs/mesh", root.$id as string)).toBe(false);
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
  });

  it("does not fetch remote $ref and reports a compatibility issue", () => {
    const fetchSpy = vi.spyOn(globalThis, "fetch");
    const root: JsonSchema = {
      properties: {
        other: { $ref: "https://example.invalid/schema.json#/$defs/x" },
      },
    };
    const resolved = resolveSchema(root, root.properties!.other as JsonSchema, {
      schemaPointer: "/properties/other",
    });
    expect(resolved.issues[0]?.keyword).toBe("$ref");
    expect(resolved.issues[0]?.message).toMatch(/not fetched/i);
    expect(fetchSpy).not.toHaveBeenCalled();
    fetchSpy.mockRestore();
  });

  it("detects unstructured cyclic $ref chains", () => {
    const root: JsonSchema = {
      $defs: {
        a: { $ref: "#/$defs/b" },
        b: { $ref: "#/$defs/a" },
      },
      $ref: "#/$defs/a",
    };
    const resolved = resolveSchema(root, root, { schemaPointer: "" });
    expect(resolved.issues.some((issue) => /Cyclic \$ref/.test(issue.message))).toBe(true);
  });

  it("flags recursive structured $ref without treating it as a fatal cycle", () => {
    const node: JsonSchema = {
      type: "object",
      properties: {
        v: { type: "number" },
        next: { $ref: "#/$defs/node" },
      },
    };
    const root: JsonSchema = { $defs: { node }, $ref: "#/$defs/node" };
    const child = resolveSchema(root, { $ref: "#/$defs/node" }, {
      schemaPointer: "/$defs/node/properties/next",
      refStack: ["/$defs/node"],
    });
    expect(child.recursive).toBe(true);
    expect(child.issues).toEqual([]);
    expect(child.schema).toMatchObject({ type: "object" });
  });

  it("collects unsupported mandatory constructs across the graph", () => {
    const root: JsonSchema = {
      type: "object",
      properties: {
        flagged: { if: { const: 1 }, then: { type: "string" } },
      },
    };
    const issues = findUnsupportedMandatory(root);
    expect(issues.some((issue) => issue.keyword === "if")).toBe(true);
  });
});
