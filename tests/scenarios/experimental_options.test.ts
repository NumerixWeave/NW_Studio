vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));

import { afterEach, describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import type { JsonSchema } from "../../src/schema/schema_types.ts";
import { firstView, loadMockAuthoringProfile } from "../authoring/helpers.ts";
import { diagnostic } from "../evaluation/helpers.ts";

const SCHEMA: JsonSchema = {
  type: "object",
  properties: {
    allow_experimental: { type: "boolean", default: false },
    count: { type: "integer", default: 1 },
    damage: { anyOf: [{ $ref: "#/$defs/Damage" }, { type: "null" }], default: null },
    parallel: { $ref: "#/$defs/Parallel" },
  },
  $defs: {
    Damage: {
      type: "object",
      title: "DamageConfig",
      properties: { limit: { type: "number", maturity: "experimental" } },
    },
    Parallel: {
      type: "object",
      title: "ParallelConfig",
      properties: { decomposition: { enum: ["none", "slab"], default: "none", maturity: "experimental" } },
    },
  },
};

function mountCase(authored: unknown, diagnostics: ReturnType<typeof diagnostic>[] = []) {
  const profile = loadMockAuthoringProfile();
  firstView(profile)["pages"] = [
    {
      id: "main",
      title: "Main",
      actions: [],
      blocks: [
        {
          id: "main-fields",
          title: "Main",
          fields: [
            { pointer: "/count", label: "Count", exposure: "essential" },
            { pointer: "/damage", label: "Damage", exposure: "common" },
          ],
        },
      ],
    },
  ];
  const store = createDocumentStore();
  store.dispatch({
    type: "replace",
    document: { ...store.getState(), appId: "mockapp", authored, diagnostics },
  });
  const host = document.createElement("div");
  document.body.appendChild(host);
  const shell = mountWorkflowShell(host, {
    engines: [{ app: "mockapp", status: "live", label: "Mock" }],
    engineData: {
      mockapp: { catalog: null, manifest: null, spec: null, authoringProfile: profile, authoringSchema: SCHEMA },
    },
  }, { documentStore: store });
  return { shell, store, find: <T extends HTMLElement>(selector: string) => shell.root.querySelector<T>(selector) };
}

function input(element: HTMLInputElement, value: string): void {
  element.value = value;
  element.dispatchEvent(new Event("input"));
}

afterEach(() => document.body.replaceChildren());

describe("experimental options in the workspace", () => {
  it("writes typed values from guided fields", () => {
    const view = mountCase({});
    input(view.find<HTMLInputElement>("[data-pointer='/count']")!, "3");
    expect(view.store.getState().authored).toEqual({ count: 3 });
    view.find<HTMLButtonElement>("[data-add-block='/damage']")!.click();
    input(view.find<HTMLInputElement>("[data-pointer='/damage/limit']")!, "0.5");
    expect(view.store.getState().authored).toEqual({ count: 3, damage: { limit: 0.5 } });
    view.find<HTMLButtonElement>("[data-remove-block='/damage']")!.click();
    expect(view.store.getState().authored).toEqual({ count: 3 });
  });

  it("allows experimental options and takes the permission back", () => {
    const view = mountCase({ damage: { limit: 1 } });
    expect(view.find("[data-experimental-missing-opt-in]")).not.toBeNull();
    const toggle = (checked: boolean): void => {
      const control = view.find<HTMLInputElement>("[data-experimental-opt-in]")!;
      control.checked = checked;
      control.dispatchEvent(new Event("change"));
    };
    toggle(true);
    expect(view.store.getState().authored).toEqual({ damage: { limit: 1 }, allow_experimental: true });
    expect(view.find("[data-experimental-missing-opt-in]")).toBeNull();
    toggle(false);
    expect(view.store.getState().authored).toEqual({ damage: { limit: 1 } });
  });

  it("opens an option that no guided page shows", () => {
    const view = mountCase({});
    view.find<HTMLButtonElement>("[data-experimental-show='/parallel/decomposition']")!.click();
    expect(view.shell.getState().expertMode).toBe(true);
    expect(document.activeElement?.getAttribute("data-pointer")).toBe("/parallel/decomposition");
  });

  it("opens the closest block when the option's own block is missing", () => {
    const view = mountCase({});
    view.find<HTMLButtonElement>("[data-experimental-show='/damage/limit']")!.click();
    expect(document.activeElement?.getAttribute("data-pointer")).toBe("/damage");
  });

  it("shows a provider error at its guided field", () => {
    const view = mountCase({ damage: { limit: -1 } }, [
      diagnostic({ message: "limit must be positive", pointer: "/damage/limit" }),
    ]);
    const field = view.find<HTMLInputElement>("[data-pointer='/damage/limit']")!;
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.closest(".nw-field")?.textContent).toContain("limit must be positive");
  });

  it("keeps the panel's filter and drops the editor search when an option is shown", () => {
    const view = mountCase({});
    view.shell.setExpertMode(true);
    input(view.find<HTMLInputElement>("[data-expert-search]")!, "matches nothing");
    input(view.find<HTMLInputElement>("#nw-experimental-search")!, "limit");
    view.find<HTMLButtonElement>("[data-experimental-show='/damage/limit']")!.click();
    expect(view.find<HTMLInputElement>("[data-expert-search]")!.value).toBe("");
    expect(view.find<HTMLInputElement>("#nw-experimental-search")!.value).toBe("limit");
    expect(view.find("[data-experimental-option='/parallel/decomposition']")!.hidden).toBe(true);
  });

  it("does not put the focus on a Remove button", () => {
    const view = mountCase({ damage: { limit: 1 } });
    view.find<HTMLButtonElement>("[data-experimental-show='/damage/limit']")!.click();
    expect(document.activeElement?.getAttribute("data-pointer")).toBe("/damage/limit");
    expect(document.activeElement?.hasAttribute("data-remove-block")).toBe(false);
  });
});
