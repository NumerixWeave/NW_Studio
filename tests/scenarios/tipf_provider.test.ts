/** Provider payload smoke: no source import or app-specific rendering branch. */

import { afterEach, describe, expect, it } from "vitest";
import { renderAuthoringPage } from "../../src/authoring/block_renderer.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import type { AuthoringPage } from "../../src/authoring/authoring_types.ts";

afterEach(() => {
  document.body.replaceChildren();
});

const PAGE: AuthoringPage = {
  id: "boundary-conditions",
  title: "Boundary Conditions",
  description: "Provider-owned face policies.",
  visible_when: null,
  actions: [],
  blocks: [
    {
      id: "field-policies",
      title: "Field policies",
      description: "",
      exposure: "essential",
      visible_when: null,
      completion: [],
      kind: "field-group",
      fallback: "mandatory",
      fields: [
        {
          pointer: "/bc/fields",
          label: "Boundary policies",
          description: "A model supplies the field and face vocabulary.",
          exposure: "essential",
          catalog_id: "tipf.boundary-fields",
          visible_when: null,
          enabled_when: null,
          widget: {
            name: "face-policy",
            major: 1,
            fallback: "optional",
            extras: {
              dimensionPointer: "/grid/dims",
              faceCatalogsByDimension: { "3": "tipf.faces.3d" },
              policyCatalogId: "tipf.boundary-kinds",
              policyKindProperty: "kind",
              componentValueProperty: "value",
              preserveUnknownFields: true,
              preserveInactiveFaces: true,
            },
          },
        },
      ],
    },
  ],
};

describe("TiPF provider-shaped Studio scenario", () => {
  it("renders the schema-v2 mixed-boundary policy without a fallback widget", () => {
    const host = document.createElement("main");
    document.body.appendChild(host);
    const documentData = {
      grid: { dims: 3 },
      bc: {
        fields: {
          phis: {
            x_min: { kind: "dirichlet", value: [1] },
            x_max: { kind: "dirichlet", value: [0] },
            y_min: { kind: "neumann" },
            y_max: { kind: "neumann" },
            z_min: { kind: "neumann" },
            z_max: { kind: "neumann" },
          },
        },
      },
    };
    const binding = renderAuthoringPage(PAGE, host, {
      document: documentData,
      widgets: createWidgetRegistry(),
      catalogs: [
        { id: "tipf.boundary-fields", entries: [{ label: "Order parameter", value: "phis" }] },
        {
          id: "tipf.faces.3d",
          entries: [
            { label: "X minimum", value: "x_min" }, { label: "X maximum", value: "x_max" },
            { label: "Y minimum", value: "y_min" }, { label: "Y maximum", value: "y_max" },
            { label: "Z minimum", value: "z_min" }, { label: "Z maximum", value: "z_max" },
          ],
        },
        {
          id: "tipf.boundary-kinds",
          entries: [
            { label: "Periodic", value: "periodic" }, { label: "Neumann", value: "neumann" },
            { label: "Dirichlet", value: "dirichlet" },
          ],
        },
      ],
      onFieldChange() {},
    });

    expect(host.querySelector("[data-widget-id='face-policy@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-fallback]")).toBeNull();
    expect(host.querySelectorAll("[data-face-policy-face]")).toHaveLength(6);
    expect(host.querySelector<HTMLInputElement>("[aria-label='phis x_min value']")?.value).toBe("1");
    binding.destroy();
  });
});
