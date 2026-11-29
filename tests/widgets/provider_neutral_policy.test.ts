import { afterEach, describe, expect, it } from "vitest";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

const OPTICS_CATALOGS = [
  {
    id: "optics.faces.3d",
    entries: [
      { label: "Input aperture", value: "input" },
      { label: "Detector plane", value: "detector" },
    ],
  },
  {
    id: "optics.face-kinds",
    entries: [
      { label: "Absorbing", value: "absorbing" },
      { label: "Fixed field", value: "fixed" },
    ],
  },
] as const;

describe("provider-neutral policy widgets", () => {
  it("renders and preserves a non-simulation face policy through catalog/profile data", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    const patches: unknown[] = [];
    const handle = registry.mount(
      host,
      widgetArgs({
        ref: ref("face-policy", 1),
        document: { optical_domain: { dimensions: 3 } },
        value: {
          electric_field: {
            input: { kind: "fixed", value: [1, 0] },
            far_field: { kind: "absorbing", attenuation: 0.1 },
          },
        },
        pointer: "/boundary/policies",
        catalogs: OPTICS_CATALOGS,
        extras: {
          dimensionPointer: "/optical_domain/dimensions",
          faceCatalogsByDimension: { "3": "optics.faces.3d" },
          policyCatalogId: "optics.face-kinds",
          policyKindProperty: "kind",
          componentValueProperty: "value",
          preserveUnknownFields: true,
          preserveInactiveFaces: true,
        },
        onPatch: (ops) => patches.push(...ops),
      })
    );

    expect(host.querySelector("[data-widget-id='face-policy@1']")).not.toBeNull();
    expect(host.querySelector("[data-face-policy-field='electric_field']")).not.toBeNull();
    expect(host.querySelector("[data-face-policy-face='detector']")).not.toBeNull();
    const kind = host.querySelector<HTMLSelectElement>("[data-face-policy-face='input'] select")!;
    kind.value = "absorbing";
    kind.dispatchEvent(new Event("change"));
    expect(patches).toEqual([
      {
        op: "replace",
        path: "/boundary/policies",
        value: {
          electric_field: {
            input: { kind: "absorbing", value: [1, 0] },
            far_field: { kind: "absorbing", attenuation: 0.1 },
          },
        },
      },
    ]);
    handle.destroy();
  });

  it("edits an indexed key-value map outside the phase-field domain", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    const patches: unknown[] = [];
    const handle = registry.mount(
      host,
      widgetArgs({
        ref: ref("key-value-table", 1),
        value: { red: 650, blue: 470 },
        pointer: "/spectrometer/calibration",
        extras: { keyLabel: "Channel", valueLabel: "Wavelength" },
        onPatch: (ops) => patches.push(...ops),
      })
    );

    const value = host.querySelector<HTMLInputElement>("[data-pointer='/spectrometer/calibration/red']")!;
    value.value = "655";
    value.dispatchEvent(new Event("change"));
    expect(patches).toEqual([
      {
        op: "replace",
        path: "/spectrometer/calibration",
        value: { red: 655, blue: 470 },
      },
    ]);
    handle.destroy();
  });
});
