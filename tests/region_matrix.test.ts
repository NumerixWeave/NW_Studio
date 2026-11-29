/**
 * Unit tests for region coverage, the volume-tag matrix and stale volume tags.
 */

import { describe, it, expect, vi } from "vitest";

// mesh_picker imports tauri.ts; mock the Tauri modules it pulls in.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import {
  checkRegionCoverage,
  renderRegionMatrix,
  type MaterialEntry,
} from "../src/region_matrix.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("coverage_ok", () => {
  it("every tag assigned to exactly one material → ok=true, empty arrays", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 2] },
      { id: "air", regions: [3] },
    ];
    const volumeTags = [1, 2, 3];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(true);
    expect(result.unassigned).toEqual([]);
    expect(result.doubly_assigned).toEqual([]);
    expect(result.stale).toEqual([]);
  });
});

describe("coverage_unassigned", () => {
  it("tag 0 missing from all materials → ok=false, unassigned=[0]", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 2] },
    ];
    const volumeTags = [0, 1, 2];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(false);
    expect(result.unassigned).toEqual([0]);
    expect(result.doubly_assigned).toEqual([]);
    expect(result.stale).toEqual([]);
  });
});

describe("coverage_double", () => {
  it("tag 0 in two materials → ok=false, doubly_assigned=[0]", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [0, 1] },
      { id: "air", regions: [0, 2] },
    ];
    const volumeTags = [0, 1, 2];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(false);
    expect(result.unassigned).toEqual([]);
    expect(result.doubly_assigned).toEqual([0]);
    expect(result.stale).toEqual([]);
  });
});

describe("renderRegionMatrix_no_mesh", () => {
  it("renders a nudge when volumeTags is empty", () => {
    const container = mount();
    renderRegionMatrix([], [], container, vi.fn());
    const nudge = container.querySelector("[data-coverage='no-mesh']");
    expect(nudge).not.toBeNull();
    expect(nudge!.textContent).toContain("Load a mesh");
  });
});

describe("renderRegionMatrix_assignment_wiring", () => {
  it("changing a tag owner updates exactly one material and triggers onChange", () => {
    const steel: MaterialEntry = { id: "steel", regions: [] };
    const air: MaterialEntry = { id: "air", regions: [1] };
    const volumeTags = [1, 2];
    const onChange = vi.fn();

    const container = mount();
    renderRegionMatrix([steel, air], volumeTags, container, onChange);

    const select = container.querySelector<HTMLSelectElement>(
      '[data-region-assignment="1"]'
    )!;
    expect(select.value).toBe("air");
    expect(select.getAttribute("data-material")).toBe("air");

    select.value = "steel";
    select.dispatchEvent(new Event("change"));
    expect(steel.regions).toContain(1);
    expect(air.regions).not.toContain(1);
    expect(onChange).toHaveBeenCalledTimes(1);

    const rerendered = mount();
    renderRegionMatrix([steel, air], volumeTags, rerendered, onChange);
    const persisted = rerendered.querySelector<HTMLSelectElement>('[data-region-assignment="1"]')!;
    expect(persisted.value).toBe("steel");
    persisted.value = "";
    persisted.dispatchEvent(new Event("change"));
    expect(steel.regions).not.toContain(1);
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it("resolves a selected material by stable id after the material array is reordered", () => {
    const steel: MaterialEntry = { id: "steel", regions: [] };
    const air: MaterialEntry = { id: "air", regions: [1] };
    const materials = [steel, air];
    const container = mount();
    renderRegionMatrix(materials, [1], container, vi.fn());

    const select = container.querySelector<HTMLSelectElement>(
      '[data-region-assignment="1"]'
    )!;
    materials.reverse();
    select.value = "steel";
    select.dispatchEvent(new Event("change"));

    expect(steel.regions).toEqual([1]);
    expect(air.regions).toEqual([]);
  });

  it("surfaces an overlap as an explicit invalid state that can be resolved", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1] },
      { id: "air", regions: [1] },
    ];
    const container = mount();
    renderRegionMatrix(materials, [1], container, vi.fn());

    const row = container.querySelector<HTMLElement>('[data-region-row="1"]')!;
    const select = row.querySelector<HTMLSelectElement>("select")!;
    expect(row.dataset["assignmentState"]).toBe("overlap");
    expect(select.value).toBe("__overlap__");
    expect(select.getAttribute("aria-invalid")).toBe("true");

    select.value = "air";
    select.dispatchEvent(new Event("change"));
    expect(materials[0].regions).toEqual([]);
    expect(materials[1].regions).toEqual([1]);
  });

  it("filters a large volume-tag table without removing persisted rows", () => {
    const tags = Array.from({ length: 80 }, (_, index) => index + 1);
    const container = mount();
    renderRegionMatrix([{ id: "steel", regions: tags }], tags, container, vi.fn());

    const search = container.querySelector<HTMLInputElement>('input[type="search"]')!;
    search.value = "80";
    search.dispatchEvent(new Event("input"));
    expect(container.querySelectorAll("[data-region-row]")).toHaveLength(80);
    expect(container.querySelector<HTMLElement>('[data-region-row="1"]')!.hidden).toBe(true);
    expect(container.querySelector<HTMLElement>('[data-region-row="80"]')!.hidden).toBe(false);
  });
});

