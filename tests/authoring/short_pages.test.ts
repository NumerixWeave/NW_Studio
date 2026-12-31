/** The short form of the guided pages: what stays in view, summaries, page state and search. */

import { afterEach, describe, expect, it, vi } from "vitest";
import type { AuthoringPage } from "../../src/authoring/authoring_types.ts";
import { renderAuthoringPage, type BlockRenderOptions } from "../../src/authoring/block_renderer.ts";
import { anyPosition, essentialPointers } from "../../src/authoring/page_fields.ts";
import { pageOf, pageStatus, pageSummary } from "../../src/authoring/page_summary.ts";
import { createDocumentStore, type SimulationDocument } from "../../src/platform/document_store.ts";
import { createCompactView } from "../../src/schema/compact_view.ts";
import { searchFields } from "../../src/schema/field_index.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { createFieldSearch } from "../../src/workflows/field_search.ts";

const schema: JsonSchema = {
  type: "object",
  properties: {
    solver: { $ref: "#/$defs/SolverConfig" },
    items: { type: "array", items: { $ref: "#/$defs/ItemConfig" } },
  },
  $defs: {
    SolverConfig: {
      type: "object",
      title: "SolverConfig",
      required: ["total"],
      properties: {
        total: { type: "number", title: "Total time" },
        step: { type: "number", title: "Step" },
        tolerance: { type: "number", title: "Tolerance", default: 1e-6, description: "Relative residual." },
        fused: { type: "boolean", title: "Fused", default: true },
        mode: { type: "string", enum: ["fast", "safe"], default: "safe" },
      },
    },
    ItemConfig: { type: "object", title: "ItemConfig", properties: { kind: { type: "string" }, size: { type: "number" } } },
  },
} as JsonSchema;

const kinds = [{ label: "Kind A", value: "a" }, { label: "Kind B", value: "b", available: false }];

const base = { description: "", widget: null, catalog_id: "", visible_when: null, enabled_when: null };

function page(id: string, fields: Partial<AuthoringPage["blocks"][0]["fields"][0]>[], completion: unknown[] = []): AuthoringPage {
  return {
    id,
    title: id,
    description: "",
    actions: [],
    visible_when: null,
    blocks: [
      {
        id: `${id}-block`,
        title: id,
        fields: fields.map((field) => ({ label: "", exposure: "common", ...base, ...field })),
        description: "",
        exposure: "common",
        visible_when: null,
        completion,
        kind: "field-group",
        fallback: "optional",
      },
    ],
  } as unknown as AuthoringPage;
}

const group = { name: "field-group", major: 1, fallback: "optional", extras: {} } as never;
const cards = { name: "collection-card", major: 1, fallback: "optional", extras: { itemLabel: "Item" } } as never;
const solver = page("Solver", [
  { pointer: "/solver", label: "Solver", widget: group },
  { pointer: "/solver/step", label: "Time step", exposure: "essential" },
  { pointer: "/solver/tolerance", label: "Tolerance" },
]);
const items = page("Items", [{ pointer: "/items", label: "Items", widget: cards }]);

function mount(target: AuthoringPage, document_: unknown, extra: Partial<BlockRenderOptions> = {}) {
  const host = document.createElement("div");
  document.body.appendChild(host);
  const essential = essentialPointers(target);
  const compact = createCompactView({
    isEssential: (pointer) => essential.has(anyPosition(pointer)),
    choicesOf: (pointer) => (anyPosition(pointer) === anyPosition("/items/0/kind") ? kinds : undefined),
  });
  const draw = (value: unknown, more: Partial<BlockRenderOptions> = {}) =>
    renderAuthoringPage(target, host, { document: value, schema, compact, onFieldChange: vi.fn(), onPatch: vi.fn(), ...extra, ...more });
  draw(document_);
  const at = (pointer: string) => host.querySelectorAll<HTMLElement>(`[data-pointer='${pointer}']`);
  const waits = (pointer: string) => at(pointer)[0]!.closest("details.nw-more") !== null;
  return { host, draw, at, waits };
}

