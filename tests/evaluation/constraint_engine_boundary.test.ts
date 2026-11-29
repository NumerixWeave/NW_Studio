import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SRC = resolve(ROOT, "src");

const ALLOWLIST = new Set([
  "src/workflows/constraint_engine.ts",
  "src/workflows/patch.ts",
]);

const FORBIDDEN = [
  'from "./constraint_engine.ts"',
  "from '../constraint_engine.ts'",
  'from "../constraint_engine.ts"',
  "from '../../workflows/constraint_engine.ts'",
  'from "../../workflows/constraint_engine.ts"',
  "createConstraintEngine(",
  "fetchConstraints(",
];

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      walk(full, files);
      continue;
    }
    if (full.endsWith(".ts")) files.push(full);
  }
  return files;
}

describe("constraint-engine call-site boundary", () => {
  it("keeps createConstraintEngine and fetchConstraints out of production call sites", () => {
    const hits: string[] = [];
    for (const file of walk(SRC)) {
      const rel = relative(ROOT, file).replaceAll("\\", "/");
      if (ALLOWLIST.has(rel)) continue;
      const text = readFileSync(file, "utf8");
      for (const token of FORBIDDEN) {
        if (text.includes(token)) hits.push(`${rel}: ${token}`);
      }
    }
    expect(hits).toEqual([]);
  });
});
