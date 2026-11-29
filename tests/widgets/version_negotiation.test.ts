import { afterEach, describe, expect, it } from "vitest";
import { parseWidgetRef } from "../../src/authoring/validate.ts";
import { BUILTIN_WIDGET_IDS, createWidgetRegistry } from "../../src/widgets/widget_registry.ts";
import { ref, widgetArgs, mountHost } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("widget version negotiation", () => {
  it("matches name@major and lists built-in capabilities", () => {
    const registry = createWidgetRegistry();
    expect([...registry.ids()]).toEqual(expect.arrayContaining([...BUILTIN_WIDGET_IDS]));
    expect(registry.has("vector@1")).toBe(true);
    expect(registry.has("tensor@1")).toBe(true);
    expect(registry.has("resource-picker@1")).toBe(true);
    expect(registry.has("file-picker@1")).toBe(true);
    const match = registry.negotiate(ref("vector", 1));
    expect(match.status).toBe("match");
    if (match.status === "match") {
      expect(match.factory.name).toBe("vector");
      expect(match.factory.major).toBe(1);
    }
  });

  it("rejects a different major and names the requested version", () => {
    const registry = createWidgetRegistry();
    const result = registry.negotiate(ref("vector", 2, "mandatory"));
    expect(result.status).toBe("incompatible-major");
    if (result.status === "incompatible-major") {
      expect(result.id).toBe("vector@2");
      expect(result.requestedMajor).toBe(2);
      expect(result.availableMajors).toContain(1);
    }
    expect(registry.has("vector@2")).toBe(false);
  });

  it("tolerates compatible unknown minor fields without failing the mount", () => {
    const registry = createWidgetRegistry();
    const parsed = parseWidgetRef({
      name: "vector",
      major: 1,
      minor: 4,
      fallback: "optional",
      labels: ["u", "v"],
      mysteryHint: "ignored",
    });
    expect(parsed.minor).toBe(4);
    expect(parsed.extras?.mysteryHint).toBe("ignored");
    const negotiation = registry.negotiate(parsed);
    expect(negotiation.status).toBe("match");
    if (negotiation.status === "match") {
      expect(negotiation.unknownMinorFields).toContain("mysteryHint");
    }
    const patches: unknown[] = [];
    const host = mountHost();
    const handle = registry.mount(
      host,
      widgetArgs({
        ref: parsed,
        schema: { type: "array", items: { type: "number" } },
        value: [0, 0],
        extras: parsed.extras,
        onPatch: (ops) => patches.push(...ops),
      })
    );
    expect(host.querySelector("[data-widget-id='vector@1']")).not.toBeNull();
    expect(host.querySelector("[data-widget-error]")).toBeNull();
    expect(patches).toEqual([]);
    handle.destroy();
  });

  it("does not expose a provider factory registration API", () => {
    const registry = createWidgetRegistry();
    expect("register" in registry).toBe(false);
    expect((registry as { register?: unknown }).register).toBeUndefined();
  });
});
