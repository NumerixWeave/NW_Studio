import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import { cloneJson, jsonEqual } from "../../src/platform/document_store.ts";
import type { Diagnostic } from "../../src/platform/api.generated.ts";
import { renderSchemaEditor } from "../../src/schema/schema_editor.ts";
import { findUnsupportedMandatory } from "../../src/schema/schema_resolver.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";

const FIXTURE = resolve(dirname(fileURLToPath(import.meta.url)), "fixtures/schema_bundle.json");

function mount(): HTMLElement {
  const el = document.createElement("div");
  document.body.appendChild(el);
  return el;
}

afterEach(() => {
  document.body.replaceChildren();
});

function diag(pointer: string, message: string): Diagnostic {
  return {
    code: "test",
    message,
    pointer,
    normalized_pointer: null,
    severity: "error",
    source: "schema",
    span: null,
    fixes: [],
  };
}

describe("schema fixture matrix", () => {
  it("renders the mock SchemaBundle without mutating the document or injecting defaults", () => {
    const bundle = JSON.parse(readFileSync(FIXTURE, "utf8")) as { root: JsonSchema };
    const document = {};
    const snapshot = cloneJson(document);
    const container = mount();
    const patches: unknown[] = [];
    const binding = renderSchemaEditor({
      schema: bundle.root,
      document,
      container,
      onPatch: (ops) => patches.push(...ops),
    });

    expect(findUnsupportedMandatory(bundle.root)).toEqual([]);
    expect(jsonEqual(document, snapshot)).toBe(true);
    expect(document).toBe(document);
    expect(patches).toEqual([]);

    expect(container.querySelector('[data-pointer="/mesh"]')).toBeTruthy();
    expect(container.querySelector('[data-pointer="/mesh/path"]')).toBeTruthy();
    expect(container.querySelector('[data-pointer="/solver/max_iterations"]')).toBeTruthy();
    expect(container.querySelector('[data-pointer="/mode"]')).toBeTruthy();
    expect(binding.pathIndex.get("/mesh/path")).toBeTruthy();

    const mode = container.querySelector<HTMLSelectElement>('[data-pointer="/mode"]')!;
    expect(mode.value).toBe("");
    expect(container.textContent).toMatch(/Default: explicit/);
    expect(container.textContent).toMatch(/Default: 100/);
  });
});

describe("default side-effect", () => {
  it("does not write defaults, const, or required object shells on render or no-op", () => {
    const schema: JsonSchema = {
      type: "object",
      required: ["name"],
      properties: {
        name: { type: "string", default: "case" },
        flag: { type: "boolean", default: true },
        frozen: { const: "lock" },
        count: { type: "integer", default: 3 },
      },
    };
    const document: Record<string, unknown> = {};
    const snapshot = cloneJson(document);
    const container = mount();
    renderSchemaEditor({ schema, document, container });
    expect(document).toEqual(snapshot);
    expect(document).toEqual({});
  });
});

describe("array/map pointer tests", () => {
  it("emits escaped JSON Pointer paths for array indices and slashy map keys", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        materials: {
          type: "array",
          items: {
            type: "object",
            properties: { id: { type: "string" } },
          },
        },
        tags: {
          type: "object",
          additionalProperties: { type: "number" },
        },
      },
    };
    const document = {
      materials: [{ id: "steel" }],
      tags: { "a/b": 1, "m~n": 2 },
    };
    const snapshot = cloneJson(document);
    const container = mount();
    const patches: { path: string }[] = [];
    const binding = renderSchemaEditor({
      schema,
      document,
      container,
      onPatch: (ops) => patches.push(...ops),
    });

    expect(binding.pathIndex.get("/materials/0/id")).toBeTruthy();
    expect(binding.pathIndex.get("/tags/a~1b")).toBeTruthy();
    expect(binding.pathIndex.get("/tags/m~0n")).toBeTruthy();
    expect(container.querySelector('[data-pointer="/tags/a~1b"]')).toBeTruthy();

    const id = container.querySelector<HTMLInputElement>('[data-pointer="/materials/0/id"]')!;
    id.value = "alu";
    id.dispatchEvent(new Event("input"));
    expect(document).toEqual(snapshot);
    expect(patches.some((op) => op.path === "/materials/0/id" || op.path === "/materials")).toBe(true);

    container.querySelector<HTMLButtonElement>('[data-add-row="/materials"]')!.click();
    expect(document).toEqual(snapshot);
    expect(container.querySelector('[data-pointer="/materials/1/id"]')).toBeTruthy();
  });
});