function doc(authored: unknown, change: Partial<SimulationDocument> = {}): SimulationDocument {
  return { ...createDocumentStore().getState(), authored, ...change };
}

const error = (pointer: string) => ({ severity: "error", pointer, message: "wrong", code: "x", source: "provider" }) as never;

afterEach(() => document.body.replaceChildren());

describe("short pages", () => {
  it("shows each field once, and keeps required, essential and filled fields in view", () => {
    const view = mount(solver, { solver: { total: 1, mode: "fast" } });
    for (const name of ["total", "step", "tolerance", "fused", "mode"]) expect(view.at(`/solver/${name}`)).toHaveLength(1);
    expect(["total", "step", "mode"].map((name) => view.waits(`/solver/${name}`))).toEqual([false, false, false]);
    expect(["tolerance", "fused"].map((name) => view.waits(`/solver/${name}`))).toEqual([true, true]);
    expect(view.host.querySelector("details.nw-more > summary")!.textContent).toBe("More options (2)");
    expect(view.host.textContent).not.toContain("SolverConfig");
  });

  it("does not move a field while the page is open", () => {
    const view = mount(solver, { solver: { total: 1, mode: "fast" } });
    view.draw({ solver: { total: 1, tolerance: 1e-3 } });
    expect(view.waits("/solver/tolerance")).toBe(true);
    expect(view.waits("/solver/mode")).toBe(false);
  });

  it("opens the section of a field with an error", () => {
    const view = mount(solver, { solver: { total: 1 } });
    expect(view.host.querySelector<HTMLDetailsElement>("details.nw-more")!.open).toBe(false);
    view.draw({ solver: { total: 1 } }, { diagnostics: [error("/solver/tolerance")] });
    const more = view.host.querySelector<HTMLDetailsElement>("details.nw-more")!;
    expect(more.open).toBe(true);
    expect(more.querySelector("summary")!.textContent).toContain("1 needs attention");
  });

  it("shows the value that applies when a field is not set", () => {
    const view = mount(solver, { solver: { total: 1 } });
    expect((view.at("/solver/fused")[0] as HTMLInputElement).checked).toBe(true);
    const mode = view.at("/solver/mode")[0] as HTMLSelectElement;
    expect(mode.selectedOptions[0]!.textContent).toBe("safe (default)");
    expect(view.host.textContent).not.toContain("provider patch");
  });

  it("offers the choices of the provider in every card, and keeps a value it does not list", () => {
    const view = mount(items, { items: [{ kind: "a" }, { kind: "own" }] });
    const [first, second] = [0, 1].map((index) => view.at(`/items/${index}/kind`)[0] as HTMLSelectElement);
    expect([...first!.options].map((option) => [option.textContent, option.disabled])).toEqual([["Kind A", false], ["Kind B", true]]);
    expect(second!.selectedOptions[0]!.textContent).toBe("own");
  });

  it("decides again about the fields of a card that moves up", () => {
    const view = mount(items, { items: [{ kind: "a" }, { kind: "b", size: 7 }] });
    expect(view.waits("/items/0/size")).toBe(true);
    view.host.querySelector<HTMLElement>("[data-remove-card='0']")!.click();
    expect(view.waits("/items/0/size")).toBe(false);
  });

  it("keeps a card open after its error is corrected", () => {
    const many = { items: [{ kind: "a", size: 2 }, { kind: "b" }] };
    const view = mount(items, many, { diagnostics: [error("/items/0/size")] });
    view.draw(many, { diagnostics: [] });
    expect(view.host.querySelector<HTMLElement>(".nw-widget-cards__content")!.hidden).toBe(false);
  });

  it("folds the cards of a list, but not a single card or one with an error", () => {
    const many = { items: [{ kind: "a", size: 2 }, { kind: "b" }] };
    const view = mount(items, many);
    const contents = () => [...view.host.querySelectorAll<HTMLElement>(".nw-widget-cards__content")].map((node) => node.hidden);
    expect(contents()).toEqual([true, true]);
    expect(view.host.querySelector(".nw-widget-cards__folding p")!.textContent).toBe("a · size 2");
    view.host.querySelector<HTMLElement>("[data-toggle-card='1']")!.click();
    view.draw(many);
    expect(contents()).toEqual([true, false]);
    view.draw(many, { diagnostics: [error("/items/0/size")] });
    expect(contents()).toEqual([false, false]);
    view.draw({ items: [{ kind: "a" }] });
    expect(contents()).toEqual([false]);
  });
});

