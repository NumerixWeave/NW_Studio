// Covers the volume-tag matrix and BC region dropdowns.

import { describe, it, expect, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderRegionsBcsStep } from "../src/workflows/steps/regions_bcs_step.ts";
import { createInitialState } from "../src/workflows/workflow_store.ts";
import type { FormSpec, FormState, MeshFacts, WorkflowAppState } from "../src/workflows/workflow_types.ts";

const MESH: MeshFacts = {
  path: "/tmp/plate.msh",
  element_type: "hex8",
  volume_tags: [1, 2],
  node_sets: ["left", "right", "top"],
  warnings: [],
};

const BC_FORM_SPEC: FormSpec = {
  model: "SimConfig",
  reveals: [],
  fields: [
    {
      name: "boundary_conditions",
      type: "object",
      model: "BCConfig",
      fields: [
        {
          name: "initial_velocity",
          type: "array",
          items: { type: "object", fields: [] },
        },
        {
          name: "dirichlet",
          type: "array",
          items: {
            type: "object",
            model: "DirichletBC",
            fields: [
              {
                name: "field",
                type: "enum",
                enum: ["displacement", "velocity", "temperature", "phase_field"],
              },
              { name: "region", type: "str" },
              {
                name: "components",
                type: "array",
                nullable: true,
                items: { type: "enum", enum: ["x", "y", "z"] },
              },
              { name: "value", type: "float" },
            ],
          },
        },
        {
          name: "loads",
          type: "array",
          items: { type: "object", fields: [] },
        },
      ],
    },
  ],
};

