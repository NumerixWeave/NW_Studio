import { afterEach, describe, expect, it } from "vitest";
import { renderAuthoringPage } from "../../src/authoring/block_renderer.ts";
import type { AuthoringBlock } from "../../src/authoring/authoring_types.ts";
import { renderSchemaEditor } from "../../src/schema/schema_editor.ts";
import { projectFieldState, projectOptionState } from "../../src/platform/field_state.ts";
import { uiField } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

const UI_STATE = [
  uiField("/physics/mechanics/formulation", {
    reason: "",
    options: [
      {
        value: "updated_lagrangian",
        available: false,
        state: "unsupported",
        reason: "not planned yet",
        kind: "disabled",
        source: "owner product policy",
      },
      { value: "total_lagrangian", available: true, state: "supported" },
    ],
  }),
  uiField("/solver/kind", {
    enabled: false,
    read_only: true,
    state: "experimental",
    maturity: "experimental",
    reason: "experimental solver path",
    recovery_hints: [{ action: "use_stable", message: "Prefer the stable implicit solver." }],
  }),
  uiField("/hidden", { visible: false, state: "unavailable", reason: "omitted from this workflow" }),
];

describe("field/option state fixtures", () => {
  it("projects visibility, enabled, read-only, options, maturity, and reason without app rules", () => {
    const formulation = projectFieldState(UI_STATE, "/physics/mechanics/formulation");
    expect(formulation.visible).toBe(true);
    expect(formulation.enabled).toBe(true);
    const ul = projectOptionState(UI_STATE, "/physics/mechanics/formulation", "updated_lagrangian");
    expect(ul.kind).toBe("disabled");
    expect(ul.available).toBe(false);
    expect(ul.reason).toBe("not planned yet");
    expect(ul.source).toBe("owner product policy");
    expect(projectOptionState(UI_STATE, "/physics/mechanics/formulation", "total_lagrangian").kind).toBe(
      "enabled"
    );

    const solver = projectFieldState(UI_STATE, "/solver/kind");
    expect(solver.enabled).toBe(false);
    expect(solver.readOnly).toBe(true);
    expect(solver.maturity).toBe("experimental");
    expect(solver.reason).toBe("experimental solver path");
    expect(solver.recoveryHints[0]?.action).toBe("use_stable");

    expect(projectFieldState(UI_STATE, "/hidden").visible).toBe(false);
    expect(projectOptionState(UI_STATE, "/missing", "x").kind).toBe("enabled");
  });

  it("applies provider option state onto guided catalog controls", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const block: AuthoringBlock = {
      id: "physics",
      kind: "field-group",
      title: "Physics",
      description: "",
      exposure: "essential",
      visible_when: null,
      fallback: "optional",
      fields: [
        {
          pointer: "/physics/mechanics/formulation",
          label: "Formulation",
          description: "",
          exposure: "essential",
          catalog_id: "formulations",
          widget: null,
          visible_when: null,
          enabled_when: null,
        },
        {
          pointer: "/hidden",
          label: "Hidden",
          description: "",
          exposure: "essential",
          catalog_id: "",
          widget: null,
          visible_when: null,
          enabled_when: null,
        },
      ],
      completion: [],
    };
    renderAuthoringPage(
      {
        id: "physics",
        title: "Physics",
        description: "",
        blocks: [block],
        actions: [],
        visible_when: null,
      },
      host,
      {
        document: { physics: { mechanics: { formulation: "total_lagrangian" } } },
        uiState: UI_STATE,
        catalogs: [
          {
            id: "formulations",
            entries: [
              { label: "Total Lagrangian", value: "total_lagrangian", available: true },
              { label: "Updated Lagrangian", value: "updated_lagrangian", available: true },
            ],
          },
        ],
        onFieldChange: () => undefined,
      }
    );
    const select = host.querySelector<HTMLSelectElement>(
      '[data-pointer="/physics/mechanics/formulation"]'
    );
    expect(select).toBeTruthy();
    const ul = Array.from(select!.options).find((option) => option.value === "updated_lagrangian")!;
    expect(ul.disabled).toBe(true);
    expect(ul.getAttribute("data-option-item-state")).toBe("disabled");
    expect(ul.textContent).toContain("not planned yet");
    expect(host.querySelector('[data-authoring-field="/hidden"]')).toBeNull();
  });

  it("projects read-only and option availability onto the complete schema editor", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    renderSchemaEditor({
      schema: {
        type: "object",
        properties: {
          solver: {
            type: "object",
            properties: {
              kind: { type: "string", enum: ["implicit", "explicit"] },
            },
          },
          physics: {
            type: "object",
            properties: {
              mechanics: {
                type: "object",
                properties: {
                  formulation: {
                    type: "string",
                    enum: ["total_lagrangian", "updated_lagrangian"],
                  },
                },
              },
            },
          },
        },
      },
      document: {
        solver: { kind: "implicit" },
        physics: { mechanics: { formulation: "total_lagrangian" } },
      },
      container,
      uiState: UI_STATE,
    });
    const solver = container.querySelector<HTMLInputElement>('[data-pointer="/solver/kind"]')!;
    expect(solver.disabled).toBe(true);
    expect(container.querySelector('[data-schema-field="/solver/kind"]')?.getAttribute("data-field-maturity")).toBe(
      "experimental"
    );
    expect(container.textContent).toContain("experimental solver path");
    const formulation = container.querySelector<HTMLSelectElement>(
      '[data-pointer="/physics/mechanics/formulation"]'
    )!;
    const ul = Array.from(formulation.options).find((option) =>
      option.value.includes("updated_lagrangian")
    )!;
    expect(ul.disabled).toBe(true);
    expect(ul.getAttribute("data-option-item-state")).toBe("disabled");
  });
});
