#!/usr/bin/env node
/**
 * Fail if the generated protocol client is missing, drifted, or contains
 * per-app configuration types.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const FORBIDDEN = /tifem|tifft|tipf|SimConfig/i;

function generatedPath(args) {
  if (args.length === 0) {
    return resolve(ROOT, "src/platform/api.generated.ts");
  }
  if (args.length !== 2 || args[0] !== "--generated" || !args[1]) {
    console.error("usage: check_generated_client.mjs [--generated <path>]");
    process.exit(1);
  }
  return resolve(args[1]);
}

const GENERATED = generatedPath(process.argv.slice(2));

const temporaryRoot = mkdtempSync(resolve(tmpdir(), "nw-studio-generated-client-"));
const regeneratedPath = resolve(temporaryRoot, "api.generated.ts");
try {
  const generation = spawnSync(
    process.execPath,
    [resolve(ROOT, "scripts/generate_api_client.mjs"), "--output", regeneratedPath],
    { cwd: ROOT, encoding: "utf8" }
  );
  if (generation.status !== 0) {
    console.error(generation.stdout + generation.stderr);
    process.exitCode = 1;
  } else if (!readFileSync(GENERATED).equals(readFileSync(regeneratedPath))) {
    console.error(`${GENERATED} has byte drift; run pnpm generate:api`);
    process.exitCode = 1;
  }
} finally {
  rmSync(temporaryRoot, { recursive: true, force: true });
}

if (process.exitCode) {
  process.exit(process.exitCode);
}

const generated = readFileSync(GENERATED, "utf8");
if (!generated.includes("DO NOT EDIT")) {
  console.error(`${GENERATED} is missing the DO-NOT-EDIT banner`);
  process.exit(1);
}
if (FORBIDDEN.test(generated)) {
  console.error(`${GENERATED} contains forbidden app configuration names`);
  process.exit(1);
}

const required = [
  "HealthResponse",
  "SystemMetadataResponse",
  "ErrorEnvelope",
  "AppInventory",
  "SemanticVersion",
];
for (const name of required) {
  if (!generated.includes(name)) {
    console.error(`${GENERATED} is missing protocol type ${name}`);
    process.exit(1);
  }
}

console.log("generated client check passed");
