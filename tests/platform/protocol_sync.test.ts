import { spawnSync } from "node:child_process";
import { appendFileSync, copyFileSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const STUDIO_PROTOCOL = resolve(ROOT, "protocol/openapi-v1.json");
const CHECK = resolve(ROOT, "scripts/check_protocol_sync.mjs");
const CI_WORKFLOW = resolve(ROOT, ".github/workflows/ci.yml");
const TEST_ENV = { ...process.env };
delete TEST_ENV.NUMERIXWEAVE_OPENAPI;

function runCheck(args: string[], env: NodeJS.ProcessEnv = TEST_ENV) {
  return spawnSync(process.execPath, [CHECK, ...args], { encoding: "utf8", cwd: ROOT, env });
}

describe("cross-repository protocol sync guard", () => {
  it("fails closed without one valid explicit authoritative input", () => {
    const missing = runCheck([]);
    expect(missing.status).toBe(1);
    expect(missing.stderr).toContain("--authoritative");

    const invalid = runCheck(["--authoritative", resolve(ROOT, "does-not-exist.json")]);
    expect(invalid.status).toBe(1);
    expect(invalid.stderr).toContain("unavailable");

    const relative = runCheck(["--authoritative", "protocol/openapi-v1.json"]);
    expect(relative.status).toBe(1);
    expect(relative.stderr).toContain("absolute path");

    const selfReference = runCheck(["--authoritative", STUDIO_PROTOCOL]);
    expect(selfReference.status).toBe(1);
    expect(selfReference.stderr).toContain("must not be Studio's protocol copy");
  });

  it("passes an equal external input and fails after deliberate byte drift", () => {
    const before = readFileSync(STUDIO_PROTOCOL);
    const temporaryRoot = mkdtempSync(resolve(tmpdir(), "nw-studio-protocol-test-"));
    const authoritative = resolve(temporaryRoot, "openapi-v1.json");
    try {
      copyFileSync(STUDIO_PROTOCOL, authoritative);
      const clean = runCheck(["--authoritative", authoritative]);
      expect(clean.status, clean.stdout + clean.stderr).toBe(0);

      appendFileSync(authoritative, "\n", "utf8");
      const drifted = runCheck(["--authoritative", authoritative]);
      expect(drifted.status, drifted.stdout + drifted.stderr).toBe(1);
      expect(drifted.stderr).toContain("differs byte-for-byte");
      expect(readFileSync(STUDIO_PROTOCOL)).toEqual(before);
    } finally {
      rmSync(temporaryRoot, { recursive: true, force: true });
    }
  });

  it("accepts an explicit authoritative input from the research-CI environment", () => {
    const temporaryRoot = mkdtempSync(resolve(tmpdir(), "nw-studio-protocol-env-test-"));
    const authoritative = resolve(temporaryRoot, "openapi-v1.json");
    try {
      copyFileSync(STUDIO_PROTOCOL, authoritative);
      const result = runCheck([], { ...process.env, NUMERIXWEAVE_OPENAPI: authoritative });
      expect(result.status, result.stdout + result.stderr).toBe(0);
      expect(result.stdout).toContain("matches the authoritative NumerixWeave OpenAPI artifact");
    } finally {
      rmSync(temporaryRoot, { recursive: true, force: true });
    }
  });

  it("keeps both protocol guards in the documented research command", () => {
    const packageJson = JSON.parse(readFileSync(resolve(ROOT, "package.json"), "utf8"));
    expect(packageJson.scripts["ci:research"]).toContain("pnpm check:api");
    expect(packageJson.scripts["ci:research"]).toContain("pnpm check:protocol-sync");
  });

  it("keeps primary CI independent and defers public compatibility to an immutable ref", () => {
    const packageJson = JSON.parse(readFileSync(resolve(ROOT, "package.json"), "utf8"));
    const primary = packageJson.scripts["ci:studio"] as string;
    const workflow = readFileSync(CI_WORKFLOW, "utf8");

    expect(primary).toContain("pnpm check:api");
    expect(primary).not.toContain("check:protocol-sync");
    expect(workflow).toContain("run: pnpm ci:studio");
    const checkedOutRepositories = [...workflow.matchAll(/^\s*repository:\s*(\S+)\s*$/gm)].map(
      (match) => match[1]
    );
    expect(checkedOutRepositories).toEqual(["NumerixWeave/NumerixWeave"]);
    expect(workflow).toContain("vars.NUMERIXWEAVE_PUBLIC_RELEASE_REF");
    expect(workflow).not.toContain("ref: nw_S_gui");
  });
});
