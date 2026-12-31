import { afterEach, describe, expect, it, vi } from "vitest";
import { renderLocalModelsSection, type LocalServer } from "../../src/workflows/local_models_section.ts";

const USUAL: LocalServer = { address: "http://127.0.0.1:1234", usual: "http://127.0.0.1:1234", place: "To LM Studio on this computer", label: "" };
const OTHER: LocalServer = { ...USUAL, address: "http://box:8080", place: "To box:8080, another computer", label: "experimental, not tested" };

async function section(info: Promise<LocalServer>, save = vi.fn(async (_address: string) => OTHER)) {
  const root = renderLocalModelsSection({ info: () => info, save });
  document.body.appendChild(root);
  root.open = true;
  root.dispatchEvent(new Event("toggle"));
  await new Promise((resolve) => setTimeout(resolve));
  const address = root.querySelector<HTMLInputElement>("[data-local-server]")!;
  const button = (action: string): HTMLButtonElement => root.querySelector<HTMLButtonElement>(`[data-settings-action='${action}']`)!;
  const place = (): string => root.querySelector("[data-local-server-place]")!.textContent!;
  return { root, save, address, button, place };
}

afterEach(() => document.body.replaceChildren());

describe("the server for local models", () => {
  it("is LM Studio until the user gives another address, and says where a case goes", async () => {
    const { save, address, button, place } = await section(Promise.resolve(USUAL));
    expect(address.value).toBe(USUAL.address);
    expect(button("local-server-usual").hidden).toBe(true);
    expect(place()).toBe("To LM Studio on this computer.");
    address.value = "http://box:8080/v1";
    button("local-server-save").click();
    await vi.waitFor(() => expect(place()).toContain("another computer. This server is experimental, not tested."));
    expect(save).toHaveBeenCalledWith("http://box:8080/v1");
    expect(address.value).toBe("http://box:8080");
    save.mockResolvedValueOnce(USUAL);
    button("local-server-usual").click();
    await vi.waitFor(() => expect(address.value).toBe(USUAL.address));
    expect(save).toHaveBeenLastCalledWith("");
  });

  it("keeps an address that is refused, with the reason, and takes Enter for itself", async () => {
    const { root, save, address, place } = await section(Promise.resolve(USUAL));
    save.mockRejectedValueOnce("Give the address with http://.");
    address.value = "ftp://box";
    const enter = new KeyboardEvent("keydown", { key: "Enter", cancelable: true });
    address.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(root.querySelector("[role='alert']")!.textContent).toBe("Give the address with http://."));
    expect(address.value).toBe("ftp://box");
    expect(place()).toContain("LM Studio");
  });

  it("can be repaired when the saved address cannot be used", async () => {
    const { root, address, button, place } = await section(Promise.reject("It cannot be used."));
    expect(root.textContent).toContain("It cannot be used.");
    address.value = "http://box:8080";
    button("local-server-save").click();
    await vi.waitFor(() => expect(place()).toContain("box:8080"));
  });
});
