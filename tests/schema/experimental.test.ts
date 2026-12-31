import { afterEach, describe, expect, it, vi } from "vitest";
import {
  experimentalUses,
  listExperimentalOptions,
  matchesOption,
} from "../../src/schema/experimental.ts";
import { renderExperimentalPanel } from "../../src/schema/experimental_panel.ts";
import { renderSchemaEditor } from "../../src/schema/schema_editor.ts";
import { applyPatches } from "../../src/schema/schema_pointer.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";

const ROOT: JsonSchema = {
  type: "object",
  properties: {
    allow_experimental: { type: "boolean", default: false },
    items: { type: "array", items: { $ref: "#/$defs/Item" } },
    contact: { anyOf: [{ $ref: "#/$defs/Contact" }, { type: "null" }], default: null },
    solver: { $ref: "#/$defs/Solver" },
  },
  $defs: {
    Item: {
      type: "object",
      title: "ItemConfig",
      properties: {
        name: { type: "string" },
        law: {
          anyOf: [{ $ref: "#/$defs/Law" }, { type: "null" }],
          default: null,
          maturity: "experimental",
          description: "A law with its own state.",
        },
        children: { type: "array", items: { $ref: "#/$defs/Item" } },
      },
    },
    Law: {
      type: "object",
      title: "LawConfig",
      required: ["name"],
      properties: {
        name: { type: "string" },
        params: { type: "object", additionalProperties: true },
      },
    },
    Contact: {
      type: "object",
      title: "ContactConfig",
      properties: { rollers: { type: "array", items: { type: "number" }, maturity: "experimental" } },
    },
    Solver: {
      type: "object",
      title: "SolverConfig",
      properties: {
        method: { enum: ["cg", "direct"], default: "cg", experimental_values: ["direct"] },
        beta: { type: "number", default: 0, maturity: "experimental" },
      },
    },
  },
};

function mount(document: unknown, extra: Partial<Parameters<typeof renderSchemaEditor>[0]> = {}) {
  const container = globalThis.document.createElement("div");
  globalThis.document.body.appendChild(container);
  let current = document;
  const binding = renderSchemaEditor({
    schema: ROOT,
    document,
    container,
    onPatch: (ops) => {
      current = applyPatches(current, ops);
    },
    ...extra,
  });
  return { container, binding, value: () => current };
}

afterEach(() => globalThis.document.body.replaceChildren());

describe("experimental markers", () => {
  it("lists marked fields and values once, also in schemas that refer to themselves", () => {
    expect(listExperimentalOptions(ROOT).map((entry) => [entry.pointer, entry.values])).toEqual([
      ["/items/*/law", []],
      ["/contact/rollers", []],
      ["/solver/method", ["direct"]],
      ["/solver/beta", []],
    ]);
  });

  it("reports only options set away from their default", () => {
    expect(experimentalUses(ROOT, { solver: { method: "cg", beta: 0 }, contact: { rollers: [] } })).toEqual([]);
    expect(
      experimentalUses(ROOT, {
        items: [{ name: "a" }, { law: { name: "L" } }, { children: [{ law: { name: "M" } }] }],
        solver: { method: "direct", beta: 1 },
      })
    ).toEqual([
      { pointer: "/items/1/law" },
      { pointer: "/items/2/children/0/law" },
      { pointer: "/solver/method", value: "direct" },
      { pointer: "/solver/beta" },
    ]);
  });

  it("matches a concrete pointer with a list position", () => {
    expect(matchesOption("/items/*/law", "/items/12/law")).toBe(true);
    expect(matchesOption("/items/*/law", "/items/12/law/name")).toBe(false);
  });
});

describe("experimental labels", () => {
  it("labels fields, blocks and single values", () => {
    const { container } = mount({ items: [{}], contact: {}, solver: {} });
    const badges = Array.from(container.querySelectorAll("[data-experimental-badge]")).map((badge) =>
      badge.closest("[data-schema-field], fieldset")?.querySelector("[data-pointer]")?.getAttribute("data-pointer") ??
      badge.closest("fieldset")?.getAttribute("data-pointer")
    );
    expect(badges).toHaveLength(3);
    const options = Array.from(
      container.querySelector<HTMLSelectElement>("[data-pointer='/solver/method']")!.options
    ).map((option) => option.textContent);
    expect(options).toContain("direct (experimental)");
    expect(options).toContain("cg");
  });
});

