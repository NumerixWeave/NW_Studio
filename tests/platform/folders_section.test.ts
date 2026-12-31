import { expect, it, vi } from "vitest";
import { catalogFromAppsPayload } from "../../src/platform/app_catalog.ts";
import type { AppInventory } from "../../src/platform/api.generated.ts";
import { renderFoldersSection } from "../../src/workflows/folders_section.ts";

it("adds and removes folders, and says when a folder is refused", async () => {
  const added = ["/cases"];
  const shell = {
    list: vi.fn(async () => ({ home: "/people/me", added: [...added] })),
    add: vi.fn(async (folder: string) => {
      if (folder === "/") throw "Not one that holds everything.";
      added.push(folder);
    }),
    remove: vi.fn(async (folder: string) => void added.splice(added.indexOf(folder), 1)),
  };
  const pickFolder = vi.fn(async (): Promise<string | null> => "/drive");
  const root = document.body.appendChild(renderFoldersSection({ shell, pickFolder }));
  const rows = (): (string | null)[] => [...root.querySelectorAll("li span")].map((item) => item.textContent);
  const press = (action: string): void => root.querySelector<HTMLButtonElement>(`[data-settings-action='${action}']`)!.click();
  await vi.waitFor(() => expect(rows()).toEqual(["/people/me (your home folder)", "/cases"]));
  press("folder-add");
  await vi.waitFor(() => expect(rows()).toContain("/drive"));
  press("folder-remove");
  await vi.waitFor(() => expect(rows()).toEqual(["/people/me (your home folder)", "/drive"]));
  pickFolder.mockResolvedValue("/");
  press("folder-add");
  await vi.waitFor(() => expect(root.textContent).toContain("Not one that holds everything."));
  pickFolder.mockResolvedValue(null);
  press("folder-add");
  expect(shell.add).toHaveBeenCalledTimes(2);
  root.remove();
});

it("names an application by its label, its title or its id", () => {
  const apps = [
    { app_id: "a", label: "Alpha", manifest: { title: "alpha solver" } },
    { app_id: "b", label: "", manifest: { title: "Beta" } },
    { app_id: "c" },
  ];
  const catalog = catalogFromAppsPayload({ apps } as unknown as AppInventory);
  expect(catalog.apps.map((app) => app.label)).toEqual(["Alpha", "Beta", "c"]);
});
