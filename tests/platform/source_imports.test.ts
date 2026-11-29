import { spawnSync } from "node:child_process";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

describe("source-import scan", () => {
  it("rejects sibling NumerixWeave imports and FastAPI server source", () => {
    const result = spawnSync(
      process.execPath,
      [resolve(ROOT, "scripts/check_source_imports.mjs")],
      { encoding: "utf8", cwd: ROOT }
    );
    expect(result.status, result.stdout + result.stderr).toBe(0);
  });
});
