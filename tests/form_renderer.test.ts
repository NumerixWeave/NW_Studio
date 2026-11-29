/**
 * Unit tests for form_renderer over synthetic FormSpec fixtures and a mocked
 * validate transport.
 */

import { describe, it, expect, vi, beforeEach, afterEach } from "vitest";

// tauri.ts imports @tauri-apps/api/core at load time; stub it for jsdom.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

import { renderForm } from "../src/form_renderer.ts";
import type { FormSpec, FormState, ValidateResponse } from "../src/types.ts";

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

afterEach(() => {
  document.body.replaceChildren();
});

/** A stub validate transport that resolves with an empty (valid) response. */
function okValidate(): (c: FormState) => Promise<ValidateResponse> {
  return vi.fn(async () => ({
    yaml: "",
    errors: [],
    lessons_hits: [],
    flowtrace: null,
  }));
}

describe("render_primitives", () => {
  it("emits number / bool / string / enum inputs", () => {
    const spec: FormSpec = {
      model: "Tiny",
      reveals: [],
      fields: [
        { name: "steps", type: "int", constraints: {} },
        { name: "tol", type: "float", constraints: {} },
        { name: "label", type: "str", constraints: {} },
        { name: "enabled", type: "bool", default: false, constraints: {} },
        { name: "mode", type: "enum", enum: ["a", "b", "c"], constraints: {} },
      ],
    };
    const container = mount();
    const binding = renderForm(spec, {}, container, { validate: okValidate() });

    const steps = container.querySelector<HTMLInputElement>('[data-path="steps"]')!;
    expect(steps.tagName).toBe("INPUT");
    expect(steps.type).toBe("number");
    expect(steps.classList.contains("nw-control")).toBe(true);

    const tol = container.querySelector<HTMLInputElement>('[data-path="tol"]')!;
    expect(tol.type).toBe("number");

    const label = container.querySelector<HTMLInputElement>('[data-path="label"]')!;
    expect(label.type).toBe("text");

    const enabled = container.querySelector<HTMLInputElement>('[data-path="enabled"]')!;
    expect(enabled.type).toBe("checkbox");
    expect(enabled.getAttribute("role")).toBe("switch");

    const mode = container.querySelector<HTMLSelectElement>('[data-path="mode"]')!;
    expect(mode.tagName).toBe("SELECT");
    expect(mode.classList.contains("nw-control--select")).toBe(true);
    // A no-default enum leads with a blank "— select —" prompt so its unset
    // state stays empty; the real options follow.
    expect([...mode.options].map((o) => o.value)).toEqual(["", "a", "b", "c"]);

    expect(binding.pathIndex.get("steps")).toBe(steps);
    expect(binding.pathIndex.get("mode")).toBe(mode);
  });
});

describe("render_nested_object", () => {
  it("produces a fieldset with the nested object's child fields", () => {
    const spec: FormSpec = {
      model: "Root",
      reveals: [],
      fields: [
        {
          name: "mesh",
          type: "object",
          model: "MeshConfig",
          constraints: {},
          fields: [
            { name: "element_type", type: "enum", enum: ["hex8", "tet4"], constraints: {} },
            { name: "file", type: "path", constraints: {} },
          ],
        },
      ],
    };
    const container = mount();
    const binding = renderForm(spec, {}, container, { validate: okValidate() });

    const group = container.querySelector<HTMLElement>('[data-group-path="mesh"]')!;
    expect(group.tagName).toBe("FIELDSET");
    expect(group.querySelector("legend")?.textContent).toBe("mesh");

    const et = container.querySelector<HTMLSelectElement>('[data-path="mesh/element_type"]')!;
    expect(et.tagName).toBe("SELECT");
    const file = container.querySelector<HTMLInputElement>('[data-path="mesh/file"]')!;
    expect(file).toBeTruthy();

    expect(binding.pathIndex.get("mesh/element_type")).toBe(et);
  });
});