describe("state and summary of a page", () => {
  const pages = [solver, items];

  it("calls a page valid only after a check of the current document", () => {
    const authored = { solver: { total: 1 } };
    expect(pageStatus(pages, solver, doc(authored))).toBeNull();
    expect(pageStatus(pages, solver, doc(authored, { valid: true }))).toEqual({ tone: "ok", text: "Valid" });
    const failed = doc(authored, { valid: false, diagnostics: [error("/solver/step")] });
    expect(pageStatus(pages, solver, failed)).toEqual({ tone: "problem", text: "1 to fix" });
    expect(pageStatus(pages, items, failed)).toBeNull();
  });

  it("forgets the last check when the document changes", () => {
    const store = createDocumentStore(doc({ solver: { total: 1 } }, { valid: true }));
    store.dispatch({ type: "patch", ops: [{ op: "replace", path: "/solver/total", value: 2 }] });
    expect(pageStatus(pages, solver, store.getState())).toBeNull();
    store.dispatch({ type: "replace", document: { ...store.getState(), valid: true, diagnostics: [] } });
    expect(pageStatus(pages, solver, store.getState())?.text).toBe("Valid");
    store.dispatch({ type: "replace", document: { ...store.getState(), authored: {} } });
    expect(store.getState().valid).toBeNull();
  });

  it("finds the page of a pointer and sums a page up", () => {
    expect(pageOf(pages, "/items/3/size")).toBe(items);
    expect(pageOf(pages, "/other")).toBeUndefined();
    expect(pageSummary(solver, { solver: { step: 0.5 } }, schema)).toBe("Time step 0.5");
    expect(pageSummary(items, { items: [{ kind: "a" }, { kind: "b" }] }, schema)).toBe("Items: 2 (a, b)");
    expect(pageSummary(page("Grid", [{ pointer: "/dims", label: "Size" }]), { dims: [64, 32] }, schema)).toBe("Size: 64, 32");
    const mesh = { file: "/a/long/folder/name/that/goes/on/plate_with_hole.msh" };
    expect(pageSummary(page("Mesh", [{ pointer: "/file", label: "File" }]), mesh, schema)).toMatch(/plate_with_hole\.msh$/);
    expect(pageSummary(items, {}, schema)).toBe("Nothing set yet");
  });
});

describe("search for a setting", () => {
  it("finds fields by name, path and description, names first", () => {
    expect(searchFields(schema, "tolerance").hits.map((hit) => hit.pointer)).toEqual(["/solver/tolerance"]);
    expect(searchFields(schema, "solver step").hits[0]!.pointer).toBe("/solver/step");
    expect(searchFields(schema, "residual").hits[0]!.pointer).toBe("/solver/tolerance");
    expect(searchFields(schema, "size").hits[0]!.pointer).toBe("/items/*/size");
    expect(searchFields(schema, "nothing like it").total).toBe(0);
  });

  it("does not loop on a schema that refers to itself", () => {
    const loop = { type: "object", properties: { child: { $ref: "#/$defs/N" } }, $defs: { N: { type: "object", properties: { child: { $ref: "#/$defs/N" }, leaf: { type: "string" } } } } } as JsonSchema;
    expect(searchFields(loop, "leaf").total).toBeGreaterThan(0);
  });

  it("leads to the picked field", () => {
    const onPick = vi.fn();
    const search = createFieldSearch({ schema: () => schema, onPick });
    document.body.appendChild(search.root);
    const input = search.root.querySelector("input")!;
    input.value = "tolerance";
    input.dispatchEvent(new Event("input"));
    search.root.querySelector<HTMLElement>("[data-field-hit]")!.click();
    expect(onPick).toHaveBeenCalledWith("/solver/tolerance");
  });
});
