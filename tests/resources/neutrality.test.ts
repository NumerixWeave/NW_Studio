import { readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const RESOURCE_SRC = [
  resolve(ROOT, "src/platform/resource_store.ts"),
  resolve(ROOT, "src/platform/resource_controller.ts"),
  resolve(ROOT, "src/platform/file_filters.ts"),
  resolve(ROOT, "src/platform/path_privacy.ts"),
  resolve(ROOT, "src/widgets/builtin/resource_reference.ts"),
  resolve(ROOT, "src/widgets/builtin/resource_picker.ts"),
  resolve(ROOT, "src/widgets/builtin/resource_inspector.ts"),
];

const FORBIDDEN = [
  "meshio",
  "node_sets",
  "volume_tags",
  "element_type",
  "MeshFacts",
  "/api/mesh",
  "parseMesh",
  "vtk",
];

describe("resource modules stay provider-neutral", () => {
  it("does not parse mesh/voxel files or special-case FEM facts", () => {
    const hits: string[] = [];
    for (const file of RESOURCE_SRC) {
      const text = readFileSync(file, "utf8");
      const rel = relative(ROOT, file);
      for (const token of FORBIDDEN) {
        if (text.includes(token)) hits.push(`${rel}: ${token}`);
      }
    }
    expect(hits).toEqual([]);
  });
});
