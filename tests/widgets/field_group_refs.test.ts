import { afterEach, describe, expect, it } from "vitest";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { schemaAtPointer } from "../../src/widgets/schema_at_pointer.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("field-group local reference resolution", () => {
  it("resolves nested local refs from the provider root schema", () => {
    const root: JsonSchema = {
      type: "object",
      properties: {
        time: { $ref: "#/$defs/TimeConfig" },
      },
      $defs: {
        TimeConfig: {
          type: "object",
          properties: {
            integrator: { $ref: "#/$defs/TimeIntegratorConfig" },
            adaptive: { $ref: "#/$defs/AdaptiveTimeConfig" },
          },
        },
        TimeIntegratorConfig: {
          type: "object",
          properties: { scheme: { type: "string", title: "Scheme" } },
        },
        AdaptiveTimeConfig: {
          type: "object",
          properties: { enabled: { type: "boolean", title: "Adaptive" } },
        },
      },
    };
    const registry = createWidgetRegistry();
    const host = mountHost();

    registry.mount(
      host,
      widgetArgs({
        ref: ref("field-group", 1),
        schema: schemaAtPointer(root, "/time"),
        schemaRoot: root,
        value: {
          integrator: { scheme: "backward_euler" },
          adaptive: { enabled: true },
        },
        pointer: "/time",
        label: "Time stepping",
      })
    );

    expect(host.textContent).not.toContain("Unsupported schema construct");
    expect(host.textContent).not.toContain("Unresolved local $ref");
    expect(host.querySelector<HTMLInputElement>("[data-pointer='/time/integrator/scheme']")?.value).toBe(
      "backward_euler"
    );
    expect(host.querySelector<HTMLInputElement>("[data-pointer='/time/adaptive/enabled']")?.checked).toBe(true);
  });
});
