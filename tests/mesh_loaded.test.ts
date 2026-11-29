/**
 * Loading a mesh writes the resolved path into the DocumentStore authored tree.
 */

import { describe, it, expect, vi, beforeEach } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));

import { wireOnce, _resetWiredForTest, getDocumentSnapshot } from "../src/main.ts";
import type { MeshFacts } from "../src/types.ts";

const FACTS: MeshFacts = {
  path: "/abs/checkout/examples/fem/demos/00_elastic_smoke/meshes/block.inp",
  element_type: "hex8",
  volume_tags: [0],
  node_sets: ["top", "bottom"],
  warnings: [],
};

describe("nw:mesh-loaded wiring", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    _resetWiredForTest();
    document.body.innerHTML = `<span id="header-status"></span><span id="footer-status"></span>`;
  });

  it("writes the resolved mesh path into authored.mesh.file and stashes facts", async () => {
    await wireOnce();
    document.dispatchEvent(new CustomEvent<MeshFacts>("nw:mesh-loaded", { detail: FACTS }));

    const snapshot = getDocumentSnapshot();
    expect(snapshot.mesh).toEqual(FACTS);
    const mesh = (snapshot.authored as { mesh?: Record<string, unknown> }).mesh;
    expect(mesh?.["file"]).toBe(FACTS.path);
    expect(mesh?.["element_type"]).toBe(FACTS.element_type);
  });
});
