import { describe, expect, it } from "vitest";
import { createCatalogStore, resolveCatalogOptions } from "../../src/platform/catalog_store.ts";
import { renderFieldGroup } from "../../src/authoring/block_renderer.ts";
import { catalogEntry, mockCatalog, tinyProfile } from "./helpers.ts";

describe("catalog refresh and stale values", () => {
  it("keeps an unknown existing value and reports it diagnostically", () => {
    const catalogs = createCatalogStore([
      mockCatalog("modes", [
        catalogEntry("demo", "Demo"),
        catalogEntry("verification", "Verification"),
      ]),
    ]);
    const resolved = catalogs.resolve("modes", "legacy", "/mode");
    expect(resolved.current).toBe("legacy");
    expect(resolved.currentKnown).toBe(false);
    expect(resolved.options[0]?.unknown).toBe(true);
    expect(resolved.options[0]?.value).toBe("legacy");
    expect(resolved.diagnostic?.code).toBe("catalog.unknown_value");
    expect(resolved.diagnostic?.pointer).toBe("/mode");
    expect(resolved.diagnostic?.message).toMatch(/was not replaced/);
  });

  it("marks a catalog stale after refresh without replacing the current value", () => {
    const catalogs = createCatalogStore([
      mockCatalog("modes", [catalogEntry("demo", "Demo")], { revision: "rev-1" }),
    ]);
    const first = catalogs.resolve("modes", "legacy");
    expect(first.stale).toBe(false);

    const result = catalogs.refresh([
      mockCatalog("modes", [catalogEntry("verification", "Verification")], {
        revision: "rev-2",
      }),
    ]);
    expect(result.revisionChanged).toEqual(["modes"]);
    const stale = catalogs.resolve("modes", "legacy", "/mode");
    expect(stale.stale).toBe(true);
    expect(stale.current).toBe("legacy");
    expect(stale.currentKnown).toBe(false);
    expect(stale.diagnostic?.details).toMatchObject({
      catalog_id: "modes",
      revision: "rev-2",
      value: "legacy",
    });
  });

  it("does not treat a same-revision refresh as stale", () => {
    const catalogs = createCatalogStore([
      mockCatalog("modes", [catalogEntry("demo", "Demo")], { revision: "rev-1" }),
    ]);
    catalogs.refresh([
      mockCatalog("modes", [catalogEntry("demo", "Demo")], { revision: "rev-1" }),
    ]);
    const resolved = catalogs.resolve("modes", "demo");
    expect(resolved.stale).toBe(false);
    expect(resolved.currentKnown).toBe(true);
    expect(resolved.diagnostic).toBeNull();
  });

  it("renders an unknown existing catalog value instead of swapping the select", () => {
    const profile = tinyProfile();
    const block = profile.views[0]!.pages[0]!.blocks[0]!;
    const host = document.createElement("div");
    const patches: unknown[] = [];
    const authored = { mode: "legacy" };
    const catalogs = [
      {
        id: "modes",
        entries: [
          { label: "Demo", value: "demo" },
          { label: "Verification", value: "verification" },
        ],
      },
    ];
    host.appendChild(
      renderFieldGroup(block, {
        document: authored,
        catalogs,
        onFieldChange: (_pointer, value) => {
          patches.push(value);
        },
      })
    );
    const select = host.querySelector<HTMLSelectElement>("[data-pointer='/mode']");
    expect(select).not.toBeNull();
    expect(select?.getAttribute("data-catalog-unknown")).toBe("");
    expect(select?.querySelector("[data-catalog-unknown-option]")).not.toBeNull();
    expect(select?.value).toBe("legacy");
    expect(authored).toEqual({ mode: "legacy" });
    expect(patches).toEqual([]);
  });

  it("matches object catalog values without coercing them to strings", () => {
    const catalog = mockCatalog("solvers", [
      catalogEntry({ kind: "cg", restart: 30 }, "CG"),
    ]);
    const known = resolveCatalogOptions(catalog, { restart: 30, kind: "cg" });
    expect(known.currentKnown).toBe(true);
    const unknown = resolveCatalogOptions(catalog, { kind: "gmres" });
    expect(unknown.currentKnown).toBe(false);
    expect(unknown.current).toEqual({ kind: "gmres" });
  });
});
