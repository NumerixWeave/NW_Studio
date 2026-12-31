vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { afterEach, describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import type { EvaluationController, EvaluationSnapshot } from "../../src/platform/evaluation_controller.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import { firstView, loadMockAuthoringProfile } from "../authoring/helpers.ts";

const VECTOR = { type: "array", prefixItems: [{ type: "number" }, { type: "number" }, { type: "number" }] };

/** Shapes taken from real provider schemas: references in unions, tags, shared keys. */
const SCHEMA: JsonSchema = {
  type: "object",
  properties: {
    version: { const: "1.0", default: "1.0" },
    spacing: { anyOf: [{ type: "number" }, VECTOR] },
    counts: { type: "array", items: { type: "integer" } },
    materials: { type: "array", items: { $ref: "#/$defs/Material" } },
    rates: {
      anyOf: [{ type: "array", items: { type: "array", items: { type: "number" } } }, { type: "array", items: { type: "number" } }],
    },
  },
  $defs: {
    Material: {
      type: "object",
      properties: {
        id: { type: "integer" },
        name: { type: "string" },
        Elastic: {
          anyOf: [
            {
              oneOf: [{ $ref: "#/$defs/Iso" }, { $ref: "#/$defs/Aniso" }],
              discriminator: {
                propertyName: "model",
                mapping: { anisotropic: "#/$defs/Aniso", isotropic: "#/$defs/Iso" },
              },
            },
            { type: "null" },
          ],
          default: null,
        },
        Plastic: {
          anyOf: [{ $ref: "#/$defs/JohnsonCook" }, { $ref: "#/$defs/PowerLaw" }, { type: "null" }],
          default: null,
        },
        Thermal: { anyOf: [{ $ref: "#/$defs/Thermal" }, { type: "null" }], default: null },
      },
    },
    Iso: {
      type: "object",
      title: "Iso",
      properties: { model: { const: "isotropic" }, E: { type: "number" } },
    },
    Aniso: {
      type: "object",
      title: "Aniso",
      properties: { model: { const: "anisotropic" }, C11: { type: "number" } },
    },
    JohnsonCook: {
      type: "object",
      title: "JohnsonCook",
      required: ["A", "B", "n"],
      properties: { A: { type: "number" }, B: { type: "number" }, n: { type: "number" } },
    },
    PowerLaw: {
      type: "object",
      title: "PowerLaw",
      required: ["sigma0", "n"],
      properties: { sigma0: { type: "number" }, n: { type: "number" } },
    },
    Thermal: {
      type: "object",
      title: "Thermal",
      properties: { k: { type: "number" }, tau: { type: "number" } },
    },
  },
};

function mountCase(authored: unknown, pointers: string[], widgets: Record<string, unknown> = {}) {
  const profile = loadMockAuthoringProfile();
  const page = (id: string, fields: string[]) => ({
    id,
    title: id,
    actions: [],
    blocks: [
      {
        id: `${id}-fields`,
        title: id,
        fields: fields.map((pointer) => ({
          pointer,
          label: pointer,
          exposure: "common",
          ...(widgets[pointer] ? { widget: widgets[pointer] } : {}),
        })),
      },
    ],
  });
  firstView(profile)["pages"] = [page("main", pointers), page("other", ["/version"])];
  const store = createDocumentStore();
  store.dispatch({ type: "replace", document: { ...store.getState(), appId: "mockapp", authored } });
  const listeners: ((snapshot: EvaluationSnapshot) => void)[] = [];
  const evaluation = {
    onOutdated: () => () => {},
    subscribe(next: (snapshot: EvaluationSnapshot) => void) {
      listeners.push(next);
      return () => undefined;
    },
    snapshot: () => null,
  } as unknown as EvaluationController;
  const host = document.createElement("div");
  document.body.appendChild(host);
  const shell = mountWorkflowShell(
    host,
    {
      engines: [{ app: "mockapp", status: "live", label: "Mock" }],
      engineData: {
        mockapp: { catalog: null, manifest: null, spec: null, authoringProfile: profile, authoringSchema: SCHEMA },
      },
    },
    { documentStore: store, evaluation }
  );
  const all = <T extends HTMLElement>(selector: string): T[] =>
    Array.from(shell.root.querySelectorAll<T>(`[data-shell-step] ${selector}`));
  const field = (pointer: string, index = 0): HTMLInputElement =>
    all<HTMLInputElement>(`[data-pointer='${pointer}']`)[index]!;
  return {
    shell,
    all,
    field,
    authored: () => JSON.parse(JSON.stringify(store.getState().authored)) as unknown,
    type(control: HTMLInputElement, value: string) {
      control.value = value;
      control.dispatchEvent(new Event("input", { bubbles: true }));
    },
    choose(pointer: string, title: string) {
      const select = all<HTMLSelectElement>(`[data-union-tag='${pointer}']`)[0]!;
      select.value = Array.from(select.options).find((option) => option.textContent === title)!.value;
      select.dispatchEvent(new Event("change"));
    },
    variant: (pointer: string) =>
      all<HTMLSelectElement>(`[data-union-tag='${pointer}']`)[0]?.selectedOptions[0]?.textContent,
    click: (selector: string) => all<HTMLButtonElement>(selector)[0]!.click(),
    evaluate() {
      const snapshot = { diagnostics: [], suggestedFixes: [], document: store.getState() };
      for (const listener of listeners) listener(snapshot as unknown as EvaluationSnapshot);
    },
  };
}

const CARDS = {
  "/materials": { name: "collection-card", major: 1, fallback: "optional", itemLabel: "Material", addLabel: "Add material" },
};

afterEach(() => document.body.replaceChildren());

describe("a block that has several types", () => {
  it("shows the fields of the tagged type and changes the tag with the type", () => {
    const view = mountCase({ materials: [{ Elastic: { model: "isotropic", E: 1 } }] }, ["/materials/0/Elastic"]);
    expect(view.variant("/materials/0/Elastic")).toBe("Iso");
    expect(view.field("/materials/0/Elastic/E").value).toBe("1");
    view.choose("/materials/0/Elastic", "Aniso");
    expect(view.authored()).toEqual({ materials: [{ Elastic: { model: "anisotropic" } }] });
    view.evaluate();
    expect(view.variant("/materials/0/Elastic")).toBe("Aniso");
    expect(view.field("/materials/0/Elastic/C11")).toBeDefined();
  });

  it("keeps the chosen type after an evaluation while the shared keys fit it", () => {
    const view = mountCase({ materials: [{ Plastic: { A: 1, B: 2, n: 3 } }] }, ["/materials/0/Plastic"]);
    expect(view.variant("/materials/0/Plastic")).toBe("JohnsonCook");
    view.choose("/materials/0/Plastic", "PowerLaw");
    expect(view.authored()).toEqual({ materials: [{ Plastic: { n: 3 } }] });
    view.evaluate();
    expect(view.variant("/materials/0/Plastic")).toBe("PowerLaw");
  });

  it("starts an absent block and keeps its empty fields after an evaluation", () => {
    const view = mountCase({ materials: [{}] }, ["/materials/0/Plastic"]);
    view.choose("/materials/0/Plastic", "PowerLaw");
    view.evaluate();
    view.type(view.field("/materials/0/Plastic/sigma0"), "2");
    expect(view.authored()).toEqual({ materials: [{ Plastic: { sigma0: 2 } }] });
  });

  it("offers every tag of a guided discriminator field", () => {
    const view = mountCase({ materials: [{ Elastic: { model: "anisotropic" } }] }, ["/materials/0/Elastic/model"]);
    const select = view.field("/materials/0/Elastic/model") as unknown as HTMLSelectElement;
    expect(select.selectedOptions[0]?.textContent).toBe("anisotropic");
    expect(Array.from(select.options).map((option) => option.textContent)).toEqual(["isotropic", "anisotropic"]);
  });

  it("recognises a list by its elements and keeps it when its type is chosen", () => {
    const view = mountCase({ rates: [1, 2, 3] }, ["/rates"]);
    expect(view.variant("/rates")).toBe("list of number");
    view.choose("/rates", "list of number");
    expect(view.authored()).toEqual({ rates: [1, 2, 3] });
  });
});

describe("lists and numbers", () => {
  it("fills a vector element by element across evaluations", () => {
    const view = mountCase({ spacing: 1 }, ["/spacing"]);
    view.choose("/spacing", "list of 3");
    view.type(view.field("/spacing/0"), "0.5");
    view.evaluate();
    view.type(view.field("/spacing/1"), "0.25");
    expect(view.authored()).toEqual({ spacing: [0.5, 0.25] });
  });

  it("keeps the other elements while one is cleared and typed again", () => {
    const view = mountCase({ spacing: [0.1, 0.2, 0.3] }, ["/spacing"]);
    view.type(view.field("/spacing/0"), "");
    expect(view.authored()).toEqual({ spacing: [null, 0.2, 0.3] });
    view.type(view.field("/spacing/0"), "5");
    expect(view.authored()).toEqual({ spacing: [5, 0.2, 0.3] });
  });

  it("does not drop a number that is still being typed", () => {
    const view = mountCase({ materials: [{ Thermal: { k: 5 } }] }, ["/materials/0/Thermal"]);
    const control = view.field("/materials/0/Thermal/k");
    control.focus();
    Object.defineProperty(control, "validity", { value: { badInput: true } });
    view.type(control, "");
    view.evaluate();
    expect(view.authored()).toEqual({ materials: [{ Thermal: { k: 5 } }] });
    expect(document.activeElement).toBe(control);
  });

  it("creates a missing list as a list", () => {
    const view = mountCase({}, ["/materials/0/Thermal"]);
    view.click("[data-add-block='/materials/0/Thermal']");
    expect(view.authored()).toEqual({ materials: [{ Thermal: {} }] });
  });

  it("adds an item as an object that can be filled", () => {
    const view = mountCase({}, ["/version"]);
    view.shell.setExpertMode(true);
    view.click("[data-add-row='/materials']");
    view.click("[data-add-block='/materials/0/Thermal']");
    expect(view.authored()).toEqual({ materials: [{ Thermal: {} }] });
  });
});

describe("fields that show the same data", () => {
  it("applies two edits of one card before an evaluation", () => {
    const view = mountCase({ materials: [{ id: 0 }] }, ["/materials"], CARDS);
    view.type(view.field("/materials/0/name"), "steel");
    view.type(view.field("/materials/0/id"), "4");
    view.click("[data-add-block='/materials/0/Thermal']");
    view.type(view.field("/materials/0/Thermal/k"), "2");
    expect(view.authored()).toEqual({ materials: [{ id: 4, name: "steel", Thermal: { k: 2 } }] });
  });

  it("updates a block when one of its fields is edited elsewhere on the page", () => {
    const view = mountCase({ materials: [{}] }, ["/materials/0/Thermal", "/materials/0/Thermal/tau"]);
    expect(view.all("[data-add-block]")).toHaveLength(1);
    view.type(view.field("/materials/0/Thermal/tau"), "3");
    expect(view.all("[data-add-block]")).toHaveLength(0);
    view.type(view.field("/materials/0/Thermal/k"), "1");
    expect(view.authored()).toEqual({ materials: [{ Thermal: { tau: 3, k: 1 } }] });
  });

  it("gives repeated fields different ids and keeps the focus on the edited one", () => {
    const view = mountCase({ materials: [{ Thermal: { tau: 1 } }] }, [
      "/materials/0/Thermal",
      "/materials/0/Thermal/tau",
    ]);
    const ids = view.all("[id]").map((element) => element.id);
    expect(new Set(ids).size).toBe(ids.length);
    view.field("/materials/0/Thermal/tau", 1).focus();
    view.evaluate();
    expect(document.activeElement).toBe(view.field("/materials/0/Thermal/tau", 1));
  });

  it("opens the complete editor with the latest guided edits", () => {
    const view = mountCase({ counts: [1] }, ["/counts"]);
    view.click("[data-add-row='/counts']");
    view.type(view.field("/counts/1"), "7");
    view.shell.setExpertMode(true);
    view.type(view.field("/counts/0"), "9");
    expect(view.authored()).toEqual({ counts: [9, 7] });
  });

  it("removes a block in the complete editor for good", () => {
    const view = mountCase({ materials: [{ Thermal: { k: 1 } }], counts: [1, 2, 3] }, ["/version"]);
    view.shell.setExpertMode(true);
    view.click("[data-remove-block='/materials/0/Thermal']");
    view.click("[data-remove-row='/counts/0']");
    view.evaluate();
    expect(view.authored()).toEqual({ materials: [{}], counts: [2, 3] });
    expect(view.all("[data-add-block='/materials/0/Thermal']")).toHaveLength(1);
  });
});

describe("absent values", () => {
  it("does not report an unset constant", () => {
    const view = mountCase({}, ["/version"]);
    expect(view.field("/version").getAttribute("aria-invalid")).toBeNull();
  });
});
