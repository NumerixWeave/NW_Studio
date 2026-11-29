import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const WIDGET_SRC = resolve(ROOT, "src/widgets");
const APP_ID = /\b(tifem|tifft|tipf|SimConfig)\b/i;

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) walk(full, files);
    else if (full.endsWith(".ts") || full.endsWith(".css")) files.push(full);
  }
  return files;
}

describe("widget registry has no app-id branches", () => {
  it("does not mention tifem/tifft/tipf in src/widgets", () => {
    const hits: string[] = [];
    for (const file of walk(WIDGET_SRC)) {
      const text = readFileSync(file, "utf8");
      if (APP_ID.test(text)) hits.push(relative(ROOT, file));
    }
    expect(hits).toEqual([]);
  });
});
