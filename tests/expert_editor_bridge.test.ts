// The expert editor bridge: form_renderer as the FieldSpec fallback, lossless
// workflow-state/YAML round-trip, and YAML tab updates after validation.

import { describe, it, expect, vi, afterEach } from "vitest";

// form_renderer imports tauri.ts, which needs @tauri-apps/api/core; stub it.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { renderForm } from "../src/form_renderer.ts";
import {
  mountExpertEditor,
  projectValidatedYaml,
  VALIDATED_EVENT,
} from "../src/workflows/expert_editor_bridge.ts";
import { createYamlTab } from "../src/workflows/inspector/yaml_tab.ts";
import type { FormSpec, FormState, ValidateResponse } from "../src/types.ts";

// Fixtures use array-wildcard paths (`materials[].Elastic.model`); the expert
// editor's DOM path is `materials/0/Elastic/model`.

/** A spec covering name / mesh / physics / a materials array with an Elastic block. */
function expertSpec(): FormSpec {
  return {
    model: "SimConfig",
    reveals: [],
    fields: [
      { name: "name", type: "str", constraints: {} },
      {
        name: "mesh",
        type: "object",
        model: "MeshConfig",
        constraints: {},
        fields: [
          { name: "file", type: "path", constraints: {} },
          { name: "element_type", type: "enum", enum: ["hex8", "tet4"], constraints: {} },
        ],
      },
      {
        name: "physics",
        type: "object",
        model: "PhysicsConfig",
        constraints: {},
        fields: [
          {
            name: "mechanics",
            type: "object",
            model: "MechanicsConfig",
            constraints: {},
            fields: [
              {
                name: "formulation",
                type: "enum",
                enum: ["small_strain", "finite_strain"],
                constraints: {},
              },
            ],
          },
        ],
      },
      {
        name: "materials",
        type: "array",
        constraints: {},
        items: {
          type: "object",
          model: "MaterialConfig",
          fields: [
            { name: "id", type: "str", constraints: {} },
            {
              name: "Elastic",
              type: "object",
              model: "ElasticConfig",
              fields: [
                {
                  name: "model",
                  type: "enum",
                  enum: ["isotropic", "orthotropic"],
                  constraints: {},
                },
                { name: "E", type: "float", constraints: {} },
                { name: "nu", type: "float", constraints: {} },
              ],
            },
          ],
        },
      },
    ],
  };
}

/** A seeded config mirroring the spec (one material so a `materials/0/...` row renders). */
function expertState(): FormState {
  return {
    name: "expert_demo",
    mesh: { file: "beam.msh", element_type: "hex8" },
    physics: { mechanics: { formulation: "small_strain" } },
    materials: [{ id: "steel", Elastic: { model: "isotropic", E: 210e9, nu: 0.3 } }],
  };
}

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

/** An injected validate transport that ECHOES the posted config as its YAML. */
function echoValidate(): (c: FormState) => Promise<ValidateResponse> {
  return vi.fn(async (config: FormState) => ({
    yaml: JSON.stringify(config),
    errors: [],
    lessons_hits: [],
    flowtrace: null,
  }));
}

afterEach(() => {
  vi.useRealTimers();
  document.body.replaceChildren();
});

