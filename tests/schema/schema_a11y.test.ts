import { afterEach, describe, expect, it } from "vitest";
import { renderSchemaEditor } from "../../src/schema/schema_editor.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("schema editor accessibility", () => {
  it("wires label/for, fieldset legends, switches, and aria-invalid+describedby", () => {
    const schema: JsonSchema = {
      type: "object",
      required: ["name"],
      properties: {
        name: { type: "string", description: "case name" },
        enabled: { type: "boolean", description: "run flag" },
        solver: {
          type: "object",
          title: "Solver",
          properties: { rtol: { type: "number", "x-unit": "1", deprecated: true } },
        },
      },
    };
    const container = mount();
    const binding = renderSchemaEditor({
      schema,
      document: { name: "x", enabled: false },
      container,
    });

    const name = container.querySelector<HTMLInputElement>('[data-pointer="/name"]')!;
    const nameLabel = container.querySelector<HTMLLabelElement>(`label[for="${name.id}"]`);
    expect(nameLabel).toBeTruthy();
    expect(nameLabel!.htmlFor).toBe(name.id);
    expect(name.getAttribute("aria-required")).toBe("true");
    expect(name.getAttribute("aria-describedby") ?? "").toContain(`${name.id.replace(/-*$/, "")}`);

    const enabled = container.querySelector<HTMLInputElement>('[data-pointer="/enabled"]')!;
    expect(enabled.getAttribute("role")).toBe("switch");
    expect(enabled.id).toBeTruthy();
    expect(container.querySelector(`label[for="${enabled.id}"]`)).toBeTruthy();

    const solver = container.querySelector("fieldset[data-pointer='/solver']")!;
    expect(solver.querySelector("legend")?.textContent).toBe("Solver");

    binding.applyDiagnostics([
      {
        code: "x",
        message: "bad name",
        pointer: "/name",
        normalized_pointer: null,
        severity: "error",
        source: "schema",
        span: null,
        fixes: [],
      },
    ]);
    expect(name.getAttribute("aria-invalid")).toBe("true");
    const described = name.getAttribute("aria-describedby")!;
    const msg = described.split(" ").map((id) => document.getElementById(id)).find((el) => el?.textContent === "bad name");
    expect(msg).toBeTruthy();
  });
});
