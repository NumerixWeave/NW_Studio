import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SCHEMA_SRC = resolve(ROOT, "src/schema");

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) walk(full, files);
    else if (full.endsWith(".ts")) files.push(full);
  }
  return files;
}

describe("schema editor has no app-id branches", () => {
  it("does not mention tifem/tifft/tipf or appId in src/schema", () => {
    const hits: string[] = [];
    for (const file of walk(SCHEMA_SRC)) {
      const text = readFileSync(file, "utf8");
      const rel = relative(ROOT, file);
      if (/\b(tifem|tifft|tipf|SimConfig|appId|app_id)\b/i.test(text)) {
        hits.push(rel);
      }
    }
    expect(hits).toEqual([]);
  });
});
