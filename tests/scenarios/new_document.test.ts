vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { afterEach, describe, expect, it, vi } from "vitest";
import type { Template } from "../../src/platform/api.generated.ts";
import { createDocumentStore, toDocumentEnvelopeInput } from "../../src/platform/document_store.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { mountWorkflowShell, type WorkflowShellOptions } from "../../src/workflows/workflow_shell.ts";
import { firstPages, loadMockAuthoringProfile } from "../authoring/helpers.ts";

const SCHEMA: JsonSchema = {
  type: "object",
  properties: {
    mode: { enum: ["explicit", "slab"], experimental_values: ["slab"] },
    mesh: { type: "object", properties: { path: { type: "string" }, units: { type: "string" } } },
    solver: { type: "object", properties: { rtol: { type: "number" } } },
  },
};

function template(id: string, document: unknown, extra: Record<string, unknown> = {}): Template {
  return {
    id,
    title: id,
    description: "An example.",
    applies_to: {},
    body: { kind: "document", document },
    evidence: [],
    diagnostics: [],
    runnable: true,
    validation_status: "valid",
    ...extra,
  } as unknown as Template;
}

function mountCase(options: Partial<WorkflowShellOptions> = {}) {
  const profile = loadMockAuthoringProfile();
  const store = createDocumentStore();
  const host = document.createElement("div");
  document.body.appendChild(host);
  const shell = mountWorkflowShell(
    host,
    {
      engines: [{ app: "mockapp", status: "live", label: "Mock" }],
      engineData: {
        mockapp: {
          catalog: null,
          manifest: null,
          spec: null,
          authoringProfile: profile,
          authoringSchema: SCHEMA,
          authoringCatalogs: [
            {
              id: "length-units",
              entries: [
                { label: "mm", value: "mm" },
                { label: "furlong", value: "furlong", experimental: true },
              ],
            },
          ],
        },
      },
    },
    { documentStore: store, ...options }
  );
  return { shell, store, profile, find: <T extends HTMLElement>(selector: string) => shell.root.querySelector<T>(selector) };
}

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

describe("a new document", () => {
  it("carries the provider's schema identity", () => {
    const { store } = mountCase();
    expect(toDocumentEnvelopeInput(store.getState())).toMatchObject({
      app_id: "mockapp",
      schema_id: "https://numerixweave.invalid/schemas/mockapp/case",
      schema_version: { major: 1, minor: 2, patch: 0 },
    });
  });

  it("starts from an example and keeps the example's folder", async () => {
    const example = template("tension", { mode: "slab", allow_experimental: true }, { source_path: "demos/01/config.yaml" });
    const patchOnly = { ...template("patch", null), body: { kind: "patch", patch: [] } } as unknown as Template;
    const view = mountCase({ loadTemplates: async () => [example, patchOnly] });
    view.find<HTMLButtonElement>("[data-new-from-example]")!.click();
    await vi.waitFor(() => expect(view.find("[data-template='tension']")).not.toBeNull());
    expect(view.find("[data-template='patch']")).toBeNull();
    expect(view.find("[data-template-picker]")!.textContent).toContain("Experimental");
    view.find<HTMLButtonElement>("[data-template='tension']")!.click();
    const document = view.store.getState();
    expect(document.authored).toEqual({ mode: "slab", allow_experimental: true });
    expect(document.source?.path).toBe("demos/01/config.yaml");
    expect(document.schemaId).not.toBe("");
    expect(view.find("[data-template-picker]")).toBeNull();
  });

  it("looks for the files of an example where an installed package keeps it", async () => {
    const places = { source_path: "demos/01/config.yaml", source_file: "/env/tifem/demos/01/config.yaml" };
    const view = mountCase({ loadTemplates: async () => [template("a", { mode: "slab" }, places)] });
    view.find<HTMLButtonElement>("[data-new-from-example]")!.click();
    await vi.waitFor(() => expect(view.find("[data-template='a']")).not.toBeNull());
    expect(view.find("[data-template-picker]")!.textContent).toContain("demos/01/config.yaml");
    view.find<HTMLButtonElement>("[data-template='a']")!.click();
    expect(view.store.getState().source?.path).toBe("/env/tifem/demos/01/config.yaml");
  });

  it("keeps unsaved changes when the user declines", async () => {
    const view = mountCase({ loadTemplates: async () => [template("a", { mode: "slab" })], confirmDiscard: () => false });
    view.shell.loadConfig({ mode: "explicit" });
    view.find<HTMLButtonElement>("[data-new-from-example]")!.click();
    await vi.waitFor(() => expect(view.find("[data-template='a']")).not.toBeNull());
    view.find<HTMLButtonElement>("[data-template='a']")!.click();
    expect(view.store.getState().authored).toEqual({ mode: "explicit" });
  });

  it("says why examples are missing", async () => {
    const view = mountCase({ loadTemplates: () => Promise.reject(new Error("service stopped")) });
    view.find<HTMLButtonElement>("[data-new-from-example]")!.click();
    await vi.waitFor(() => expect(view.find("[data-template-picker]")!.textContent).toContain("service stopped"));
  });
});

