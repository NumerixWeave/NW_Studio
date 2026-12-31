import { afterEach, describe, expect, it } from "vitest";
import { applyPatches } from "../../src/schema/schema_pointer.ts";
import { renderSchemaEditor } from "../../src/schema/schema_editor.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";

const CARD = {
  type: "object",
  title: "Card",
  properties: { strength: { type: "number" } },
} as const;

/** One card, or a list of cards keyed by a pair of ids or the word "default". */
const SCHEMA: JsonSchema = {
  type: "object",
  $defs: {
    Card: CARD,
    PairCard: {
      type: "object",
      title: "PairCard",
      properties: {
        strength: { type: "number" },
        pair: {
          anyOf: [
            {
              type: "array",
              prefixItems: [{ type: "integer" }, { type: "integer" }],
              minItems: 2,
              maxItems: 2,
            },
            { const: "default", type: "string" },
            { type: "null" },
          ],
        },
      },
    },
  },
  properties: {
    interface: {
      anyOf: [
        { $ref: "#/$defs/Card" },
        { type: "array", items: { $ref: "#/$defs/PairCard" } },
        { type: "null" },
      ],
    },
  },
};

function edit(initial: unknown, schema: JsonSchema = SCHEMA) {
  const container = document.createElement("div");
  document.body.appendChild(container);
  let current = initial;
  renderSchemaEditor({
    schema,
    document: initial,
    container,
    onPatch: (ops) => {
      current = applyPatches(current, ops);
    },
  });
  const select = (pointer: string): HTMLSelectElement =>
    container.querySelector<HTMLSelectElement>(`[data-union-tag="${pointer}"]`)!;
  const choose = (pointer: string, value: string): void => {
    const el = select(pointer);
    el.value = value;
    el.dispatchEvent(new Event("change"));
  };
  return { container, select, choose, value: () => current };
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("unions that mix objects, lists and literals", () => {
  it("shows the list variant and its rows for a list value", () => {
    const view = edit({ interface: [{ pair: [0, 2], strength: 5 }, { pair: "default", strength: 7 }] });
    expect(view.select("/interface").value).toBe("1");
    expect(view.container.querySelectorAll("[data-array-row]")).toHaveLength(2);
    expect(view.select("/interface/0/pair").value).toBe("0");
    expect(view.select("/interface/1/pair").value).toBe("1");
  });

  it("writes a value of the chosen variant's type", () => {
    const view = edit({ interface: { strength: 5 } });
    view.choose("/interface", "1");
    expect(view.value()).toEqual({ interface: [] });
    expect(view.select("/interface").value).toBe("1");
  });

  it("writes the literal of a constant variant", () => {
    const view = edit({ interface: [{ pair: [0, 2] }] });
    view.choose("/interface/0/pair", "1");
    expect(view.value()).toEqual({ interface: [{ pair: "default" }] });
  });

  it("opens the object variant from an empty value", () => {
    const view = edit({});
    view.choose("/interface", "0");
    expect(view.select("/interface").value).toBe("0");
    expect(view.container.querySelector('[data-pointer="/interface/strength"]')).toBeTruthy();
  });

  it("keeps a map of free entries apart from an object with known fields", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: { law: { anyOf: [{ $ref: "#/$defs/Card" }, { type: "object", additionalProperties: true }] } },
      $defs: { Card: CARD },
    };
    const view = edit({}, schema);
    view.choose("/law", "1");
    expect(view.select("/law").value).toBe("1");
    expect(edit({ law: { strength: 1 } }, schema).select("/law").value).toBe("0");
    expect(edit({ law: { other: 1 } }, schema).select("/law").value).toBe("1");
  });

  it("keeps a list when its own variant is chosen again", () => {
    const value = { interface: [{ pair: [0, 2], strength: 5 }] };
    const view = edit(value);
    view.choose("/interface", "1");
    expect(view.value()).toEqual(value);
  });

  it("prefers an open object over a closed one that does not know the keys", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: { law: { anyOf: [{ $ref: "#/$defs/Closed" }, { $ref: "#/$defs/Open" }] } },
      $defs: {
        Closed: { type: "object", properties: { K: { type: "number" } }, additionalProperties: false },
        Open: { type: "object", properties: { law: { type: "string" } }, additionalProperties: true },
      },
    };
    expect(edit({ law: { K: 1, q: 3 } }, schema).select("/law").value).toBe("1");
    expect(edit({ law: { tau0: 1 } }, schema).select("/law").value).toBe("1");
    expect(edit({ law: { K: 1 } }, schema).select("/law").value).toBe("0");
  });
});

