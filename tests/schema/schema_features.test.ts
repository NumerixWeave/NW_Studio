import { describe, expect, it } from "vitest";
import {
  SCHEMA_FEATURE_MATRIX,
  UNSUPPORTED_MANDATORY_KEYWORDS,
  classifySchema,
  collectUnsupportedKeywords,
} from "../../src/schema/schema_features.ts";

describe("schema feature matrix", () => {
  it("lists the 2020-12 constructs the complete editor must decide on", () => {
    const keywords = SCHEMA_FEATURE_MATRIX.map((entry) => entry.keyword);
    for (const required of [
      "$ref",
      "$defs",
      "properties",
      "items",
      "prefixItems",
      "additionalProperties",
      "enum",
      "const",
      "oneOf",
      "anyOf",
      "discriminator",
      "nullable",
      "readOnly",
      "deprecated",
      "default",
      "description",
    ]) {
      expect(keywords).toContain(required);
    }
    for (const banned of [
      "$dynamicRef",
      "unevaluatedProperties",
      "unevaluatedItems",
      "if",
      "then",
      "else",
      "not",
      "contentSchema",
    ]) {
      expect(UNSUPPORTED_MANDATORY_KEYWORDS).toContain(banned);
    }
  });

  it("fails visibly on unsupported mandatory keywords instead of classifying as any/json", () => {
    const schema = {
      type: "string",
      if: { const: "x" },
      then: { minLength: 1 },
    };
    const issues = collectUnsupportedKeywords(schema, "/properties/flag");
    expect(issues.some((issue) => issue.keyword === "if")).toBe(true);
    expect(classifySchema(schema, "/properties/flag").kind).toBe("unsupported");
  });

  it("classifies maps, tuples, nullable scalars, and discriminators", () => {
    expect(
      classifySchema(
        { type: "object", additionalProperties: { type: "number" } },
        ""
      ).kind
    ).toBe("map");
    expect(
      classifySchema(
        { type: "array", prefixItems: [{ type: "number" }, { type: "number" }], items: false },
        ""
      ).kind
    ).toBe("tuple");
    const nullable = classifySchema({ type: ["string", "null"] }, "");
    expect(nullable).toMatchObject({ kind: "scalar", type: "string", nullable: true });
    const union = classifySchema(
      {
        oneOf: [{ $ref: "#/$defs/A" }, { $ref: "#/$defs/B" }],
        discriminator: { propertyName: "kind", mapping: { a: "#/$defs/A", b: "#/$defs/B" } },
      },
      ""
    );
    expect(union.kind).toBe("union");
    if (union.kind === "union") expect(union.discriminator?.propertyName).toBe("kind");
  });
});
