import { describe, expect, it } from "vitest";

import { cardWords } from "../../src/workflows/agent_words.ts";

const steel = { name: "steel", elastic: { E: 210e9, nu: 0.3 } };
const copper = { name: "copper", elastic: { E: 120e9, nu: 0.34 } };

const rowsOf = (patch: unknown[], authored?: unknown): string[] =>
  words(patch, authored).rows.map(({ name, before, after }) => `${name}: ${before} > ${after}`);
const words = (patch: unknown[], authored?: unknown) =>
  cardWords({ tool: "case_patch", file: "/c/a.yaml", arguments: { patch }, opens: [] }, "", (pointer) => pointer, authored);

describe("the words of a request", () => {
  it("name the value that is different in a replaced block", () => {
    const patch = [{ op: "replace", path: "/materials/0", value: { ...steel, elastic: { E: 2.1e9, nu: 0.3 } } }];
    expect(rowsOf(patch, { materials: [steel] })).toEqual(["/materials/0/elastic/E: 210000000000 > 2100000000"]);
  });

  it("are about the case after all steps", () => {
    const patch = [
      { op: "remove", path: "/materials/0" },
      { op: "replace", path: "/materials/0/elastic/E", value: 1 },
    ];
    const found = rowsOf(patch, { materials: [steel, copper] });
    expect(found).toContain("/materials/0/name: steel > copper");
    expect(found).toContain("/materials/0/elastic/E: 210000000000 > 1");
    expect(found).toContain("/materials/1/elastic/E: 120000000000 > not set");
    const twice = [1, 2].map((value) => ({ op: "replace", path: "/n", value }));
    expect(rowsOf(twice, { n: 0 })).toEqual(["/n: 0 > 2"]);
  });

  it("show an inserted block with everything in it", () => {
    const patch = [{ op: "add", path: "/materials/0", value: { name: "gold", elastic: { E: 78e9 } } }];
    expect(rowsOf(patch, { materials: [steel] })).toEqual([
      "/materials/0/name: not set > gold",
      "/materials/0/elastic/E: not set > 78000000000",
    ]);
  });

  it("show a block that takes the place of a value", () => {
    const patch = [{ op: "replace", path: "/load", value: { kind: "ramp" } }];
    expect(rowsOf(patch, { load: 3 })).toEqual(["/load: 3 > a block", "/load/kind: not set > ramp"]);
  });

  it("warn when something is not shown in full", () => {
    const long = words([{ op: "add", path: "/x", value: "a".repeat(5000) }], {});
    expect(long.warning).toContain("shown in part");
    const many = words([{ op: "add", path: "/x", value: Array.from({ length: 300 }, (_, i) => ({ i })) }], {});
    expect(many.warning).toContain("not all of them");
  });

  it("say when the steps do not fit the case, and show them as written without a case", () => {
    const patch = [{ op: "remove", path: "/gone/0" }, { op: "add", path: "/n", value: 1 }];
    expect(words(patch, {}).warning).toContain("cannot work out");
    expect(rowsOf(patch)).toEqual(["/gone/0:  > removed", "/n:  > 1"]);
    expect(words(patch).warning).toBe("");
  });
});