describe("objects, tuples, enums, const, nullable, oneOf", () => {
  it("renders a tuple as indexed slots without injecting a vector", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        origin: {
          type: "array",
          prefixItems: [{ type: "number" }, { type: "number" }, { type: "number" }],
          items: false,
        },
      },
    };
    const document = {};
    const container = mount();
    const patches: unknown[] = [];
    renderSchemaEditor({
      schema,
      document,
      container,
      onPatch: (ops) => patches.push(...ops),
    });
    expect(document).toEqual({});
    expect(container.querySelector('[data-schema-kind="tuple"]')).toBeTruthy();
    const slot = container.querySelector<HTMLInputElement>('[data-pointer="/origin/0"]')!;
    slot.value = "1.5";
    slot.dispatchEvent(new Event("input"));
    expect(document).toEqual({});
    expect(patches.length).toBeGreaterThan(0);
  });

  it("renders nullable, const, and discriminated oneOf without injecting a tag", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        note: { type: ["string", "null"] },
        kind: { const: "case" },
        model: {
          oneOf: [
            {
              title: "iso",
              type: "object",
              properties: {
                type: { const: "iso" },
                E: { type: "number" },
              },
              required: ["type"],
            },
            {
              title: "aniso",
              type: "object",
              properties: {
                type: { const: "aniso" },
                C: { type: "number" },
              },
              required: ["type"],
            },
          ],
          discriminator: {
            propertyName: "type",
            mapping: { iso: "#", aniso: "#" },
          },
        },
      },
    };
    const document = { model: {} };
    const snapshot = cloneJson(document);
    const container = mount();
    renderSchemaEditor({ schema, document, container });
    expect(document).toEqual(snapshot);
    const union = container.querySelector<HTMLSelectElement>("[data-union-tag='/model']")!;
    expect(union.value).toBe("");
    union.value = "1";
    union.dispatchEvent(new Event("change"));
    expect(document).toEqual(snapshot);
  });
});

describe("unsupported constructs", () => {
  it("shows an actionable error instead of an any field", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        ok: { type: "string" },
        bad: { if: { const: true }, then: { type: "string" } },
      },
    };
    const container = mount();
    renderSchemaEditor({ schema, document: {}, container });
    const unsupported = container.querySelector('[data-schema-kind="unsupported"]')!;
    expect(unsupported).toBeTruthy();
    expect(unsupported.textContent).toMatch(/Unsupported JSON Schema construct `if`/);
    expect(container.querySelector('[data-pointer="/ok"]')).toBeTruthy();
    expect(container.querySelector("textarea[data-pointer='/bad']")).toBeNull();
  });
});

describe("recursive/cyclic-ref", () => {
  it("does not expand empty recursive children", () => {
    const node: JsonSchema = {
      type: "object",
      properties: {
        v: { type: "number" },
        next: { $ref: "#/$defs/node" },
      },
    };
    const schema: JsonSchema = { $defs: { node }, $ref: "#/$defs/node" };
    const container = mount();
    renderSchemaEditor({ schema, document: { v: 1 }, container });
    expect(container.querySelector('[data-pointer="/v"]')).toBeTruthy();
    expect(container.querySelector('[data-schema-kind="recursive"]')).toBeTruthy();
    expect(container.querySelectorAll("[data-pointer='/v']").length).toBe(1);
  });
});

describe("diagnostic binding", () => {
  it("binds to the nearest concrete control and keeps unbound issues", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        mesh: {
          type: "object",
          properties: { path: { type: "string" } },
        },
      },
    };
    const container = mount();
    const binding = renderSchemaEditor({
      schema,
      document: { mesh: { path: "" } },
      container,
    });
    const unbound = binding.applyDiagnostics([
      diag("/mesh/path", "path required"),
      diag("/mesh/path/extra", "deeper"),
      diag("/not/here", "document-level leftover"),
    ]);
    const path = container.querySelector<HTMLInputElement>('[data-pointer="/mesh/path"]')!;
    expect(path.getAttribute("aria-invalid")).toBe("true");
    expect(path.getAttribute("aria-describedby") ?? "").toMatch(/msg/);
    expect(unbound.map((d) => d.pointer)).toEqual(["/not/here"]);
    expect(container.querySelector("[data-schema-unbound-issues]")?.textContent).toMatch(
      /document-level leftover/
    );
  });
});

describe("FieldSpec migration coverage", () => {
  it("covers the form_renderer primitives, nested object, and array-of-objects cases via schema", () => {
    const schema: JsonSchema = {
      type: "object",
      properties: {
        steps: { type: "integer" },
        tol: { type: "number" },
        label: { type: "string" },
        enabled: { type: "boolean" },
        mode: { enum: ["a", "b", "c"] },
        mesh: {
          type: "object",
          properties: {
            file: { type: "string" },
            element_type: { enum: ["hex8", "tet4"] },
          },
        },
        materials: {
          type: "array",
          items: {
            type: "object",
            properties: { name: { type: "string" } },
          },
        },
      },
    };
    const container = mount();
    const binding = renderSchemaEditor({
      schema,
      document: { materials: [{ name: "steel" }] },
      container,
    });
    expect(container.querySelector('[data-pointer="/steps"]')).toBeTruthy();
    expect(container.querySelector('[data-pointer="/enabled"]')?.getAttribute("role")).toBe("switch");
    expect(container.querySelector('[data-pointer="/mesh/file"]')).toBeTruthy();
    expect(binding.pathIndex.get("/materials/0/name")).toBeTruthy();
    expect(container.querySelector("fieldset[data-pointer='/mesh']")?.querySelector("legend")?.textContent).toBe(
      "mesh"
    );
  });
});
