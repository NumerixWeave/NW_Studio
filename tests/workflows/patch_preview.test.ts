import { describe, expect, it } from "vitest";
import {
  applyPreviewedPatch,
  previewDocumentPatch,
  previewJsonPatch,
  PatchPreviewError,
  renderPatchPreview,
  seedBodyToPatch,
} from "../../src/platform/patch_preview.ts";
import { storeWith } from "./helpers.ts";

describe("patch preview and conflicts", () => {
  it("does not mutate authored JSON while previewing", () => {
    const documents = storeWith({ mode: "demo", count: 1 });
    const before = documents.getState();
    const preview = previewDocumentPatch(before, [
      { op: "replace", path: "/mode", value: "verification" },
    ]);
    expect(documents.getState()).toBe(before);
    expect(before.authored).toEqual({ mode: "demo", count: 1 });
    expect(preview.nextAuthored).toEqual({ mode: "verification", count: 1 });
    expect(preview.canApply).toBe(true);
  });

  it("lists overwrite conflicts on dirty documents without blocking after preview", () => {
    const documents = storeWith({ mode: "demo" }, { dirty: true, revision: 4 });
    const preview = previewDocumentPatch(documents.getState(), [
      { op: "replace", path: "/mode", value: "verification" },
    ]);
    expect(preview.conflicts.map((item) => item.reason)).toEqual(["overwrite"]);
    expect(preview.conflicts[0]?.blocking).toBe(false);
    expect(preview.canApply).toBe(true);
    expect(documents.getState().authored).toEqual({ mode: "demo" });
    applyPreviewedPatch(documents, preview);
    expect(documents.getState().authored).toEqual({ mode: "verification" });
  });

  it("blocks apply when a test operation fails", () => {
    const documents = storeWith({ mode: "demo" });
    const preview = previewDocumentPatch(documents.getState(), [
      { op: "test", path: "/mode", value: "verification" },
      { op: "replace", path: "/mode", value: "other" },
    ]);
    expect(preview.canApply).toBe(false);
    expect(preview.nextAuthored).toBeNull();
    expect(preview.conflicts[0]?.reason).toBe("test-failed");
    expect(() => applyPreviewedPatch(documents, preview)).toThrow(PatchPreviewError);
    expect(documents.getState().authored).toEqual({ mode: "demo" });
  });

  it("blocks apply when the preview is stale relative to DocumentStore", () => {
    const documents = storeWith({ mode: "demo" }, { revision: 1 });
    const preview = previewDocumentPatch(documents.getState(), [
      { op: "replace", path: "/mode", value: "verification" },
    ]);
    documents.dispatch({
      type: "patch",
      ops: [{ op: "replace", path: "/mode", value: "other" }],
    });
    expect(() => applyPreviewedPatch(documents, preview)).toThrow(/stale preview/);
    expect(documents.getState().authored).toEqual({ mode: "other" });
  });

  it("renders a user-visible preview before apply", () => {
    const documents = storeWith({ mode: "demo" });
    const preview = previewJsonPatch(
      documents.getState().authored,
      [{ op: "replace", path: "/mode", value: "verification" }],
      { revision: documents.getState().revision }
    );
    const host = document.createElement("div");
    let applied = false;
    renderPatchPreview(preview, host, {
      onApply: (confirmed) => {
        applyPreviewedPatch(documents, confirmed);
        applied = true;
      },
    });
    expect(host.querySelector("[data-patch-preview]")).not.toBeNull();
    expect(host.querySelector("[data-patch-preview-changes]")?.textContent).toMatch(/mode/);
    expect(documents.getState().authored).toEqual({ mode: "demo" });
    host.querySelector<HTMLButtonElement>("[data-patch-preview-apply]")?.click();
    expect(applied).toBe(true);
    expect(documents.getState().authored).toEqual({ mode: "verification" });
  });

  it("turns template and workflow seed bodies into JSON Patch", () => {
    expect(seedBodyToPatch({ kind: "document", document: { mode: "demo" } })).toEqual([
      { op: "replace", path: "", value: { mode: "demo" } },
    ]);
    expect(
      seedBodyToPatch({
        kind: "patch",
        patch: [{ op: "add", path: "/mode", value: "demo" }],
      })
    ).toEqual([{ op: "add", path: "/mode", value: "demo" }]);
  });
});
