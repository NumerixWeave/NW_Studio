/**
 * Unit tests for src/region_binding.ts: rebinding a boundary-condition
 * `region` input to a select over the mesh's node sets.
 */

import { describe, it, expect, afterEach, vi } from "vitest";

import {
  bindRegionFields,
  isBcRegionPath,
} from "../src/region_binding.ts";
import type { MeshFacts } from "../src/types.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

function bcInput(dataPath: string, value = ""): HTMLInputElement {
  const input = document.createElement("input");
  input.type = "text";
  input.setAttribute("data-path", dataPath);
  input.id = `field--${dataPath}`;
  input.value = value;
  return input;
}

function facts(nodeSets: string[]): MeshFacts {
  return {
    path: "/tmp/mesh.inp",
    element_type: "hex8",
    volume_tags: [1, 2],
    node_sets: nodeSets,
    warnings: [],
  };
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("is_bc_region_path_matcher", () => {
  it("matches boundary_conditions region paths only", () => {
    expect(isBcRegionPath("boundary_conditions/0/region")).toBe(true);
    expect(isBcRegionPath("boundary_conditions/2/Dirichlet/region")).toBe(true);
    expect(isBcRegionPath("materials/0/regions")).toBe(false);
    expect(isBcRegionPath("boundary_conditions/0/value")).toBe(false);
    expect(isBcRegionPath("loading/region")).toBe(false);
    expect(isBcRegionPath("region")).toBe(false);
  });
});

describe("bind_bc_region_input_to_select_over_node_sets", () => {
  it("converts a BC region input into a select populated from node_sets", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region"));

    const n = bindRegionFields(facts(["left", "right", "top"]), container);
    expect(n).toBe(1);

    const sel = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/0/region"]'
    )!;
    expect(sel.tagName).toBe("SELECT");
    expect([...sel.options].map((o) => o.value)).toEqual(["", "left", "right", "top"]);
    expect(sel.value).toBe("");
    expect(sel.getAttribute("data-target-domain")).toBe("node-set");
  });
});

describe("preserves_existing_valid_value", () => {
  it("keeps the current value selected when it is a valid node set", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region", "right"));

    bindRegionFields(facts(["left", "right", "top"]), container);

    const sel = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/0/region"]'
    )!;
    expect(sel.value).toBe("right");
    expect(sel.querySelector("[data-stale-region]")).toBeNull();
  });
});

describe("keeps_data_path_stable", () => {
  it("preserves the data-path and id on the replacement select", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/1/region", "left"));

    bindRegionFields(facts(["left", "right"]), container);

    // The exact same data-path still resolves (applyErrors / click-to-focus).
    const sel = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/1/region"]'
    )!;
    expect(sel).toBeTruthy();
    expect(sel.id).toBe("field--boundary_conditions/1/region");
    expect(container.querySelectorAll('[data-path="boundary_conditions/1/region"]').length).toBe(1);
  });
});

describe("stale_value_offered_as_marked_option", () => {
  it("offers a non-mesh current value as a marked, still-selected option", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region", "typo_set"));

    bindRegionFields(facts(["left", "right"]), container);

    const sel = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/0/region"]'
    )!;
    const stale = sel.querySelector<HTMLOptionElement>("[data-stale-region]")!;
    expect(stale).toBeTruthy();
    expect(stale.value).toBe("typo_set");
    expect(stale.textContent).toContain("not in mesh");
    expect(sel.value).toBe("typo_set");
    expect(sel.getAttribute("aria-invalid")).toBe("true");
  });
});

describe("non_bc_region_fields_untouched", () => {
  it("leaves materials regions and unrelated fields as plain inputs", () => {
    const container = mount();
    container.appendChild(bcInput("materials/0/regions", "1"));
    container.appendChild(bcInput("solver/tol", "1e-6"));

    const n = bindRegionFields(facts(["left", "right"]), container);
    expect(n).toBe(0);

    expect(
      container.querySelector('[data-path="materials/0/regions"]')!.tagName
    ).toBe("INPUT");
    expect(
      container.querySelector('[data-path="solver/tol"]')!.tagName
    ).toBe("INPUT");
  });
});

describe("rebind_is_idempotent_and_refreshes_options", () => {
  it("re-running with a new mesh refreshes the options in place", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region", "left"));

    bindRegionFields(facts(["left", "right"]), container);
    const n = bindRegionFields(facts(["a", "b", "left"]), container);
    expect(n).toBe(1);

    const all = container.querySelectorAll('[data-path="boundary_conditions/0/region"]');
    expect(all.length).toBe(1);

    const sel = all[0] as HTMLSelectElement;
    expect(sel.tagName).toBe("SELECT");
    // Options reflect the SECOND mesh; the prior value "left" is preserved.
    expect([...sel.options].map((o) => o.value)).toEqual(["", "a", "b", "left"]);
    expect(sel.value).toBe("left");
  });
});

describe("empty_node_set_domain", () => {
  it("keeps an unset field explicit and disabled when the mesh has no node sets", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region"));

    bindRegionFields(facts([]), container);

    const select = container.querySelector<HTMLSelectElement>("select")!;
    expect(select.disabled).toBe(true);
    expect(select.value).toBe("");
    expect(select.options[0].textContent).toContain("No node sets");
  });
});

describe("change_fires_onChange_with_path_and_value", () => {
  it("dispatches onChange(dataPath, value) when the select changes", () => {
    const container = mount();
    container.appendChild(bcInput("boundary_conditions/0/region", "left"));

    const onChange = vi.fn();
    bindRegionFields(facts(["left", "right"]), container, onChange);

    const sel = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/0/region"]'
    )!;
    sel.value = "right";
    sel.dispatchEvent(new Event("change"));

    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("boundary_conditions/0/region", "right");
  });
});