function makeState(overrides: Partial<WorkflowAppState>): WorkflowAppState {
  return { ...createInitialState(), ...overrides };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

describe("regions_bcs_step", () => {
  it("shows a single nudge when no mesh is loaded (no half-built widgets)", () => {
    const container = mount();
    renderRegionsBcsStep(makeState({ mesh: null }), container);
    expect(container.querySelector("[data-regions-no-mesh]")).not.toBeNull();
    expect(container.querySelector("[data-regions-matrix]")).toBeNull();
    expect(container.querySelector("[data-bc-regions]")).toBeNull();
  });

  it("renders the material→region volume-tag matrix from mesh volume tags", () => {
    const container = mount();
    renderRegionsBcsStep(
      makeState({ mesh: MESH, formState: { materials: [{ name: "steel", regions: [1] }] } }),
      container
    );

    const matrix = container.querySelector("[data-regions-matrix] [data-widget='region-matrix']")!;
    expect(matrix).not.toBeNull();
    // One searchable row per volume tag, with the persisted material selected.
    expect(matrix.querySelectorAll("[data-region-row]")).toHaveLength(2);
    const tag1 = matrix.querySelector<HTMLSelectElement>("[data-region-assignment='1']")!;
    expect(tag1.getAttribute("data-material")).toBe("steel");
    expect(tag1.value).toBe("steel");
    const tag2 = matrix.querySelector<HTMLSelectElement>("[data-region-assignment='2']")!;
    expect(tag2.value).toBe("");
    expect(tag2.closest("tr")!.dataset["assignmentState"]).toBe("unassigned");
  });

  it("renders BC region node-set dropdowns populated from the mesh (rule 7)", () => {
    const container = mount();
    const onBcRegionChange = vi.fn();
    renderRegionsBcsStep(
      makeState({
        mesh: MESH,
        formState: {
          boundary_conditions: [
            { id: "fixed", region: "left" },
            { id: "legacy-clamp", region: "clamped" },
          ],
        },
      }),
      container,
      { onBcRegionChange }
    );

    const select0 = container.querySelector<HTMLSelectElement>("[data-bc-region='0']")!;
    expect(Array.from(select0.options).map((o) => o.value)).toEqual([
      "",
      "left",
      "right",
      "top",
    ]);
    expect(select0.value).toBe("left"); // preserved current value
    expect(select0.getAttribute("data-target-domain")).toBe("node-set");

    // A current region NOT in the mesh stays addressable as a visibly-stale option.
    const select1 = container.querySelector<HTMLSelectElement>("[data-bc-region='1']")!;
    const stale = select1.querySelector("[data-stale-region]")!;
    expect(stale).not.toBeNull();
    expect(stale.textContent).toContain("clamped (not in mesh)");
    expect(select1.value).toBe("clamped");
    expect(select1.getAttribute("aria-invalid")).toBe("true");
    expect(container.querySelector("[data-target-domain='volume-tag']")).not.toBeNull();
    expect(container.querySelector("[data-target-domain='node-set']")).not.toBeNull();

    // Changing a BC select reports the picked node set up.
    select0.value = "right";
    select0.dispatchEvent(new Event("change"));
    expect(onBcRegionChange).toHaveBeenCalledWith(
      { field: "id", value: "fixed" },
      "right"
    );
  });

  it("shows the available node sets when the form has no boundary conditions yet", () => {
    const container = mount();
    renderRegionsBcsStep(makeState({ mesh: MESH, formState: {} }), container);
    const empty = container.querySelector("[data-bc-empty]")!;
    expect(empty).not.toBeNull();
    expect(empty.textContent).toContain("left, right, top");
  });

  it("surfaces schema validation beside the affected boundary-condition target", () => {
    const container = mount();
    renderRegionsBcsStep(
      makeState({
        mesh: MESH,
        formState: {
          boundary_conditions: [{ name: "Fixed support", region: "left" }],
        },
        schemaValidation: {
          yaml: "",
          lessons_hits: [],
          flowtrace: null,
          errors: [
            {
              loc: ["boundary_conditions", 0, "region"],
              type: "value_error",
              msg: "target conflicts with another boundary condition",
              input: "left",
            },
          ],
        },
      }),
      container
    );

    const row = container.querySelector<HTMLElement>("[data-bc-index='0']")!;
    expect(row.dataset["uiState"]).toBe("error");
    expect(row.querySelector("[data-bc-validation='0']")!.textContent).toContain("conflicts");
    expect(row.querySelector("label")!.textContent).toBe("Fixed support");
  });

  it("creates and edits a schema-backed BC while binding its region to mesh node sets", async () => {
    const container = mount();
    const state = makeState({ mesh: MESH, formState: {}, spec: BC_FORM_SPEC });
    const onFormChange = vi.fn();
    const onBcPathChange = vi.fn((path: string, value: string) => {
      const dirichlet = (
        (state.formState.boundary_conditions as FormState).dirichlet as FormState[]
      )[0];
      if (path.endsWith("/region")) dirichlet.region = value;
    });

    renderRegionsBcsStep(state, container, { onFormChange, onBcPathChange });

    container
      .querySelector<HTMLButtonElement>(
        '[data-add-row="boundary_conditions/dirichlet"]'
      )!
      .click();
    await Promise.resolve();

    const field = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/dirichlet/0/field"]'
    )!;
    field.value = "displacement";
    field.dispatchEvent(new Event("change"));

    const region = container.querySelector<HTMLSelectElement>(
      '[data-path="boundary_conditions/dirichlet/0/region"]'
    )!;
    expect(region.getAttribute("data-region-bound")).not.toBeNull();
    expect([...region.options].map((option) => option.value)).toEqual([
      "",
      "left",
      "right",
      "top",
    ]);
    region.value = "top";
    region.dispatchEvent(new Event("change"));

    const value = container.querySelector<HTMLInputElement>(
      '[data-path="boundary_conditions/dirichlet/0/value"]'
    )!;
    value.value = "0";
    value.dispatchEvent(new Event("input"));

    const bc = ((state.formState.boundary_conditions as FormState).dirichlet as FormState[])[0];
    expect(bc).toMatchObject({ field: "displacement", region: "top", value: 0 });
    expect(onBcPathChange).toHaveBeenCalledWith(
      "boundary_conditions/dirichlet/0/region",
      "top"
    );
    expect(onFormChange).toHaveBeenCalled();
  });
});

describe("dirichlet value-per-components hint", () => {
  it("explains that one value covers all selected components", () => {
    const container = mount();
    renderRegionsBcsStep(
      makeState({ mesh: MESH, spec: BC_FORM_SPEC, formState: {} }),
      container
    );
    const hint = container.querySelector("[data-bc-value-hint]");
    expect(hint).not.toBeNull();
    expect(hint!.textContent).toContain("applies to all of its selected components");
    expect(hint!.textContent).toContain("add a separate boundary condition");
  });
});
