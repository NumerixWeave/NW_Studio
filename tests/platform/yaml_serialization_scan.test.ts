import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SRC = resolve(ROOT, "src");

const YAML_DUMP = [
  "js-yaml",
  "YAML.stringify",
  "yaml.dump",
  "dumpYaml",
  "stringifyYaml",
];

function walk(dir: string, files: string[] = []): string[] {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) {
      walk(full, files);
      continue;
    }
    if (full.endsWith(".ts") || full.endsWith(".js") || full.endsWith(".mjs")) {
      files.push(full);
    }
  }
  return files;
}

describe("application YAML serialization scan", () => {
  it("does not serialize application YAML in src/", () => {
    const hits: string[] = [];
    for (const file of walk(SRC)) {
      const text = readFileSync(file, "utf8");
      const rel = relative(ROOT, file);
      if (rel.endsWith("api.generated.ts")) continue;
      for (const token of YAML_DUMP) {
        if (text.includes(token)) hits.push(`${rel}: ${token}`);
      }
      if (text.includes("/api/yaml/load") || text.includes("/api/yaml/save")) {
        hits.push(`${rel}: yaml overlay route`);
      }
    }
    expect(hits).toEqual([]);
  });
});