describe("guided page details", () => {
  it("labels experimental catalog entries", () => {
    const view = mountCase();
    const select = view.find<HTMLSelectElement>("select[data-catalog-id='length-units']")!;
    expect(Array.from(select.options).map((option) => option.textContent)).toEqual(["mm", "furlong (experimental)"]);
  });

  it("asks before an action that needs confirmation", async () => {
    const profile = loadMockAuthoringProfile();
    (firstPages(profile)[0]!["actions"] as unknown[]) = [{ action_id: "run", title: "Prepare run", confirm: true }];
    const onRun = vi.fn();
    const host = document.createElement("div");
    document.body.appendChild(host);
    mountWorkflowShell(
      host,
      {
        engines: [{ app: "mockapp", status: "live", label: "Mock" }],
        engineData: { mockapp: { catalog: null, manifest: null, spec: null, authoringProfile: profile, authoringSchema: SCHEMA } },
      },
      { onRun }
    );
    const answer = (value: string): void =>
      document.querySelector<HTMLButtonElement>(`[data-confirm-answer='${value}']`)!.click();
    const button = host.querySelector<HTMLButtonElement>("[data-authoring-action='run']")!;
    button.click();
    expect(document.querySelector("[data-confirm-dialog]")!.textContent).toContain("Prepare run?");
    answer("cancel");
    await Promise.resolve();
    expect(onRun).not.toHaveBeenCalled();
    button.click();
    answer("confirm");
    await vi.waitFor(() => expect(onRun).toHaveBeenCalledTimes(1));
  });

  it("finds one section of the complete editor by its path", () => {
    const view = mountCase();
    view.shell.setExpertMode(true);
    const search = view.find<HTMLInputElement>("[data-expert-search]")!;
    search.value = "solver.rtol";
    search.dispatchEvent(new Event("input"));
    expect(view.find("[data-expert-form] [data-pointer='/solver']")!.hidden).toBe(false);
    expect(view.find("[data-expert-form] [data-pointer='/mesh']")!.hidden).toBe(true);
    expect(view.find("[data-expert-search-result]")!.textContent).toBe("1 section");
  });
});

describe("a configuration started from nothing", () => {
  it("has the values that cannot be chosen, and an opened one stays as it is", () => {
    const store = createDocumentStore();
    const host = document.body.appendChild(document.createElement("div"));
    const schema: JsonSchema = { type: "object", properties: { version: { const: "2.0" }, name: { type: "string" } } };
    const app = { catalog: null, manifest: null, spec: null, authoringProfile: loadMockAuthoringProfile(), authoringSchema: schema };
    const engines = ["mockapp", "other"].map((id) => ({ app: id, status: "live" as const, label: id }));
    const shell = mountWorkflowShell(host, { engines, engineData: { mockapp: app, other: app } }, { documentStore: store });
    expect(store.getState()).toMatchObject({ authored: { version: "2.0" }, dirty: false });
    shell.syncDocument({ ...store.getState(), authored: { name: "old" } });
    expect(store.getState().authored).toEqual({ name: "old" });
    Array.from(host.querySelectorAll("button")).find((button) => button.textContent === "other")!.click();
    expect(store.getState()).toMatchObject({ appId: "other", authored: { version: "2.0" }, dirty: false });
    shell.destroy();
  });
});
