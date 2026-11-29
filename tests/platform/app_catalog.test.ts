import { describe, expect, it } from "vitest";
import type { AppInventory } from "../../src/platform/api.generated.ts";
import {
  catalogFromAppsPayload,
  catalogFromProtocolInventory,
  firstReadyAppId,
} from "../../src/platform/app_catalog.ts";

const MOCK_INVENTORY: AppInventory = {
  apps: [
    {
      app_id: "mockapp",
      status: "ready",
      health: "ok",
      reason: "",
      descriptor: null,
      error: null,
      manifest: null,
      provenance: null,
      state: "available",
    },
    {
      app_id: "other.unknown",
      status: "authoring_only",
      health: "ok",
      reason: "",
      descriptor: null,
      error: null,
      manifest: null,
      provenance: null,
      state: "available",
    },
  ],
};

describe("protocol inventory (no overlay)", () => {
  it("accepts an arbitrary mockapp id without a TypeScript union edit", () => {
    const catalog = catalogFromProtocolInventory(MOCK_INVENTORY);
    expect(catalog.apps.map((app) => app.appId)).toEqual(["mockapp", "other.unknown"]);
    expect(catalog.apps[0]?.label).toBe("mockapp");
    expect(catalog.apps[1]?.label).toBe("other.unknown");
    expect(firstReadyAppId(catalog)).toBe("mockapp");
  });

  it("prefers the protocol inventory shape at the shared capability route", () => {
    expect(catalogFromAppsPayload(MOCK_INVENTORY).apps).toEqual(
      catalogFromProtocolInventory(MOCK_INVENTORY).apps
    );
  });
  it("does not invent an application when the protocol list is empty", () => {
    expect(catalogFromProtocolInventory({ apps: [] }).apps).toEqual([]);
    expect(firstReadyAppId({ apps: [] })).toBeNull();
  });
});
