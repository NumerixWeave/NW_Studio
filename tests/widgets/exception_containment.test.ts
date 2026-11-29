import { afterEach, describe, expect, it } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import type { WidgetFactory } from "../../src/widgets/widget_contract.ts";
import { mountWidgetFactory } from "../../src/widgets/widget_host.ts";
import { createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { mountHost, ref, widgetArgs } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("widget exception containment and listener lifecycle", () => {
  it("contains a mount exception, drops patches, and removes leaked listeners", () => {
    const store = createDocumentStore();
    const before = store.getState().revision;
    let leaked = 0;
    const factory: WidgetFactory = {
      name: "boom",
      major: 1,
      minor: 0,
      mount(_host, context) {
        context.lifecycle.addListener(window, "click", () => {
          leaked += 1;
        });
        context.onPatch([{ op: "replace", path: "", value: "mutated" }]);
        throw new Error("mount failed");
      },
    };
    const host = mountHost();
    const handle = mountWidgetFactory({
      factory,
      ref: ref("boom", 1),
      negotiation: { status: "match", id: "boom@1", factory, unknownMinorFields: [] },
      host,
      context: widgetArgs({
        ref: ref("boom", 1),
        pointer: "/secret",
        onPatch: (ops) => store.dispatch({ type: "patch", ops }),
      }),
    });
    expect(host.querySelector("[data-widget-error]")?.textContent).toMatch(/boom@1/);
    expect(store.getState().revision).toBe(before);
    expect(store.getState().authored).toEqual({});
    handle.destroy();
    window.dispatchEvent(new Event("click"));
    expect(leaked).toBe(0);
    expect(host.contains(handle.root)).toBe(false);
  });

  it("does not apply patches when a widget handler throws after queueing them", () => {
    const store = createDocumentStore();
    const before = store.getState().revision;
    const factory: WidgetFactory = {
      name: "partial",
      major: 1,
      minor: 0,
      mount(host, context) {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = "Break";
        host.appendChild(button);
        context.lifecycle.addListener(button, "click", () => {
          context.onPatch([{ op: "replace", path: "", value: "partial" }]);
          throw new Error("handler exploded");
        });
        return { destroy() {} };
      },
    };
    const host = mountHost();
    const handle = mountWidgetFactory({
      factory,
      ref: ref("partial", 1),
      negotiation: { status: "match", id: "partial@1", factory, unknownMinorFields: [] },
      host,
      context: widgetArgs({
        ref: ref("partial", 1),
        pointer: "/broken",
        onPatch: (ops) => store.dispatch({ type: "patch", ops }),
      }),
    });
    host.querySelector("button")!.click();
    expect(host.querySelector("[data-widget-error]")?.textContent).toMatch(/handler exploded/);
    expect(store.getState().revision).toBe(before);
    expect(store.getState().authored).toEqual({});
    handle.destroy();
  });

  it("keeps a sibling widget usable when another widget fails", () => {
    const patches: unknown[] = [];
    const boom: WidgetFactory = {
      name: "boom",
      major: 1,
      minor: 0,
      mount() {
        throw new Error("isolated failure");
      },
    };
    const host = mountHost();
    const failed = mountWidgetFactory({
      factory: boom,
      ref: ref("boom", 1),
      negotiation: { status: "match", id: "boom@1", factory: boom, unknownMinorFields: [] },
      host,
      context: widgetArgs({ ref: ref("boom", 1), pointer: "/a" }),
    });
    const registry = createWidgetRegistry();
    const ok = registry.mount(
      host,
      widgetArgs({
        ref: ref("vector", 1),
        schema: { type: "array", items: { type: "number" } },
        value: [0, 0],
        pointer: "/b",
        extras: { length: 2 },
        onPatch: (ops) => patches.push(...ops),
      })
    );
    expect(host.querySelector("[data-widget-error]")).not.toBeNull();
    const input = host.querySelector<HTMLInputElement>("[data-pointer='/b/0']")!;
    expect(input).toBeTruthy();
    input.value = "4";
    input.dispatchEvent(new Event("change"));
    expect(patches).not.toEqual([]);
    failed.destroy();
    ok.destroy();
  });

  it("destroy removes window listeners registered through the widget lifecycle", () => {
    let count = 0;
    const factory: WidgetFactory = {
      name: "listen",
      major: 1,
      minor: 0,
      mount(_host, context) {
        context.lifecycle.addListener(window, "keyup", () => {
          count += 1;
        });
        return { destroy() {} };
      },
    };
    const host = mountHost();
    const handle = mountWidgetFactory({
      factory,
      ref: ref("listen", 1),
      negotiation: { status: "match", id: "listen@1", factory, unknownMinorFields: [] },
      host,
      context: widgetArgs({ ref: ref("listen", 1) }),
    });
    window.dispatchEvent(new KeyboardEvent("keyup"));
    expect(count).toBe(1);
    handle.destroy();
    window.dispatchEvent(new KeyboardEvent("keyup"));
    expect(count).toBe(1);
  });
});
