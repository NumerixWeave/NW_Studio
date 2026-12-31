import { afterEach, describe, expect, it, vi } from "vitest";
import type { CaseCheck, CaseFinding } from "../../src/platform/api.generated.ts";
import { createCaseCheckController, groupsOf, notesOf, studyNote, yamlOf } from "../../src/platform/case_check.ts";
import { createEmptyDocument, type SimulationDocument } from "../../src/platform/document_store.ts";
import { mountCheckPage } from "../../src/workflows/check_page.ts";
import { ApiRequestError } from "../../src/tauri.ts";

const finding = (level: CaseFinding["level"], extra: Partial<CaseFinding> = {}): CaseFinding => ({
  level,
  code: `code_${level}`,
  message: `A ${level} finding.`,
  scope: "document",
  pointer: "",
  ...extra,
});
const answer = (ready: boolean, findings: CaseFinding[] = [], inputs: CaseCheck["inputs"] = []): CaseCheck =>
  ({ app_id: "app", sha256: "", valid: true, ready, findings, inputs, supported_study: "" });

function setup(check: CaseCheck | (() => Promise<CaseCheck>)) {
  let document: SimulationDocument = { ...createEmptyDocument(), appId: "app", authored: { a: 1 } };
  let options: Record<string, unknown> | undefined = { processes: 2 };
  let time = 0;
  const request = vi.fn(async () => (typeof check === "function" ? check() : check));
  const controller = createCaseCheckController({
    document: () => document,
    options: async () => options,
    chosen: () => options,
    request: request as unknown as <T>(path: string, body: unknown) => Promise<T>,
    now: () => time,
  });
  return {
    controller,
    request,
    edit: (authored: unknown) => (document = { ...document, authored }),
    choose: (next: Record<string, unknown> | undefined) => (options = next),
    pass: (ms: number) => (time += ms),
  };
}

afterEach(() => document.body.replaceChildren());

describe("the check of the open case", () => {
  it("sends the case as it is on screen, with the run options", async () => {
    const { controller, request } = setup(answer(true));
    await controller.run();
    const [path, body] = request.mock.calls[0] as unknown as [string, { content: string; source: { format: string }; options: unknown }];
    expect(path).toBe("/api/apps/app/documents/check");
    expect(JSON.parse(body.content)).toEqual({ a: 1 });
    expect(body).toMatchObject({ source: { format: "yaml" }, options: { processes: 2 } });
  });

  it("is used again only for the same case and options, and not for long", async () => {
    const { controller, request, edit, choose, pass } = setup(answer(true));
    await controller.ensure();
    await controller.ensure();
    expect(request).toHaveBeenCalledTimes(1);
    choose(undefined);
    await controller.ensure();
    edit({ a: 2 });
    expect(controller.isCurrent()).toBe(false);
    await controller.ensure();
    pass(31_000);
    await controller.ensure();
    expect(request).toHaveBeenCalledTimes(4);
  });

  it("writes numbers that YAML 1.1 reads as numbers, and leaves texts alone", () => {
    const value = { "a b": [1e-7, 1.5e-9, 1e21, -2e-8, 0.5, 3], text: "1e-7", none: null, on: true, gone: undefined };
    expect(yamlOf(value)).toBe(
      '{"a b": [1.0e-7, 1.5e-9, 1.0e+21, -2.0e-8, 0.5, 3], "text": "1e-7", "none": null, "on": true}'
    );
  });

  it("escapes characters that YAML does not take in a text", () => {
    expect(yamlOf({ "a\u0092": "b\u2028c\u00e9" })).toBe('{"a\\u0092": "b\\u2028c\u00e9"}');
  });

  it("gives a waiting run the answer to the newer check", async () => {
    const answers = [answer(false), answer(true)];
    const { controller, choose } = setup(async () => answers.shift()!);
    const first = controller.run();
    choose({ processes: 4 });
    void controller.ensure();
    expect((await first)?.ready).toBe(true);
    expect(controller.getState().options).toEqual({ processes: 4 });
  });

  it("joins a check that is running for the same case, and forgets another service", async () => {
    const { controller, request } = setup(answer(true));
    const [first, second] = await Promise.all([controller.run(), controller.ensure()]);
    expect(second).toBe(first);
    expect(request).toHaveBeenCalledTimes(1);
    controller.reset();
    expect(controller.getState().status).toBe("none");
    expect(controller.isCurrent()).toBe(false);
  });

  it("says why the service gave no answer", async () => {
    const { controller } = setup(() =>
      Promise.reject(new ApiRequestError({ status: 504, body: { message: "The provider took too long." }, message: "API 504" }))
    );
    expect(await controller.run()).toBeNull();
    expect(controller.getState()).toMatchObject({ status: "failed", error: "The provider took too long." });
  });

  it("sorts what stops a run from what is good to know", () => {
    const check = answer(false, [finding("suggest"), finding("ask"), finding("warn"), finding("block")]);
    expect(groupsOf(check).map((group) => [group.id, group.findings.length])).toEqual([["fix", 1], ["decide", 1], ["know", 2]]);
    expect(notesOf(check)).toEqual(["A warn finding."]);
    const plain = answer(true, [finding("warn", { code: "study_not_listed", message: "Compare it." })]);
    expect(groupsOf(plain)).toEqual([]);
    expect(notesOf(plain)).toEqual([]);
    expect(studyNote(plain)).toBe("Compare it.");
  });
});

