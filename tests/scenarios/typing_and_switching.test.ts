import { afterEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import type { Template } from "../../src/platform/api.generated.ts";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { createEvaluationController } from "../../src/platform/evaluation_controller.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { mountWorkflowShell, type WorkflowShellOptions } from "../../src/workflows/workflow_shell.ts";
import { firstView, loadMockAuthoringProfile } from "../authoring/helpers.ts";

const SCHEMA: JsonSchema = {
  type: "object",
  properties: {
    version: { type: "string" },
    dt: { type: "number" },
    steps: { type: "integer" },
    free: {},
    value: { anyOf: [{ type: "number" }, { $ref: "#/$defs/Ramp" }] },
    orders: { type: "object", additionalProperties: { type: "number" } },
    params: { oneOf: [{ $ref: "#/$defs/Ramp" }, { $ref: "#/$defs/Table" }] },
    supports: { type: "array", items: { $ref: "#/$defs/Support" } },
  },
  $defs: {
    Ramp: { type: "object", title: "Ramp", properties: { end: { type: "number" } }, required: ["end"], additionalProperties: false },
    Table: { type: "object", title: "Table", properties: { rows: { type: "integer" } }, required: ["rows"], additionalProperties: false },
    Support: {
      type: "object",
      title: "Support",
      properties: { region: { type: "string" }, axis: { type: "integer" } },
      required: ["region"],
      additionalProperties: false,
    },
  },
};

const FIELDS = [
  { pointer: "/dt" },
  { pointer: "/steps" },
  { pointer: "/value" },
  { pointer: "/orders" },
  { pointer: "/params", widget: { name: "field-group", major: 1, fallback: "optional" } },
  {
    pointer: "/supports",
    widget: {
      name: "collection-card",
      major: 1,
      fallback: "optional",
      itemWidgets: [{ pointer: "region", name: "resource-reference", major: 1, label: "Support region" }],
    },
  },
  { pointer: "/supports/0/region", widget: { name: "resource-reference", major: 1, fallback: "optional" } },
];

function profileOf(app: string): unknown {
  const profile = loadMockAuthoringProfile();
  const page = (id: string, fields: Array<{ pointer: string; widget?: unknown }>) => ({
    id,
    title: id,
    actions: [],
    blocks: [{ id: `${id}-fields`, title: id, fields: fields.map((field) => ({ label: field.pointer, exposure: "common", ...field })) }],
  });
  firstView(profile)["pages"] = [page("main", FIELDS), page("other", [{ pointer: "/version" }])];
  (profile["document_schema"] as Record<string, unknown>)["schema_id"] = `schema-${app}`;
  return profile;
}

type Request = <T>(path: string, body?: unknown) => Promise<T>;

function evaluationOf(body: unknown): unknown {
  const document = (body as { document: Record<string, unknown> }).document;
  return { valid: true, diagnostics: [], suggested_fixes: [], ui_state: [], document: { ...document, normalized: document["authored"] } };
}

function mountCase(authored: unknown, options: WorkflowShellOptions = {}, request?: Request) {
  const store = createDocumentStore();
  store.dispatch({ type: "replace", document: { ...store.getState(), appId: "a", schemaId: "schema-a", authored } });
  const evaluation = createEvaluationController({
    store,
    transport: { request: request ?? (async (_path, body) => evaluationOf(body) as never) },
    debounceMs: 5,
  });
  const host = document.createElement("div");
  document.body.appendChild(host);
  const engine = (app: string) => ({ catalog: null, manifest: null, spec: null, authoringProfile: profileOf(app), authoringSchema: SCHEMA });
  const shell = mountWorkflowShell(
    host,
    {
      engines: [{ app: "a", status: "live", label: "A" }, { app: "b", status: "live", label: "B" }],
      engineData: { a: engine("a"), b: engine("b") },
    },
    { documentStore: store, evaluation, initialAppId: "a", ...options }
  );
  const find = <T extends HTMLElement>(selector: string): T => shell.root.querySelector<T>(selector)!;
  return {
    shell,
    store,
    evaluation,
    find,
    field: <T extends HTMLElement = HTMLInputElement>(pointer: string) => find<T>(`[data-shell-step] :is(input, textarea)[data-pointer='${pointer}']`),
    all: (selector: string) => Array.from(shell.root.querySelectorAll<HTMLElement>(selector)),
    authored: () => store.getState().authored as Record<string, unknown>,
  };
}

function type(control: HTMLInputElement | HTMLTextAreaElement, text: string): void {
  control.focus();
  control.value = text;
  control.dispatchEvent(new Event("input", { bubbles: true }));
}

const settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve, 60));

afterEach(() => document.body.replaceChildren());

