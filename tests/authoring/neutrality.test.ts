import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const APP_ID = /\b(tifem|tifft|tipf)\b/i;
const APP_BRANCH = /\b(app(?:Id|_id)?|engine)\s*===?\s*['"`](tifem|tifft|tipf)['"`]/i;

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) {
      walk(full, files);
      continue;
    }
    if (full.endsWith(".ts") || full.endsWith(".js") || full.endsWith(".css")) files.push(full);
  }
  return files;
}

describe("authoring runtime app-id neutrality", () => {
  it("contains no TiFEM/TiFFT/TiPF branches in src/authoring or src/shell", () => {
    const hits: string[] = [];
    for (const dir of ["src/authoring", "src/shell"]) {
      for (const file of walk(resolve(ROOT, dir))) {
        const rel = relative(ROOT, file);
        const text = readFileSync(file, "utf8");
        if (APP_ID.test(text) || APP_BRANCH.test(text)) {
          hits.push(rel);
        }
      }
    }
    expect(hits).toEqual([]);
  });
});