describe("the check page", () => {
  async function page(check: CaseCheck) {
    const view = setup(check);
    const tools = { placeOf: (pointer: string) => `at ${pointer}`, goToField: vi.fn(), showRunOptions: vi.fn(), patch: vi.fn(), onRun: vi.fn(), onAllowFolder: vi.fn(), isBesideCase: (path: string) => path.startsWith("/case/") };
    const host = document.body.appendChild(document.createElement("div"));
    const mounted = mountCheckPage(host, { ...tools, controller: view.controller });
    mounted.refresh();
    expect(host.querySelector("h1")!.textContent).toBe("Checking the case…");
    await vi.waitFor(() => expect(view.controller.getState().status).toBe("done"));
    const press = (id: string): void => host.querySelector<HTMLButtonElement>(`[data-check-action='${id}']`)!.click();
    return { ...view, ...tools, host, mounted, press };
  }

  it("leads from each finding to what can be done about it", async () => {
    const patch = [{ op: "add" as const, path: "/b", value: 1 }];
    const view = await page(
      answer(false, [
        finding("block", { pointer: "/mesh/file" }),
        finding("ask", { pointer: "/heat" }),
        finding("suggest", { patch }),
        finding("block", { code: "gpu", scope: "run_options", pointer: "/devices" }),
      ], [{ pointer: "/mesh/file", authored: "a.inp", resolved: "/x/a.inp", exists: false }])
    );
    expect(view.host.querySelector("h1")!.textContent).toBe("This case cannot run yet");
    expect(view.host.textContent).toContain("2 things must be fixed. One thing needs your decision.");
    expect(view.host.textContent).toContain("Missing. Expected /x/a.inp");
    expect(view.host.querySelector("[data-check-action='run']")).toBeNull();
    view.press("field");
    expect(view.goToField).toHaveBeenCalledWith("/mesh/file");
    view.press("options");
    expect(view.showRunOptions).toHaveBeenCalledOnce();
    view.press("allow");
    expect(view.patch).toHaveBeenLastCalledWith([{ op: "add", path: "/allow_experimental", value: true }]);
    await vi.waitFor(() => expect(view.controller.getState().status).toBe("done"));
    view.press("apply");
    expect(view.patch).toHaveBeenLastCalledWith(patch);
    await vi.waitFor(() => expect(view.request).toHaveBeenCalledTimes(3));
  });

  it("checks again after a change of the run options, and keeps the keyboard focus", async () => {
    const view = await page(answer(false, [finding("block", { scope: "run_options" })]));
    const head = view.host.querySelector("[role='status']");
    const again = view.host.querySelector<HTMLButtonElement>("[data-check-action='again']")!;
    again.focus();
    again.click();
    expect(document.activeElement).toBe(view.host.querySelector("h1"));
    await vi.waitFor(() => expect(view.controller.getState().status).toBe("done"));
    expect(view.host.contains(document.activeElement)).toBe(true);
    expect(view.host.querySelector("[role='status']")).toBe(head);
    view.choose({ processes: 1 });
    view.mounted.refresh();
    await vi.waitFor(() => expect(view.host.querySelector("aside")?.textContent).toContain("processes 1"));
  });

  it("shows where a file was found that does not lie beside the case", async () => {
    const input = (resolved: string) => ({ pointer: "/mesh/file", authored: "m.inp", resolved, exists: true });
    const view = await page(answer(true, [], [input("/case/m.inp"), input("/checkout/m.inp")]));
    const texts = [...view.host.querySelectorAll("aside li span")].map((item) => item.textContent);
    expect(texts).toEqual(["Found", "Found at /checkout/m.inp"]);
  });

  it("offers to allow the folder of an input, or of the case itself", async () => {
    const view = await page(answer(false, [finding("block", { pointer: "/mesh/file", folder: "/drive/meshes" })]));
    view.press("folder");
    expect(view.onAllowFolder).toHaveBeenCalledWith("/drive/meshes");
    view.request.mockRejectedValue(
      new ApiRequestError({ status: 422, body: { code: "path_outside_allowed_root", message: "Outside.", details: { folder: "/drive" } }, message: "API 422" })
    );
    view.edit({ a: 9 });
    view.mounted.refresh();
    await vi.waitFor(() => expect(view.controller.getState().status).toBe("failed"));
    view.press("folder");
    expect(view.onAllowFolder).toHaveBeenLastCalledWith("/drive");
  });

  it("offers the run only for the case that was checked", async () => {
    const view = await page(answer(true, [finding("warn")]));
    expect(view.host.textContent).toContain("One note for you. Notes do not stop a run.");
    view.press("run");
    expect(view.onRun).toHaveBeenCalledOnce();
    view.edit({ a: 5 });
    view.mounted.changed();
    expect(view.host.textContent).toContain("You have changed the case since this check.");
    expect(view.host.querySelector("[data-check-action='run']")).toBeNull();
    view.mounted.refresh();
    await vi.waitFor(() => expect(view.host.querySelector("[data-check-action='run']")).not.toBeNull());
  });
});