describe("typing while the service evaluates", () => {
  it("leaves the control in place until the user leaves it", async () => {
    const view = mountCase({ dt: 1 });
    await settle();
    const control = view.field("/dt");
    type(control, "0");
    await settle();
    expect(view.evaluation.snapshot()?.result.document?.authored).toEqual({ dt: 0 });
    expect(view.field("/dt")).toBe(control);
    type(control, "0.025");
    control.blur();
    await settle();
    expect(view.field("/dt")).not.toBe(control);
    expect(view.field("/dt").value).toBe("0.025");
    expect(view.authored()).toEqual({ dt: 0.025 });
  });

  it("delivers the click that ends the typing before it draws the page", async () => {
    const view = mountCase({ dt: 1 });
    await settle();
    type(view.field("/dt"), "2");
    await settle();
    const add = view.find<HTMLButtonElement>("[data-add-card='/supports']");
    add.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    view.field("/dt").blur();
    await settle();
    expect(add.isConnected).toBe(true);
    add.dispatchEvent(new Event("pointerup", { bubbles: true }));
    add.click();
    await settle();
    expect(view.authored()["supports"]).toHaveLength(1);
    expect(add.isConnected).toBe(false);
  });

  it("keeps the name of a new entry that is not added yet", async () => {
    const view = mountCase({ orders: { a: 1 } });
    await settle();
    type(view.field("/dt"), "2");
    const key = view.find<HTMLInputElement>("[id$='-new-key']");
    type(key, "surf");
    await settle();
    expect(key.isConnected).toBe(true);
    expect(key.value).toBe("surf");
  });

  it("keeps the number field of a number-or-block value that is emptied", async () => {
    const view = mountCase({ value: 0 });
    await settle();
    type(view.field("/value"), "");
    view.field("/value").blur();
    await settle();
    expect(view.authored()).toEqual({});
    type(view.field("/value"), "5");
    expect(view.authored()).toEqual({ value: 5 });
  });

  it("reads exponents in integer fields", () => {
    const view = mountCase({ steps: 1 });
    type(view.field("/steps"), "1e3");
    expect(view.authored()).toEqual({ steps: 1000 });
  });
});

describe("widgets on real schema shapes", () => {
  it("shows one control for a property that an item widget owns", () => {
    const view = mountCase({ supports: [{ region: "bottom", axis: 1 }] });
    const card = view.find("[data-card-index='0']");
    const inputs = Array.from(card.querySelectorAll<HTMLInputElement>("input")).map((input) => input.value);
    expect(inputs.filter((value) => value === "bottom")).toHaveLength(1);
    expect(card.querySelectorAll("[data-pointer='/supports/0/region']").length).toBeLessThanOrEqual(1);
    type(view.field("/supports/0/axis"), "2");
    expect(view.authored()).toEqual({ supports: [{ region: "bottom", axis: 2 }] });
  });

  it("gives every control its own id", () => {
    const view = mountCase({ supports: [{ region: "bottom" }], params: { end: 1 }, orders: { a: 1 } });
    const ids = view.all("[data-shell-step] [id]").map((element) => element.id);
    expect(ids.filter((id, index) => ids.indexOf(id) !== index)).toEqual([]);
  });

  it("offers the variants of a block in a field group", () => {
    const view = mountCase({ params: { rows: 3 } });
    const select = view.find<HTMLSelectElement>("[data-union-tag='/params']");
    expect(select.selectedOptions[0]!.textContent).toBe("Table");
    expect(view.field("/params/rows").type).toBe("number");
  });
});

describe("switching documents and applications", () => {
  it("does not put typed text of the old document into the new one", () => {
    const view = mountCase({ free: { old: 1 } });
    view.shell.setExpertMode(true);
    view.field<HTMLTextAreaElement>("/free").focus();
    view.shell.syncDocument({ ...view.store.getState(), authored: { free: { fresh: 2 } } });
    expect(JSON.parse(view.field<HTMLTextAreaElement>("/free").value)).toEqual({ fresh: 2 });
  });

  it("clears the search for another application, and keeps it after a save", () => {
    const view = mountCase({ dt: 1 });
    view.shell.setExpertMode(true);
    const search = (): HTMLInputElement => view.find("[data-expert-search]");
    type(search(), "dt");
    view.shell.syncDocument({ ...view.store.getState(), dirty: false });
    expect(search().value).toBe("dt");
    view.shell.selectEngine("b");
    view.shell.setExpertMode(true);
    expect(search().value).toBe("");
  });

  it("ignores an evaluation of the closed document", async () => {
    const answers: Array<() => void> = [];
    const request: Request = (_path, body) =>
      new Promise((resolve) => answers.push(() => resolve(evaluationOf(body) as never)));
    const view = mountCase({ dt: 1 }, {}, request);
    view.store.dispatch({ type: "close" });
    view.store.dispatch({ type: "replace", document: { ...view.store.getState(), appId: "a", schemaId: "schema-a", authored: { dt: 1 } } });
    await vi.waitFor(() => expect(answers).toHaveLength(1));
    view.shell.selectEngine("b");
    answers[0]!();
    await Promise.resolve();
    await Promise.resolve();
    expect(view.store.getState()).toMatchObject({ appId: "b", schemaId: "schema-b" });
    expect(view.store.getState().normalized).not.toEqual({ dt: 1 });
  });

  it("closes the examples of the previous application", async () => {
    const template = { id: "x", title: "x", description: "", validation_status: "valid", body: { kind: "document", document: { dt: 9 } } };
    const view = mountCase({ dt: 1 }, { loadTemplates: async () => [template as unknown as Template] });
    view.find<HTMLButtonElement>("[data-new-from-example]").click();
    await vi.waitFor(() => expect(view.find("[data-template='x']")).not.toBeNull());
    const pick = view.find<HTMLButtonElement>("[data-template='x']");
    view.shell.selectEngine("b");
    expect(view.find("[data-template-picker]")).toBeNull();
    pick.click();
    expect(view.authored()).toEqual({});
  });

  it("asks in the page before unsaved changes are lost", async () => {
    const view = mountCase({ dt: 1 });
    type(view.field("/dt"), "3");
    const answer = (value: string): void =>
      document.querySelector<HTMLButtonElement>(`[data-confirm-answer='${value}']`)!.click();
    view.shell.selectEngine("b");
    expect(view.store.getState().appId).toBe("a");
    answer("cancel");
    await settle();
    expect(view.authored()).toEqual({ dt: 3 });
    view.shell.selectEngine("b");
    answer("confirm");
    await vi.waitFor(() => expect(view.store.getState().appId).toBe("b"));
    expect(document.querySelector("[data-confirm-dialog]")).toBeNull();
  });
});