describe("expert_editor_bridge", () => {
  it("form_renderer remains reachable as the FieldSpec fallback", () => {
    expect(typeof renderForm).toBe("function");

    const container = mount();
    const handle = mountExpertEditor(expertSpec(), expertState(), container, {
      validate: echoValidate(),
    });

    // The bridge mounted the full expert form with stable [data-path] controls.
    expect(container.querySelectorAll("[data-path]").length).toBeGreaterThan(0);
    expect(container.querySelector('[data-path="name"]')).toBeTruthy();
    expect(handle.binding.pathIndex.get("name")).toBeTruthy();
  });

  it("workflow state <-> raw YAML round-trips per the contract without loss", async () => {
    vi.useFakeTimers();

    // The expert editor edits the shared formState object, not a copy.
    const formState = expertState();
    const container = mount();
    const validate = echoValidate();
    const handle = mountExpertEditor(expertSpec(), formState, container, {
      validate,
      debounceMs: 300,
    });

    // Every config leaf is an editable control.
    for (const leaf of [
      "name",
      "mesh/file",
      "mesh/element_type",
      "physics/mechanics/formulation",
      "materials/0/id",
      "materials/0/Elastic/model",
      "materials/0/Elastic/E",
    ]) {
      expect(handle.binding.pathIndex.get(leaf), `leaf ${leaf} editable`).toBeTruthy();
    }

    const modelSel = container.querySelector<HTMLSelectElement>(
      '[data-path="materials/0/Elastic/model"]'
    )!;
    modelSel.value = "orthotropic";
    modelSel.dispatchEvent(new Event("change"));
    expect((formState.materials as FormState[])[0].Elastic).toMatchObject({
      model: "orthotropic",
    });

    // The derived YAML is serialized from the current formState and carries the edit.
    await vi.runAllTimersAsync();
    expect(validate).toHaveBeenCalledTimes(1);
    const posted = (validate as ReturnType<typeof vi.fn>).mock.calls[0][0] as FormState;
    expect((posted.materials as FormState[])[0].Elastic).toMatchObject({
      model: "orthotropic",
    });
  });

  it("YAML tab updates after validation", async () => {
    vi.useFakeTimers();

    // The YAML tab listens for nw:validated on document.
    const yamlContainer = mount();
    createYamlTab().mount(yamlContainer);
    expect(yamlContainer.querySelector("[data-yaml-pre]")).toBeFalsy();

    const CANON_YAML = "name: expert_demo\nmesh:\n  file: beam.msh\n";
    const response: ValidateResponse = {
      yaml: CANON_YAML,
      errors: [],
      lessons_hits: [],
      flowtrace: null,
    };
    const formState = expertState();
    const editor = mount();
    const validate = vi.fn(async () => response);
    // The caller's onValidated still runs after the bridge projects to YAML.
    const onValidated = vi.fn();
    mountExpertEditor(expertSpec(), formState, editor, {
      validate,
      onValidated,
      debounceMs: 300,
    });

    const nameInput = editor.querySelector<HTMLInputElement>('[data-path="name"]')!;
    nameInput.value = "expert_demo";
    nameInput.dispatchEvent(new Event("input"));
    await vi.runAllTimersAsync();

    const pre = yamlContainer.querySelector<HTMLPreElement>("[data-yaml-pre]");
    expect(pre).toBeTruthy();
    expect(pre!.textContent).toBe(CANON_YAML);
    expect(onValidated).toHaveBeenCalledTimes(1);
    expect(onValidated).toHaveBeenCalledWith(response);
  });

  it("mounts the JSON Schema complete editor when a schema is supplied", () => {
    const schema = {
      type: "object",
      properties: {
        name: { type: "string" },
        nested: {
          type: "object",
          properties: { file: { type: "string" } },
        },
      },
    };
    const document = { name: "expert_demo", nested: { file: "beam.msh" } };
    const snapshot = JSON.parse(JSON.stringify(document));
    const container = mount();
    const patches: { path: string }[] = [];
    const handle = mountExpertEditor(schema, document, container, {
      onPatch: (ops) => patches.push(...ops),
      validate: echoValidate(),
    });

    expect(container.querySelector('[data-pointer="/name"]')).toBeTruthy();
    expect(handle.binding.pathIndex.get("/name")).toBeTruthy();
    expect(handle.schemaBinding).toBeTruthy();
    expect(document).toEqual(snapshot);

    const name = container.querySelector<HTMLInputElement>('[data-pointer="/name"]')!;
    name.value = "renamed";
    name.dispatchEvent(new Event("input"));
    expect(document).toEqual(snapshot);
    expect(patches.some((op) => op.path === "/name")).toBe(true);
  });

  it("projectValidatedYaml dispatches the validated response on nw:validated", () => {
    const target = new EventTarget();
    let seen: ValidateResponse | null = null;
    target.addEventListener(VALIDATED_EVENT, (ev) => {
      seen = (ev as CustomEvent<ValidateResponse>).detail;
    });
    const response: ValidateResponse = {
      yaml: "name: x\n",
      errors: [],
      lessons_hits: [],
      flowtrace: null,
    };
    projectValidatedYaml(response, target);
    expect(seen).toBe(response);
  });
});
