import { afterEach, describe, expect, it } from "vitest";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { accessibleName, mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("widget accessibility smoke", () => {
  it("labels controls and keeps buttons keyboard-activatable", () => {
    const registry = createWidgetRegistry();
    const host = mountHost();
    const handles = [
      registry.mount(
        host,
        widgetArgs({
          ref: ref("vector", 1),
          schema: { type: "array", items: { type: "number" }, minItems: 3 },
          value: [0, 0, 0],
          pointer: "/e",
          extras: { labels: ["Ex", "Ey", "Ez"] },
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("key-value-table", 1),
          schema: { type: "object", additionalProperties: { type: "string" } },
          value: { k: "v" },
          pointer: "/map",
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("assignment-matrix", 1),
          value: { row: "col" },
          pointer: "/assign",
          extras: { rows: ["row"], columns: ["col", "other"] },
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("resource-reference", 1),
          schema: { type: "string" },
          value: "res-1",
          pointer: "/res",
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("run-panel", 1),
          value: {},
          pointer: "/run",
        })
      ),
      registry.mount(
        host,
        widgetArgs({
          ref: ref("field-group", 1),
          schema: { type: "object", properties: { name: { type: "string" } } },
          value: { name: "case" },
          pointer: "/group",
        })
      ),
    ];

    const controls = [...host.querySelectorAll("input, select, textarea")];
    expect(controls.length).toBeGreaterThan(0);
    for (const control of controls) {
      const name = accessibleName(control);
      expect(name.length, control.outerHTML).toBeGreaterThan(0);
    }
    for (const button of host.querySelectorAll("button")) {
      expect(accessibleName(button).length, button.outerHTML).toBeGreaterThan(0);
      expect(button.getAttribute("type")).toBe("button");
    }
    expect(host.querySelector("fieldset legend")).not.toBeNull();
    expect(host.querySelector("label[for]")).not.toBeNull();

    const run = host.querySelector<HTMLButtonElement>("[data-run-action='run']")!;
    run.focus();
    expect(document.activeElement).toBe(run);
    run.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));

    for (const handle of handles) handle.destroy();
  });
});
