#!/usr/bin/env node
/**
 * Fail if Studio source depends on a sibling NumerixWeave checkout or adds a
 * FastAPI/capability-server implementation.
 */
import { readdirSync, readFileSync, statSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const SCAN_FILES = [
  "package.json",
  "pnpm-lock.yaml",
  "pnpm-workspace.yaml",
  "src-tauri/Cargo.toml",
  "src-tauri/Cargo.lock",
];

const SCAN_ROOTS = [
  "src",
  "src-tauri/src",
  "src-tauri/tests",
  "tests",
  "scripts",
  ".github",
];

const SKIP_DIR_NAMES = new Set([
  ".git",
  "node_modules",
  "dist",
  "bundles",
  "target",
  "gen",
  ".orchestra",
]);

const FILE_DEP = /file:\s*['"]?(?:\.\.\/)+[^'"\s]*NumerixWeave/i;
const APPS_SRC = /NumerixWeave\/apps\/[^/\s"'`]+\/src/i;
const FASTAPI = /(?:from\s+fastapi\s+import|import\s+fastapi\b|FastAPI\s*\()/;
const PROVIDER_SOURCE = /(?:from\s+nw_capabilities\b|import\s+nw_capabilities\b|numerixweave\.capability_providers)/;
const APP_ID = /["'](?:tifem|tifft|tipf)["']/i;
const CONDITIONAL = /\b(?:if|else\s+if|switch|case)\b|\?|&&|\|\|/;
const GENERIC_ROOTS = ["src/platform", "src/authoring", "src/schema", "src/widgets", "src/shell"];
const PROVIDER_SOURCE_ROOTS = ["src", "src-tauri/src", "scripts"];
const GATE_SCENARIOS = [
  "tests/scenarios/provider_onboarding.test.ts",
  "tests/scenarios/tifem_live_provider.test.ts",
];
const SOURCE_RUNTIME_IMPORT = /(?:from\s+|import\s*\()["']\.\.\/\.\.\/src\//;

function walk(dir, files = []) {
  for (const entry of readdirSync(dir)) {
    if (SKIP_DIR_NAMES.has(entry)) continue;
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      walk(full, files);
      continue;
    }
    files.push(full);
  }
  return files;
}

const targets = new Set(SCAN_FILES.map((rel) => resolve(ROOT, rel)));
for (const rel of SCAN_ROOTS) {
  const dir = resolve(ROOT, rel);
  try {
    if (statSync(dir).isDirectory()) walk(dir).forEach((file) => targets.add(file));
  } catch {
    // Optional roots (e.g. missing .github in a sparse checkout) are skipped.
  }
}

const failures = [];
for (const file of targets) {
  let text;
  try {
    text = readFileSync(file, "utf8");
  } catch {
    continue;
  }
  const rel = relative(ROOT, file);
  if (FILE_DEP.test(text)) {
    failures.push(`${rel}: sibling file: NumerixWeave dependency`);
  }
  if (APPS_SRC.test(text)) {
    failures.push(`${rel}: NumerixWeave apps/*/src read`);
  }
  if (file.endsWith(".py") && FASTAPI.test(text)) {
    failures.push(`${rel}: FastAPI server source is not allowed in Studio`);
  }
  if (
    file.endsWith(".py") &&
    PROVIDER_SOURCE_ROOTS.some((root) => rel === root || rel.startsWith(`${root}/`)) &&
    PROVIDER_SOURCE.test(text)
  ) {
    failures.push(`${rel}: copied capability-provider source is not allowed in Studio`);
  }
  if (GENERIC_ROOTS.some((root) => rel === root || rel.startsWith(`${root}/`))) {
    for (const [index, line] of text.split(/\r?\n/).entries()) {
      if (APP_ID.test(line) && CONDITIONAL.test(line)) {
        failures.push(`${rel}:${index + 1}: app-id branch in generic Studio source`);
      }
    }
  }
  if (GATE_SCENARIOS.includes(rel) && SOURCE_RUNTIME_IMPORT.test(text)) {
    failures.push(`${rel}: certification scenario imports Studio source instead of the built gate artifact`);
  }
}

try {
  const tracked = execFileSync("git", ["ls-files", "--stage"], {
    cwd: ROOT,
    encoding: "utf8",
  });
  for (const line of tracked.split(/\r?\n/)) {
    if (line.startsWith("160000 ")) {
      failures.push(`${line.split("\t")[1] ?? "unknown"}: git submodules are not allowed in Studio`);
    }
  }
} catch (error) {
  failures.push(`unable to inspect tracked files for submodules: ${error instanceof Error ? error.message : error}`);
}

if (failures.length > 0) {
  console.error("source-import scan failed:");
  for (const failure of failures) console.error(`  ${failure}`);
  process.exit(1);
}

console.log("source-import scan passed");