describe("render_union_state_integrity", () => {
  it("does not inject a discriminator while rendering, but persists an explicit selection", () => {
    const spec: FormSpec = {
      model: "MaterialFragment",
      reveals: [],
      fields: [
        {
          name: "Elastic",
          type: "union",
          discriminator: "model",
          variants: {
            isotropic: {
              type: "object",
              fields: [
                { name: "model", type: "enum", enum: ["isotropic"], default: "isotropic" },
                { name: "E", type: "float" },
              ],
            },
            anisotropic: {
              type: "object",
              fields: [
                { name: "model", type: "enum", enum: ["anisotropic"], default: "anisotropic" },
              ],
            },
          },
        },
      ],
    };
    const state: FormState = { Elastic: {} };
    const onStateChange = vi.fn();
    const container = mount();

    renderForm(spec, state, container, {
      validate: okValidate(),
      onStateChange,
      validateOnChange: false,
    });

    expect(state).toEqual({ Elastic: {} });
    expect(onStateChange).not.toHaveBeenCalled();

    const selector = container.querySelector<HTMLSelectElement>(
      '[data-union-tag="Elastic"]'
    )!;
    selector.value = "anisotropic";
    selector.dispatchEvent(new Event("change"));

    expect(state).toEqual({ Elastic: { model: "anisotropic" } });
    expect(onStateChange).toHaveBeenCalledWith("Elastic/model", "anisotropic");
  });

  // A plain union has no tag, so the selected arm is recovered from the shape
  // of the value in state; a re-render must not reset it.
  const PLAIN_UNION_SPEC: FormSpec = {
    model: "Frag",
    reveals: [],
    fields: [
      {
        name: "damage",
        type: "union",
        variants: {
          simple: { type: "object", fields: [{ name: "l0", type: "float" }] },
          coupled: { type: "object", fields: [{ name: "gc", type: "float" }] },
        },
      },
    ],
  };

  it("restores a plain union's selected arm from state shape after a rebuild", () => {
    const state: FormState = { damage: { gc: 2.7 } };

    const host = mount();
    renderForm(PLAIN_UNION_SPEC, state, host, { validateOnChange: false });

    const tag = host.querySelector<HTMLSelectElement>('[data-union-tag="damage"]')!;
    expect(tag.value).toBe("coupled");
    const gc = host.querySelector<HTMLInputElement>('[data-path="damage/gc"]')!;
    expect(gc).not.toBeNull();
    expect(gc.value).toBe("2.7");
    expect(host.querySelector('[data-path="damage/l0"]')).toBeNull();
  });

  it("prunes a plain union's stale sibling-arm keys on an explicit switch", () => {
    const state: FormState = { damage: { l0: 1.0 } };
    const host = mount();
    renderForm(PLAIN_UNION_SPEC, state, host, { validateOnChange: false });

    const tag = host.querySelector<HTMLSelectElement>('[data-union-tag="damage"]')!;
    tag.value = "coupled";
    tag.dispatchEvent(new Event("change"));

    // The prior arm's exclusive key is dropped so state conforms to one arm.
    expect(state).toEqual({ damage: {} });
    const rebuilt = mount();
    renderForm(PLAIN_UNION_SPEC, state, rebuilt, { validateOnChange: false });
    expect(rebuilt.querySelector('[data-path="damage/l0"]')).not.toBeNull();
  });
});

describe("render_array_of_objects", () => {
  it("renders a materials-like array with add/remove row buttons", () => {
    const spec: FormSpec = {
      model: "Root",
      reveals: [],
      fields: [
        {
          name: "materials",
          type: "array",
          constraints: {},
          items: {
            type: "object",
            model: "MaterialConfig",
            fields: [{ name: "name", type: "str", constraints: {} }],
          },
        },
      ],
    };
    const container = mount();
    const state: FormState = { materials: [{ name: "steel" }] };
    renderForm(spec, state, container, { validate: okValidate() });

    const addBtn = container.querySelector<HTMLButtonElement>('[data-add-row="materials"]')!;
    expect(addBtn).toBeTruthy();
    expect(addBtn.textContent).toBe("Add");

    expect(container.querySelectorAll('[data-remove-row]').length).toBe(1);
    expect(container.querySelector('[data-path="materials/0/name"]')).toBeTruthy();

    addBtn.click();
    expect(container.querySelectorAll('[data-array-row]').length).toBe(2);
    expect(container.querySelectorAll('[data-remove-row]').length).toBe(2);
    expect(state.materials).toHaveLength(2);

    container.querySelector<HTMLButtonElement>('[data-remove-row="materials/0"]')!.click();
    expect(container.querySelectorAll('[data-array-row]').length).toBe(1);
    expect(state.materials).toHaveLength(1);
  });
});