describe("stale_tag_detected", () => {
  it("material region not in volumeTags is reported in stale[] and sets ok=false", () => {
    // volumeTags = [1, 2]; steel claims tag 99 which is absent from the mesh.
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
      { id: "air", regions: [2] },
    ];
    const volumeTags = [1, 2];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(false);
    expect(result.stale).toEqual([99]);
    expect(result.unassigned).toEqual([]);
    expect(result.doubly_assigned).toEqual([]);
  });

  it("multiple stale tags are sorted and deduplicated", () => {
    // Both materials claim stale tags; tag 5 is claimed by both (still stale).
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 50, 5] },
      { id: "air", regions: [2, 5] },
    ];
    const volumeTags = [1, 2];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(false);
    expect(result.stale).toEqual([5, 50]);
    expect(result.unassigned).toEqual([]);
    expect(result.doubly_assigned).toEqual([]);
  });
});

describe("stale_surfaced_in_matrix", () => {
  it("emits a data-stale-tag row for each stale owner", () => {
    // steel claims tag 99 which is NOT in volumeTags=[1, 2].
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
      { id: "air", regions: [2] },
    ];
    const volumeTags = [1, 2];

    const container = mount();
    renderRegionMatrix(materials, volumeTags, container, vi.fn());

    const staleRow = container.querySelector<HTMLElement>(
      '[data-stale-tag="99"][data-material="steel"]'
    );
    expect(staleRow).not.toBeNull();
    expect(staleRow!.textContent).toContain("Volume 99");
    expect(container.querySelector("[data-stale-assignments]")!.textContent).toContain(
      "absent from the loaded mesh"
    );
  });

  it("removing a stale assignment updates state and the coverage badge", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
      { id: "air", regions: [2] },
    ];
    const volumeTags = [1, 2];

    const container = mount();
    renderRegionMatrix(materials, volumeTags, container, vi.fn());

    const onChange = vi.fn();
    const fresh = mount();
    renderRegionMatrix(materials, volumeTags, fresh, onChange);
    fresh.querySelector<HTMLButtonElement>('[data-stale-tag="99"] button')!.click();
    expect(materials[0].regions).toEqual([1]);
    expect(onChange).toHaveBeenCalledWith(materials);
    expect(fresh.querySelector<HTMLElement>("#region-matrix-badge")!.hidden).toBe(true);
  });

  it("the coverage badge includes a stale clause", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
      { id: "air", regions: [2] },
    ];
    const volumeTags = [1, 2];

    const container = mount();
    renderRegionMatrix(materials, volumeTags, container, vi.fn());

    const badge = container.querySelector<HTMLElement>("#region-matrix-badge")!;
    expect(badge).not.toBeNull();
    expect(badge.hidden).toBe(false);
    expect(badge.getAttribute("data-coverage")).toBe("error");
    expect(badge.textContent).toContain("stale: 99");
  });

  it("stable selectors data-widget, data-material, data-tag are unaffected by stale columns", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
    ];
    const volumeTags = [1];

    const container = mount();
    renderRegionMatrix(materials, volumeTags, container, vi.fn());

    const table = container.querySelector('[data-widget="region-matrix"]');
    expect(table).not.toBeNull();

    const normal = container.querySelector<HTMLSelectElement>(
      '[data-region-assignment="1"][data-material="steel"][data-tag="1"]'
    )!;
    expect(normal).not.toBeNull();
    expect(normal.hasAttribute("data-stale-tag")).toBe(false);
  });
});

describe("no_mesh_still_ok", () => {
  it("empty volumeTags returns ok=true and empty stale[]", () => {
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [1, 99] },
    ];
    const volumeTags: number[] = [];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(true);
    expect(result.stale).toEqual([]);
    expect(result.unassigned).toEqual([]);
    expect(result.doubly_assigned).toEqual([]);
  });
});

describe("coverage_combined_failures", () => {
  it("stale + unassigned + doubly_assigned can all be non-empty simultaneously", () => {
    // Tag 1 unassigned, tag 2 doubly assigned, tag 99 stale.
    const materials: MaterialEntry[] = [
      { id: "steel", regions: [2, 99] },
      { id: "air", regions: [2, 3] },
    ];
    const volumeTags = [1, 2, 3];

    const result = checkRegionCoverage(materials, volumeTags);

    expect(result.ok).toBe(false);
    expect(result.unassigned).toEqual([1]);
    expect(result.doubly_assigned).toEqual([2]);
    expect(result.stale).toEqual([99]);
  });
});
