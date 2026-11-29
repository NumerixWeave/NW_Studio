import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SHELL = readFileSync(resolve(ROOT, "src/workflows/workflow_shell.ts"), "utf8");
const ADAPTER = readFileSync(resolve(ROOT, "src/workflows/no_profile_steps_adapter.ts"), "utf8");

describe("no-profile fixed-step boundary", () => {
  it("keeps the generic shell free of fixed step imports and switches", () => {
    expect(SHELL).toContain("renderNoProfileWorkflowStep");
    expect(SHELL).not.toMatch(/\.\/steps\//);
    expect(SHELL).not.toMatch(/switch\s*\(state\.currentStep\)/);
    expect(ADAPTER).toMatch(/\.\/steps\//);
  });
});
