#!/usr/bin/env node
/** Build Studio first, then prove a provider can appear without rebuilding it. */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const pnpm = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
const artifact = resolve(root, "dist-gate/generic-client.js");

run(["build"]);
run(["build:gate-client"]);
const builtDigest = digest(artifact);
run(["exec", "vitest", "run", "tests/scenarios/provider_onboarding.test.ts"], {
  STUDIO_REQUIRE_BUILT_ARTIFACT: "1",
  STUDIO_GATE_ARTIFACT: "dist-gate/generic-client.js",
});
const exercisedDigest = digest(artifact);
if (exercisedDigest !== builtDigest) {
  throw new Error("generic-client gate artifact changed after provider installation");
}
run(["check:source-imports"]);
console.log(`provider-onboarding gate passed: immutable generic client ${builtDigest}`);

function run(args, extraEnvironment = {}) {
  const result = spawnSync(pnpm, args, {
    cwd: root,
    env: { ...process.env, ...extraEnvironment },
    stdio: "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

function digest(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}