describe("lists and maps", () => {
  const schema: JsonSchema = {
    type: "object",
    properties: {
      rates: { type: "array", items: { type: "array", items: { type: "number" } } },
      orders: { type: "object", additionalProperties: { type: "number" } },
      size: {
        type: "array",
        prefixItems: [1, 2].map(() => ({ anyOf: [{ type: "number" }, { const: "auto" }] })),
      },
    },
  };
  const change = (control: HTMLInputElement, value: string, event: string): void => {
    control.value = value;
    control.dispatchEvent(new Event(event));
  };

  it("keeps an emptied inner list, so that the others stay in place", () => {
    const view = edit({ rates: [[1], [2, 3]] }, schema);
    view.container.querySelector<HTMLButtonElement>("[data-remove-row='/rates/0/0']")!.click();
    expect(view.value()).toEqual({ rates: [[], [2, 3]] });
  });

  it("keeps the other elements when one that may be a word is cleared", () => {
    const view = edit({ size: [1, 2] }, schema);
    change(view.container.querySelector<HTMLInputElement>("[data-pointer='/size/0']")!, "", "input");
    expect(view.value()).toEqual({ size: [null, 2] });
  });

  it("renames an entry with its present value and never over another entry", () => {
    const view = edit({ orders: { a: 1, b: 2 } }, schema);
    const keys = (): HTMLInputElement[] =>
      Array.from(view.container.querySelectorAll<HTMLInputElement>(".schema-map-row > input[type='text']"));
    change(view.container.querySelector<HTMLInputElement>("[data-pointer='/orders/a']")!, "7", "input");
    change(keys()[0]!, "b", "change");
    expect(view.value()).toEqual({ orders: { a: 7, b: 2 } });
    expect(keys()[0]!.getAttribute("aria-invalid")).toBe("true");
    change(keys()[0]!, "z", "change");
    expect(view.value()).toEqual({ orders: { b: 2, z: 7 } });
  });
});

describe("variants told apart by a fixed value without a discriminator", () => {
  const schema: JsonSchema = {
    type: "object",
    properties: {
      value: {
        anyOf: [
          { type: "number" },
          {
            type: "object",
            title: "Curve",
            required: ["type"],
            properties: { type: { enum: ["ramp", "sine"] }, speed: { type: "number" } },
          },
          {
            type: "object",
            title: "Field",
            required: ["type", "tip"],
            properties: { type: { const: "field" }, tip: { type: "number" }, speed: { type: "number" }, mode: { const: 1 } },
          },
        ],
      },
    },
  };

  it("writes the required fixed value, and leaves what is open to the user", () => {
    const form = edit({ value: 3 }, schema);
    form.choose("/value", "2");
    expect(form.value()).toEqual({ value: { type: "field" } });
  });

  it("does not carry a value over that the new variant does not know", () => {
    const form = edit({ value: { type: "ramp", speed: 5 } }, schema);
    form.choose("/value", "2");
    expect(form.value()).toEqual({ value: { type: "field", speed: 5 } });
    form.choose("/value", "1");
    expect(form.value()).toEqual({ value: { speed: 5 } });
    expect(form.select("/value").selectedOptions[0]?.textContent).toBe("Curve");
  });
});
