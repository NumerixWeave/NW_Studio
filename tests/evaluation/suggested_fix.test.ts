import { afterEach, describe, expect, it } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import {
  applySuggestedFix,
  FixPreviewError,
  formatFixPreview,
  previewSuggestedFix,
} from "../../src/platform/fix_controller.ts";
import { createEvaluationController, type EvaluationTransport } from "../../src/platform/evaluation_controller.ts";
import { renderUnifiedIssues } from "../../src/inspector/issues_tab.ts";
import { diagnostic, evaluationResult, sampleDocument, suggestedFix } from "./helpers.ts";
import { unifyDiagnostics } from "../../src/platform/field_state.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("suggested-fix preview", () => {
  it("previews JSON Patch operations and applies only through DocumentStore", async () => {
    const store = createDocumentStore(
      sampleDocument({ physics: { mechanics: { formulation: "updated_lagrangian" } } })
    );
    const fix = suggestedFix(
      "Use total Lagrangian",
      [{ op: "replace", path: "/physics/mechanics/formulation", value: "total_lagrangian" }],
      { description: "updated_lagrangian is not planned yet" }
    );
    const beforeRevision = store.getState().revision;
    const preview = previewSuggestedFix(store.getState(), fix);
    expect(preview.entries).toHaveLength(1);
    expect(preview.entries[0]?.from).toBe("updated_lagrangian");
    expect(preview.entries[0]?.to).toBe("total_lagrangian");
    expect(formatFixPreview(preview)).toContain("updated_lagrangian");
    expect(store.getState().authored).toEqual({
      physics: { mechanics: { formulation: "updated_lagrangian" } },
    });

    let evaluated = 0;
    const transport: EvaluationTransport = {
      async request<T>(): Promise<T> {
        evaluated += 1;
        return evaluationResult({ valid: true }) as T;
      },
    };
    const evaluation = createEvaluationController({
      store,
      transport,
      debounceMs: 0,
      observeStore: false,
    });
    const after = applySuggestedFix(store, preview);
    expect(after.authored).toEqual({ physics: { mechanics: { formulation: "total_lagrangian" } } });
    expect(after.revision).toBeGreaterThan(beforeRevision);
    expect(after.dirty).toBe(true);
    await evaluation.evaluateNow();
    expect(evaluated).toBe(1);
    expect(store.getState().evaluationRevision).toBeGreaterThan(0);
    evaluation.dispose();
  });

  it("refuses a stale preview instead of mutating silently", () => {
    const store = createDocumentStore(sampleDocument({ flag: true }));
    const fix = suggestedFix("Clear flag", [{ op: "remove", path: "/flag" }]);
    const preview = previewSuggestedFix(store.getState(), fix);
    store.dispatch({ type: "patch", ops: [{ op: "replace", path: "/flag", value: false }] });
    expect(() => applySuggestedFix(store, preview)).toThrow(FixPreviewError);
    expect(store.getState().authored).toEqual({ flag: false });
  });

  it("renders a visible preview in the diagnostic inspector before apply", () => {
    const store = createDocumentStore(sampleDocument({ mode: "bad" }));
    const fix = suggestedFix("Set mode", [{ op: "replace", path: "/mode", value: "ok" }]);
    const container = document.createElement("div");
    document.body.appendChild(container);
    renderUnifiedIssues(
      unifyDiagnostics([
        diagnostic({
          message: "mode is unsupported",
          pointer: "/mode",
          source: "provider",
          details: { kind: "support" },
          fixes: [fix],
        }),
      ]),
      [fix],
      container,
      { store, formRoot: document.body }
    );
    const previewBtn = container.querySelector<HTMLButtonElement>("button")!;
    expect(previewBtn.textContent).toBe("Preview fix");
    previewBtn.click();
    const preview = container.querySelector<HTMLPreElement>("[data-fix-preview]")!;
    expect(preview.hidden).toBe(false);
    expect(preview.textContent).toContain("/mode");
    expect(store.getState().authored).toEqual({ mode: "bad" });
    const apply = Array.from(container.querySelectorAll("button")).find(
      (button) => button.textContent === "Apply fix"
    )!;
    apply.click();
    expect(store.getState().authored).toEqual({ mode: "ok" });
  });
});
