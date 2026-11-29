import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { createWorkflowState, workflowIdFromProvider } from "../../src/authoring/workflow_state.ts";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const APP_ID = /\b(tifem|tifft|tipf|elastic_mechanics)\b/i;

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      walk(full, files);
      continue;
    }
    if (full.endsWith(".ts") || full.endsWith(".css")) files.push(full);
  }
  return files;
}

describe("provider recognition of workflows", () => {
  it("accepts only provider-supplied workflow ids", () => {
    const workflows = createWorkflowState([]);
    expect(
      workflows.setRecognizedFromProvider({ matched_workflow_id: "author-and-run" })
    ).toBe("author-and-run");
    expect(workflowIdFromProvider({ workflow_id: "from-provider" })).toBe("from-provider");
    expect(workflowIdFromProvider({ workflow: { id: "nested" } })).toBe("nested");
  });

  it("does not infer a workflow from authored document content", () => {
    expect(
      workflowIdFromProvider({
        physics: { mechanics: { analysis_type: "quasi_static" } },
        name: "elastic smoke",
      })
    ).toBeNull();
    expect(workflowIdFromProvider({ authored: { mode: "demo" } })).toBeNull();
  });

  it("keeps catalog, template, patch, and generic workflow modules app-neutral", () => {
    const hits: string[] = [];
    for (const rel of [
      "src/platform/catalog_store.ts",
      "src/platform/template_store.ts",
      "src/platform/patch_preview.ts",
      "src/authoring/workflow_picker.ts",
      "src/authoring/workflow_state.ts",
    ]) {
      const text = readFileSync(resolve(ROOT, rel), "utf8");
      if (APP_ID.test(text)) hits.push(rel);
    }
    for (const file of walk(resolve(ROOT, "src/authoring"))) {
      const rel = relative(ROOT, file);
      const text = readFileSync(file, "utf8");
      if (APP_ID.test(text)) hits.push(rel);
    }
    expect(hits).toEqual([]);
  });
});
