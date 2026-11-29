import { describe, expect, it } from "vitest";
import {
  FORBIDDEN_PAYLOAD_KEYS,
  findExecutablePayloads,
} from "../../src/authoring/payloads.ts";
import { parseAuthoringProfile } from "../../src/authoring/validate.ts";
import { interpretAuthoringProfile } from "../../src/authoring/authoring_runtime.ts";
import { MAX_CONDITION_DEPTH, MAX_CONDITION_TERMS } from "../../src/authoring/conditions.ts";
import { cloneJson, loadMockAuthoringProfile } from "./helpers.ts";

describe("executable payload rejection and bounded conditions", () => {
  it("finds executable keys and values, and ignores scientific prose", () => {
    expect(findExecutablePayloads({ label: "Mesh" })).toEqual([]);
    expect(findExecutablePayloads({ help: { html: "<b>x</b>" } })).toEqual(["/help/html"]);
    expect(findExecutablePayloads({ note: "<script>x</script>" })).toEqual(["/note"]);
    expect(findExecutablePayloads({ link: "javascript:alert(1)" })).toEqual(["/link"]);
    expect(findExecutablePayloads([{ style: ".a{}" }])).toEqual(["/0/style"]);
    expect(
      findExecutablePayloads({
        description: "Use when rtol < 1e-8 and the residual > 0 (see Belytschko et al.)",
        label: "a<b test",
      })
    ).toEqual([]);
    for (const key of ["html", "javascript", "css", "script", "shell", "command", "webview"]) {
      expect(FORBIDDEN_PAYLOAD_KEYS.has(key)).toBe(true);
    }
  });

  it("refuses a profile that smuggles markup through an extra field", () => {
    const payload = cloneJson(loadMockAuthoringProfile());
    const views = payload["views"] as Record<string, unknown>[];
    const pages = views[0]!["pages"] as Record<string, unknown>[];
    pages[0]!["css"] = ".block { color: red }";
    expect(() => parseAuthoringProfile(payload)).toThrow(/executable or presentational payload/);
    const result = interpretAuthoringProfile(payload);
    expect(result.ok).toBe(false);
    expect(result.fatal.message).toMatch(/executable or presentational payload/);
  });

  it("rejects conditions that exceed depth or width", () => {
    const tooWide = {
      op: "all_of",
      conditions: Array.from({ length: MAX_CONDITION_TERMS + 1 }, (_, i) => ({
        op: "exists",
        pointer: `/f${i}`,
      })),
    };
    const profile = cloneJson(loadMockAuthoringProfile());
    const views = profile["views"] as Record<string, unknown>[];
    const pages = views[0]!["pages"] as Record<string, unknown>[];
    pages[0]!["visible_when"] = tooWide;
    expect(() => parseAuthoringProfile(profile)).toThrow(new RegExp(`the limit is ${MAX_CONDITION_TERMS}`));

    let nested: unknown = { op: "exists", pointer: "/a" };
    for (let i = 0; i < MAX_CONDITION_DEPTH; i += 1) {
      nested = { op: "not", condition: nested };
    }
    pages[0]!["visible_when"] = nested;
    expect(() => parseAuthoringProfile(profile)).toThrow(new RegExp(`the limit is ${MAX_CONDITION_DEPTH}`));
  });
});
