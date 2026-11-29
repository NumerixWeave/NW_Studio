import { describe, expect, it } from "vitest";
import {
  escapePointerToken,
  formatPointer,
  getAtPointer,
  joinPointer,
  parsePointer,
  patchesToSet,
  unescapePointerToken,
} from "../../src/schema/schema_pointer.ts";

describe("RFC 6901 pointers", () => {
  it("escapes and unescapes ~ and / in map keys", () => {
    expect(escapePointerToken("a/b")).toBe("a~1b");
    expect(escapePointerToken("m~n")).toBe("m~0n");
    expect(unescapePointerToken("a~1b")).toBe("a/b");
    expect(formatPointer(["tags", "a/b"])).toBe("/tags/a~1b");
    expect(parsePointer("/tags/a~1b")).toEqual(["tags", "a/b"]);
    expect(joinPointer("/tags", "a/b")).toBe("/tags/a~1b");
  });

  it("treats '' and '/' as the document root", () => {
    const doc = { a: 1 };
    expect(parsePointer("")).toEqual([]);
    expect(getAtPointer(doc, "").value).toBe(doc);
    expect(getAtPointer(doc, "/").value).toBe(doc);
    expect(getAtPointer(doc, "/a")).toEqual({ exists: true, value: 1 });
  });

  it("builds add ops for missing object parents without using arrays for numeric-looking keys", () => {
    const ops = patchesToSet({}, "/mesh/path", "beam.msh");
    expect(ops).toEqual([{ op: "add", path: "/mesh", value: { path: "beam.msh" } }]);
  });
});