describe("reveals_hides_damage", () => {
  const spec: FormSpec = {
    model: "Root",
    reveals: [
      { when: "physics.damage.enabled", equals: true, reveals: "physics.damage" },
    ],
    fields: [
      {
        name: "physics",
        type: "object",
        constraints: {},
        fields: [
          {
            name: "damage",
            type: "object",
            constraints: {},
            fields: [
              { name: "enabled", type: "bool", default: false, constraints: {} },
              { name: "model", type: "enum", enum: ["phase_field", "gtn"], constraints: {} },
            ],
          },
        ],
      },
    ],
  };

  it("hides the damage group when enabled=false, shows it when true", () => {
    const container = mount();
    const state: FormState = { physics: { damage: { enabled: false } } };
    const binding = renderForm(spec, state, container, { validate: okValidate() });

    const damageGroup = container.querySelector<HTMLElement>(
      '[data-group-path="physics/damage"]'
    )!;
    expect(damageGroup).toBeTruthy();
    expect(damageGroup.hidden).toBe(true);
    expect(damageGroup.getAttribute("data-revealed")).toBe("false");

    (state.physics as FormState).damage = { enabled: true };
    binding.applyReveals();
    expect(damageGroup.hidden).toBe(false);
    expect(damageGroup.getAttribute("data-revealed")).toBe("true");
  });

  it("toggling the enabled checkbox reveals the group via the change handler", () => {
    const container = mount();
    const state: FormState = { physics: { damage: { enabled: false } } };
    renderForm(spec, state, container, { validate: okValidate() });

    const damageGroup = container.querySelector<HTMLElement>(
      '[data-group-path="physics/damage"]'
    )!;
    expect(damageGroup.hidden).toBe(true);

    const checkbox = container.querySelector<HTMLInputElement>(
      '[data-path="physics/damage/enabled"]'
    )!;
    checkbox.checked = true;
    checkbox.dispatchEvent(new Event("change"));

    expect(damageGroup.hidden).toBe(false);
  });
});

describe("applyErrors_marks_field", () => {
  it("maps loc ['materials',0,'Elastic','E'] to the data-path input and marks .error", () => {
    const spec: FormSpec = {
      model: "Root",
      reveals: [],
      fields: [
        {
          name: "materials",
          type: "array",
          constraints: {},
          items: {
            type: "object",
            model: "MaterialConfig",
            fields: [
              {
                name: "Elastic",
                type: "object",
                fields: [{ name: "E", type: "float", constraints: {} }],
              },
            ],
          },
        },
      ],
    };
    const container = mount();
    const state: FormState = { materials: [{ Elastic: { E: -1 } }] };
    const binding = renderForm(spec, state, container, { validate: okValidate() });

    const target = container.querySelector<HTMLInputElement>(
      '[data-path="materials/0/Elastic/E"]'
    )!;
    expect(target).toBeTruthy();
    expect(target.classList.contains("error")).toBe(false);

    binding.applyErrors([
      {
        loc: ["materials", 0, "Elastic", "E"],
        type: "greater_than",
        msg: "Input should be greater than 0",
        input: -1,
      },
    ]);

    expect(target.classList.contains("error")).toBe(true);
    expect(target.getAttribute("title")).toBe("Input should be greater than 0");

    binding.applyErrors([]);
    expect(target.classList.contains("error")).toBe(false);
    expect(target.getAttribute("title")).toBeNull();
  });
});

describe("reveals_array_nested_group", () => {
  it("reveal rule targeting materials/PF_model toggles materials/0/PF_model group", () => {
    // The reveal rule uses the index-free path `materials.PF_model`; the rendered
    // group's data-group-path carries the index (`materials/0/PF_model`).
    const spec: FormSpec = {
      model: "Root",
      reveals: [
        { when: "pf_enabled", equals: true, reveals: "materials.PF_model" },
      ],
      fields: [
        { name: "pf_enabled", type: "bool", default: false, constraints: {} },
        {
          name: "materials",
          type: "array",
          constraints: {},
          items: {
            type: "object",
            model: "MaterialConfig",
            fields: [
              { name: "name", type: "str", constraints: {} },
              {
                name: "PF_model",
                type: "object",
                model: "PFConfig",
                constraints: {},
                fields: [
                  { name: "xi", type: "float", constraints: {} },
                ],
              },
            ],
          },
        },
      ],
    };

    const container = mount();
    const state: FormState = {
      pf_enabled: false,
      materials: [{ name: "steel", PF_model: { xi: 1.0 } }],
    };
    const binding = renderForm(spec, state, container, { validate: okValidate() });

    const pfGroup = container.querySelector<HTMLElement>(
      '[data-group-path="materials/0/PF_model"]'
    )!;
    expect(pfGroup).toBeTruthy();

    expect(pfGroup.hidden).toBe(true);
    expect(pfGroup.getAttribute("data-revealed")).toBe("false");

    state.pf_enabled = true;
    binding.applyReveals();
    expect(pfGroup.hidden).toBe(false);
    expect(pfGroup.getAttribute("data-revealed")).toBe("true");

    state.pf_enabled = false;
    binding.applyReveals();
    expect(pfGroup.hidden).toBe(true);
  });

  it("existing single-level reveal (damage.enabled) still works correctly", () => {
    // Top-level reveals with no numeric segments must still work.
    const spec: FormSpec = {
      model: "Root",
      reveals: [
        { when: "damage.enabled", equals: true, reveals: "damage" },
      ],
      fields: [
        {
          name: "damage",
          type: "object",
          constraints: {},
          fields: [
            { name: "enabled", type: "bool", default: false, constraints: {} },
            { name: "model", type: "str", constraints: {} },
          ],
        },
      ],
    };
    const container = mount();
    const state: FormState = { damage: { enabled: false } };
    const binding = renderForm(spec, state, container, { validate: okValidate() });

    const damageGroup = container.querySelector<HTMLElement>(
      '[data-group-path="damage"]'
    )!;
    expect(damageGroup).toBeTruthy();
    expect(damageGroup.hidden).toBe(true);

    (state.damage as FormState).enabled = true;
    binding.applyReveals();
    expect(damageGroup.hidden).toBe(false);
  });
});