describe("optional blocks", () => {
  it("adds, edits and removes a block as fields", () => {
    const view = mount({ items: [{ name: "a" }] });
    expect(view.container.querySelector("textarea")).toBeNull();
    const add = view.container.querySelector<HTMLButtonElement>("[data-add-block='/items/0/law']")!;
    expect(add.textContent).toBe("Add law");
    add.click();
    expect(view.value()).toEqual({ items: [{ name: "a", law: {} }] });
    const name = view.container.querySelector<HTMLInputElement>("[data-pointer='/items/0/law/name']")!;
    expect(globalThis.document.activeElement).toBe(name);
    name.value = "Chaboche";
    name.dispatchEvent(new Event("input"));
    expect(view.value()).toEqual({ items: [{ name: "a", law: { name: "Chaboche" } }] });
    view.container.querySelector<HTMLButtonElement>("[data-remove-block='/items/0/law']")!.click();
    expect(view.value()).toEqual({ items: [{ name: "a" }] });
    expect(view.container.querySelector("[data-add-block='/items/0/law']")).not.toBeNull();
  });

  it("does not change the document when it is shown", () => {
    const document = { contact: null, items: [{ law: { name: "L", params: { E: 1 } } }] };
    const view = mount(document);
    expect(view.value()).toEqual({ contact: null, items: [{ law: { name: "L", params: { E: 1 } } }] });
    expect(view.container.querySelector("[data-add-block='/contact']")).not.toBeNull();
    expect(
      view.container.querySelector<HTMLTextAreaElement>("[data-pointer='/items/0/law/params/E']")?.value
    ).toBe("1");
  });

  it("keeps a read-only block unchanged", () => {
    const view = mount({}, { schema: { ...(ROOT as object), readOnly: true } as JsonSchema });
    const add = view.container.querySelector<HTMLButtonElement>("[data-add-block='/contact']")!;
    expect(add.disabled).toBe(true);
  });

  it("shows an error of a whole block at the block and not at its first field", () => {
    const error = {
      code: "x",
      normalized_pointer: null,
      severity: "error" as const,
      source: "schema" as const,
      span: null,
      fixes: [],
    };
    const view = mount({ solver: { beta: 1 } }, {
      diagnostics: [{ ...error, message: "solver does not fit", pointer: "/solver" }],
    });
    const block = view.container.querySelector<HTMLElement>("fieldset[data-pointer='/solver']")!;
    expect(block.querySelector(":scope > .nw-field__message")?.textContent).toBe("solver does not fit");
    expect(block.querySelector("select, input")!.getAttribute("aria-invalid")).toBeNull();
  });

  it("binds an error inside a missing block to its Add button", () => {
    const view = mount({}, {
      diagnostics: [
        {
          code: "x",
          message: "rollers are required",
          pointer: "/contact/rollers",
          normalized_pointer: null,
          severity: "error",
          source: "schema",
          span: null,
          fixes: [],
        },
      ],
    });
    expect(view.container.textContent).toContain("rollers are required");
    expect(view.binding.unboundIssues()).toEqual([]);
  });
});

describe("editor of a part of the document", () => {
  it("uses document pointers for controls and relative paths for patches", () => {
    const ops: { path: string }[] = [];
    const view = mount(undefined, {
      schema: { anyOf: [{ $ref: "#/$defs/Law" }, { type: "null" }], title: "Law" },
      rootSchema: ROOT,
      basePointer: "/items/0/law",
      onPatch: (patch) => ops.push(...patch),
    });
    view.container.querySelector<HTMLButtonElement>("[data-add-block='/items/0/law']")!.click();
    const name = view.container.querySelector<HTMLInputElement>("[data-pointer='/items/0/law/name']")!;
    name.value = "L";
    name.dispatchEvent(new Event("input"));
    view.container.querySelector<HTMLButtonElement>("[data-remove-block]")!.click();
    expect(ops.map((op) => op.path)).toEqual(["", "/name", ""]);
    expect(view.binding.workingCopy()).toBeUndefined();
  });
});

describe("experimental panel", () => {
  it("is absent without experimental options", () => {
    const panel = renderExperimentalPanel({
      schema: { type: "object", properties: { a: { type: "string" } } },
      document: {},
      onAllow: () => undefined,
      onShow: () => undefined,
    });
    expect(panel).toBeNull();
  });

  it("shows options in use first and asks for the opt-in", () => {
    const onAllow = vi.fn();
    const onShow = vi.fn();
    const panel = renderExperimentalPanel({
      schema: ROOT,
      document: { items: [{}, { law: { name: "L" } }], solver: { beta: 2 } },
      onAllow,
      onShow,
    })!;
    const order = Array.from(panel.querySelectorAll("[data-experimental-option]")).map((item) =>
      item.getAttribute("data-experimental-option")
    );
    expect(order.slice(0, 2)).toEqual(["/items/*/law", "/solver/beta"]);
    expect(order).toHaveLength(4);
    expect(panel.querySelectorAll("[data-experimental-used]")).toHaveLength(2);
    expect(panel.querySelector("[data-experimental-missing-opt-in]")).not.toBeNull();
    panel.querySelector<HTMLButtonElement>("[data-experimental-show='/items/*/law']")!.click();
    expect(onShow).toHaveBeenCalledWith("/items/1/law");
    const toggle = panel.querySelector<HTMLInputElement>("[data-experimental-opt-in]")!;
    toggle.checked = true;
    toggle.dispatchEvent(new Event("change"));
    expect(onAllow).toHaveBeenCalledWith(true);
  });

  it("stops asking once the document allows experimental options", () => {
    const panel = renderExperimentalPanel({
      schema: ROOT,
      document: { allow_experimental: true, solver: { method: "direct" } },
      onAllow: () => undefined,
      onShow: () => undefined,
    })!;
    expect(panel.querySelector("[data-experimental-missing-opt-in]")).toBeNull();
    expect(panel.getAttribute("data-experimental-in-use")).toBe("1");
  });
});
