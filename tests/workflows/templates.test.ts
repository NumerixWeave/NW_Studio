import { describe, expect, it } from "vitest";
import { createTemplateStore } from "../../src/platform/template_store.ts";
import { evidence, mockTemplate, storeWith } from "./helpers.ts";

describe("mock provider templates", () => {
  it("projects provider templates without Studio-owned defaults", () => {
    const store = createTemplateStore([
      mockTemplate("minimal", {
        title: "Minimal",
        evidence: [evidence("demo", "examples/mockapp/demos/01")],
        body: { kind: "document", document: { mode: "demo" } },
      }),
      mockTemplate("to-verification", {
        title: "Switch to verification",
        body: {
          kind: "patch",
          patch: [{ op: "replace", path: "/mode", value: "verification" }],
        },
      }),
    ]);
    expect(store.list().map((item) => item.id)).toEqual(["minimal", "to-verification"]);
    expect(store.get("minimal")?.applies_to.app_id).toBe("mockapp");
    expect(store.seedPatch("minimal")).toEqual([
      { op: "replace", path: "", value: { mode: "demo" } },
    ]);
  });

  it("previews a document-body template without mutating DocumentStore", () => {
    const documents = storeWith({ mode: "verification" });
    const templates = createTemplateStore([
      mockTemplate("minimal", { body: { kind: "document", document: { mode: "demo" } } }),
    ]);
    const before = documents.getState();
    const preview = templates.preview("minimal", documents);
    expect(documents.getState()).toBe(before);
    expect(documents.getState().authored).toEqual({ mode: "verification" });
    expect(preview.changes).toHaveLength(1);
    expect(preview.changes[0]?.path).toBe("");
    expect(preview.nextAuthored).toEqual({ mode: "demo" });
    expect(preview.canApply).toBe(true);

    const applied = templates.apply("minimal", documents, preview);
    expect(applied.authored).toEqual({ mode: "demo" });
    expect(applied.dirty).toBe(true);
    expect(applied.revision).toBe(before.revision + 1);
  });

  it("previews a patch-body template and only applies through DocumentStore", () => {
    const documents = storeWith({ mode: "demo" });
    const templates = createTemplateStore([
      mockTemplate("to-verification", {
        body: {
          kind: "patch",
          patch: [{ op: "replace", path: "/mode", value: "verification" }],
        },
      }),
    ]);
    const preview = templates.preview("to-verification", documents);
    expect(documents.getState().authored).toEqual({ mode: "demo" });
    expect(preview.changes[0]).toMatchObject({
      path: "/mode",
      from: "demo",
      to: "verification",
    });
    templates.apply("to-verification", documents, preview);
    expect(documents.getState().authored).toEqual({ mode: "verification" });
  });
});