describe("debounced_validate", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("debounces input → one validate call after the window, never flowtrace:true", async () => {
    const spec: FormSpec = {
      model: "Tiny",
      reveals: [],
      fields: [{ name: "label", type: "str", constraints: {} }],
    };
    const container = mount();
    const validate = vi.fn(async () => ({
      yaml: "label: hi",
      errors: [],
      lessons_hits: [],
      flowtrace: null,
    }));
    const onValidated = vi.fn();
    renderForm(spec, {}, container, { validate, onValidated, debounceMs: 300 });

    const input = container.querySelector<HTMLInputElement>('[data-path="label"]')!;
    for (const v of ["h", "hi", "hil"]) {
      input.value = v;
      input.dispatchEvent(new Event("input"));
      vi.advanceTimersByTime(100);
    }
    expect(validate).not.toHaveBeenCalled();
    vi.advanceTimersByTime(300);
    expect(validate).toHaveBeenCalledTimes(1);

    await vi.runAllTimersAsync();
    expect(onValidated).toHaveBeenCalledTimes(1);
  });
});

// list[float]/list[int] render as one parse-on-type field, not one row per component.

describe("numeric_vector_field", () => {
  const spec: FormSpec = {
    model: "Load",
    reveals: [],
    fields: [{ name: "value", type: "array", items: { type: "float" } }],
  };

  it("renders a single input and parses a whole vector at once", () => {
    const state: FormState = {};
    const container = mount();
    renderForm(spec, state, container, { validateOnChange: false });

    const input = container.querySelector<HTMLInputElement>('[data-path="value"]')!;
    expect(input).not.toBeNull();
    expect(input.getAttribute("data-numeric-vector")).toBe("float");
    expect(container.querySelector("[data-array-rows]")).toBeNull();

    input.value = "0, 0, -1e6";
    input.dispatchEvent(new Event("input"));
    expect(state.value).toEqual([0, 0, -1000000]);
  });

  it("prefills from an existing vector and tolerates space separators", () => {
    const state: FormState = { value: [1, 2, 3] };
    const container = mount();
    renderForm(spec, state, container, { validateOnChange: false });
    const input = container.querySelector<HTMLInputElement>('[data-path="value"]')!;
    expect(input.value).toBe("1, 2, 3");

    input.value = "4 5 6";
    input.dispatchEvent(new Event("input"));
    expect(state.value).toEqual([4, 5, 6]);
  });
});

describe("required_enum_placeholder", () => {
  it("shows a blank prompt for a no-default enum and commits only on explicit change", () => {
    const spec: FormSpec = {
      model: "BC",
      reveals: [],
      fields: [{ name: "field", type: "enum", enum: ["displacement", "velocity", "temperature"] }],
    };
    const state: FormState = {};
    const container = mount();
    renderForm(spec, state, container, { validateOnChange: false });

    const select = container.querySelector<HTMLSelectElement>('[data-path="field"]')!;
    expect(select.value).toBe(""); // blank prompt selected, not "displacement"
    const placeholder = select.querySelector<HTMLOptionElement>('option[value=""]')!;
    expect(placeholder).not.toBeNull();
    expect(placeholder.disabled).toBe(true);
    expect(state.field).toBeUndefined(); // nothing committed until the user picks

    select.value = "velocity";
    select.dispatchEvent(new Event("change"));
    expect(state.field).toBe("velocity");
  });

  it("shows no blank prompt for an enum WITH a default", () => {
    const spec: FormSpec = {
      model: "S",
      reveals: [],
      fields: [{ name: "mode", type: "enum", enum: ["a", "b"], default: "a" }],
    };
    const container = mount();
    renderForm(spec, {}, container, { validateOnChange: false });
    const select = container.querySelector<HTMLSelectElement>('[data-path="mode"]')!;
    expect(select.querySelector('option[value=""]')).toBeNull();
    expect(select.value).toBe("a");
  });
});
