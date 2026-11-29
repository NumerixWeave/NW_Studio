import { spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const GENERATED = resolve(ROOT, "src/platform/api.generated.ts");

describe("generated protocol client", () => {
  it("is a DO-NOT-EDIT protocol types file without app configuration models", () => {
    const generated = readFileSync(GENERATED, "utf8");
    expect(generated).toContain("DO NOT EDIT");
    expect(generated).toContain("HealthResponse");
    expect(generated).toContain("SystemMetadataResponse");
    expect(generated).toContain("ErrorEnvelope");
    expect(generated).toContain("AppInventory");
    expect(generated).toContain("SemanticVersion");
    expect(generated).not.toMatch(/tifem|tifft|tipf|SimConfig/i);
  });

  it("passes the generated-client static check script", () => {
    const result = spawnSync(
      process.execPath,
      [resolve(ROOT, "scripts/check_generated_client.mjs")],
      { encoding: "utf8", cwd: ROOT }
    );
    expect(result.status, result.stdout + result.stderr).toBe(0);
  });

  it("fails byte comparison after deliberate drift without touching the checkout", () => {
    const before = readFileSync(GENERATED);
    const temporaryRoot = mkdtempSync(resolve(tmpdir(), "nw-studio-client-test-"));
    const drifted = resolve(temporaryRoot, "api.generated.ts");
    try {
      copyFileSync(GENERATED, drifted);
      appendFileSync(drifted, "// deliberate drift\n", "utf8");
      const result = spawnSync(
        process.execPath,
        [resolve(ROOT, "scripts/check_generated_client.mjs"), "--generated", drifted],
        { encoding: "utf8", cwd: ROOT }
      );
      expect(result.status, result.stdout + result.stderr).toBe(1);
      expect(result.stderr).toContain("byte drift");
      expect(readFileSync(GENERATED)).toEqual(before);
    } finally {
      rmSync(temporaryRoot, { recursive: true, force: true });
    }
  });
});
