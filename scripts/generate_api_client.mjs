#!/usr/bin/env node
/**
 * Generate shared capability-protocol TypeScript types from the pinned OpenAPI
 * artifact. Types only — no runtime client, no per-app configuration models.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import openapiTS, { astToString } from "openapi-typescript";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SPEC_PATH = resolve(ROOT, "protocol/openapi-v1.json");
const FORBIDDEN = /tifem|tifft|tipf|SimConfig/i;

const BANNER = `/**
 * DO NOT EDIT.
 *
 * Generated from protocol/openapi-v1.json by scripts/generate_api_client.mjs.
 * Shared NumerixWeave capability-protocol types only. Re-run \`pnpm generate:api\`.
 */

`;

function fail(message) {
  console.error(message);
  process.exit(1);
}

function outputPath(args) {
  if (args.length === 0) {
    return resolve(ROOT, "src/platform/api.generated.ts");
  }
  if (args.length !== 2 || args[0] !== "--output" || !args[1]) {
    fail("usage: generate_api_client.mjs [--output <path>]");
  }
  return resolve(args[1]);
}

const OUT_PATH = outputPath(process.argv.slice(2));

const specText = readFileSync(SPEC_PATH, "utf8");
if (FORBIDDEN.test(specText)) {
  fail(`${SPEC_PATH} contains forbidden app configuration names (tifem|tifft|tipf|SimConfig)`);
}

const spec = JSON.parse(specText);
const ast = await openapiTS(spec, {
  alphabetize: true,
  rootTypes: true,
  rootTypesNoSchemaPrefix: true,
  silent: true,
});
const generated = astToString(ast);
const contents = `${BANNER}${generated.trimEnd()}\n`;
if (FORBIDDEN.test(contents)) {
  fail("generated client contains forbidden app configuration names (tifem|tifft|tipf|SimConfig)");
}

writeFileSync(OUT_PATH, contents, "utf8");
console.log(`wrote ${OUT_PATH}`);
