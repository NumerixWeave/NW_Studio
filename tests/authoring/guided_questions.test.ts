import { afterEach, describe, expect, it, vi } from "vitest";
import {
  answersOf,
  applySetup,
  guide,
  parseQuestions,
  parseWorkflows,
  type Answers,
} from "../../src/authoring/guided_questions.ts";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import { mountWorkflowShell } from "../../src/workflows/workflow_shell.ts";
import { firstView, loadMockAuthoringProfile } from "./helpers.ts";
import { renderQuestionsPanel } from "../../src/workflows/questions_panel.ts";

const option = (id: string) => ({ id, label: id.toUpperCase(), description: `About ${id}.` });
const QUESTIONS = parseQuestions([
  { id: "speed", text: "How fast?", options: ["slow", "fast"].map(option) },
  { id: "damage", text: "Does it fail?", options: ["none", "cracks", "pores"].map(option) },
  { id: "rate", text: "When?", options: ["now", "later"].map(option) },
]);
const add = (values: Record<string, unknown>) => Object.entries(values).map(([path, value]) => ({ op: "add", path, value }));
const workflow = (id: string, answers: object, identity: Record<string, unknown>, starting: Record<string, unknown> = {}) => ({
  id,
  title: `Setup ${id}`,
  description: "",
  answers,
  identity: add(identity),
  starting_values: add(starting),
});
const WORKFLOWS = parseWorkflows([
  workflow("plain", { speed: ["slow"], damage: ["none"] }, { "/physics/type": "static", "/physics/damage": null }),
  workflow("impact", { speed: ["fast"], damage: ["none"] }, { "/physics/type": "dynamic", "/physics/damage": null }),
  workflow("crack", { speed: ["slow"], damage: ["cracks"], rate: ["now"] }, { "/physics/type": "static", "/physics/damage": "pf" }, { "/solver/tol": 0.1 }),
  workflow("crack_late", { speed: ["slow"], damage: ["cracks"], rate: ["later"] }, { "/physics/type": "static", "/physics/damage": "pf2" }),
  workflow("other", {}, { "/x": 1 }),
]);

const asked = (answers: Answers) => guide(QUESTIONS, WORKFLOWS, answers).questions.map((view) => view.question.id);

afterEach(() => document.body.replaceChildren());

describe("the way through the questions", () => {
  it("leaves out a question whose answer changes nothing", () => {
    expect(asked({})).toEqual(["speed", "damage", "rate"]);
    expect(asked({ speed: "slow", damage: "none" })).toEqual(["speed", "damage"]);
    expect(asked({ speed: "slow", damage: "cracks" })).toEqual(["speed", "damage", "rate"]);
  });

  it("finds the one setup, says when there is none, and waits for a missing answer", () => {
    expect(guide(QUESTIONS, WORKFLOWS, { speed: "slow", damage: "none", rate: "later" })).toMatchObject({ outcome: "matched", workflow: { id: "plain" } });
    expect(guide(QUESTIONS, WORKFLOWS, { speed: "slow", damage: "cracks" }).outcome).toBe("open");
    const fast = guide(QUESTIONS, WORKFLOWS, { speed: "fast", damage: "cracks" });
    expect(fast.outcome).toBe("unmatched");
    expect([...fast.questions[1]!.withoutSetup]).toEqual(["cracks", "pores"]);
  });

  it("never offers a setup without answers, or one with an operation it does not know", () => {
    expect(WORKFLOWS.map((item) => item.id)).not.toContain("other");
    const removing = { ...workflow("x", { speed: ["slow"] }, {}), identity: [{ op: "remove", path: "/a" }] };
    expect(parseWorkflows([removing, null, 3])).toEqual([]);
    expect(parseQuestions([{ id: "a", text: "", options: [] }, "x"])).toEqual([]);
  });
});

describe("a setup in the configuration", () => {
  const crack = WORKFLOWS.find((item) => item.id === "crack")!;

  it("sets the identity, fills only what is empty, and names what it replaces", () => {
    const before = { mesh: { file: "a.inp" }, physics: { type: "dynamic", damage: null }, solver: { tol: 0.5 } };
    const kept = structuredClone(before);
    const result = applySetup(before, crack);
    expect(result.document).toEqual({ mesh: { file: "a.inp" }, physics: { type: "static", damage: "pf" }, solver: { tol: 0.5 } });
    expect(result.replaced).toEqual([{ pointer: "/physics/type", before: "dynamic", after: "static" }]);
    expect(before).toEqual(kept);
    expect(applySetup({ solver: null }, crack).document).toMatchObject({ solver: { tol: 0.1 } });
    expect(result.kept).toEqual(["/solver/tol"]);
    expect(applySetup(result.document, crack).document).toEqual(result.document);
    expect(() => applySetup({ physics: "text" }, crack)).toThrow(/physics is not a block/);
  });

  it("lets a later setup replace what an earlier one filled in, unless the user changed it", () => {
    const [one, two] = parseWorkflows([
      workflow("one", { a: ["1"] }, { "/k": 1 }, { "/load": "strain", "/extra": 5 }),
      workflow("two", { a: ["2"] }, { "/k": 2 }, { "/load": "gradient" }),
    ]);
    const first = applySetup({}, one!);
    const second = applySetup(first.document, two!, undefined, first.seeded);
    expect(second.document).toEqual({ k: 2, load: "gradient", extra: 5 });
    expect(second).toMatchObject({ filled: ["/load"], kept: [], leftOver: ["/extra"] });
    const edited = applySetup({ ...(first.document as object), load: "mine", extra: 6 }, two!, undefined, first.seeded);
    expect(edited.document).toEqual({ k: 2, load: "mine", extra: 6 });
    expect(edited).toMatchObject({ filled: [], kept: ["/load"], leftOver: [] });
  });

  it("recognises the answers of a configuration that has a setup", () => {
    expect(answersOf(applySetup({}, crack).document, WORKFLOWS)).toEqual({ speed: "slow", damage: "cracks", rate: "now" });
    expect(answersOf({ physics: { type: "static" } }, WORKFLOWS)).toEqual({ speed: "slow", damage: "none" });
    expect(answersOf({}, WORKFLOWS)).toEqual({});
    const defaultAt = (pointer: string) => (pointer === "/physics/type" ? "static" : undefined);
    expect(answersOf({}, WORKFLOWS, defaultAt)).toEqual({});
    expect(answersOf({ physics: { damage: "pf" } }, WORKFLOWS, defaultAt)).toEqual({ speed: "slow", damage: "cracks", rate: "now" });
  });
});

describe("the panel", () => {
  function panel(answers: Answers, authored: unknown, defaults: Record<string, unknown> = {}) {
    const onAnswer = vi.fn();
    const onApply = vi.fn();
    const root = renderQuestionsPanel({
      questions: QUESTIONS,
      workflows: WORKFLOWS,
      unmatched: "No setup for this.",
      answers,
      document: authored,
      defaultAt: (pointer) => defaults[pointer],
      earlier: [],
      outdated: false,
      labelOf: (pointer) => pointer,
      onAnswer,
      onApply,
    });
    document.body.appendChild(root);
    return { root, onAnswer, onApply };
  }

  it("reports an answer and offers the setup with the values it replaces", () => {
    const { root, onAnswer, onApply } = panel({ speed: "slow", damage: "none" }, { physics: { type: "dynamic" } });
    root.querySelector<HTMLInputElement>("#nw-question-speed-fast")!.click();
    expect(onAnswer).toHaveBeenCalledWith("speed", "fast");
    expect(root.querySelector("[data-setup-replaces]")!.textContent).toBe("/physics/type: dynamic → static");
    expect(root.querySelector("[data-setup-fills], [data-setup-experimental]")).toBeNull();
    const crack = panel({ speed: "slow", damage: "cracks", rate: "now" }, {}).root;
    expect(crack.querySelector("[data-setup-fills]")!.textContent).toContain("/solver/tol");
    root.querySelector<HTMLElement>("[data-use-setup='plain']")!.click();
    expect(onApply).toHaveBeenCalledWith(WORKFLOWS[0], expect.stringContaining("dynamic"));
  });

  it("says when the setup is in use, and what the provider says when there is none", () => {
    expect(panel({ speed: "slow", damage: "none" }, { physics: { type: "static", damage: null } }).root.querySelector("[data-setup-in-use]")).not.toBeNull();
    const byDefault = panel({ speed: "slow", damage: "none" }, {}, { "/physics/type": "static" }).root;
    expect(byDefault.querySelector("[data-use-setup]")).toBeNull();
    const unfinished = panel({ speed: "slow", damage: "cracks", rate: "now" }, { physics: { type: "static", damage: "pf" } }).root;
    expect(unfinished.querySelector("[data-setup-in-use]")).not.toBeNull();
    expect(unfinished.querySelector("[data-use-setup]")!.textContent).toBe("Fill in the missing values");
    const none = panel({ speed: "fast", damage: "pores" }, {}).root;
    expect(none.querySelector("[data-question-outcome]")!.textContent).toBe("No setup for this.");
    expect(none.querySelector("[data-use-setup]")).toBeNull();
  });
});

describe("the questions on a guided page", () => {
  it("keep the answers while the user decides, change the document once, and forget them with it", () => {
    const profile = loadMockAuthoringProfile();
    const fields = [{ pointer: "/physics/type", label: "Type", exposure: "common" }];
    const blocks = [{ id: "fields", title: "Physics", fields }];
    firstView(profile)["pages"] = [{ id: "physics", title: "Physics", actions: [], blocks, questions: QUESTIONS, questions_unmatched: "None." }];
    const store = createDocumentStore();
    const authored = { mesh: { file: "a.inp" }, physics: { type: "dynamic" } };
    store.dispatch({ type: "replace", document: { ...store.getState(), appId: "mockapp", authored } });
    const host = document.createElement("div");
    document.body.appendChild(host);
    const app = { catalog: null, manifest: null, spec: null, authoringProfile: profile, authoringSchema: { type: "object" } as const, guidedWorkflows: WORKFLOWS };
    const shell = mountWorkflowShell(host, { engines: [{ app: "mockapp", status: "live", label: "Mock" }], engineData: { mockapp: app } }, { documentStore: store });
    const pick = (id: string): void => host.querySelector<HTMLInputElement>(`#nw-question-${id}`)!.click();
    pick("speed-slow");
    pick("damage-cracks");
    expect(store.getState().authored).toEqual(authored);
    pick("rate-now");
    // An edit that the panel has not seen yet.
    store.dispatch({ type: "patch", ops: [{ op: "replace", path: "/physics/type", value: "implicit" }] });
    const use = (): void => host.querySelector<HTMLElement>("[data-use-setup='crack']")!.click();
    use();
    expect(store.getState().authored).toMatchObject({ physics: { type: "implicit" } });
    expect(host.querySelector("[data-setup-outdated]")).not.toBeNull();
    expect(host.querySelector("[data-setup-replaces]")!.textContent).toContain("implicit → static");
    use();
    expect(document.activeElement!.hasAttribute("data-question-outcome")).toBe(true);
    expect(store.getState().authored).toEqual({ mesh: { file: "a.inp" }, physics: { type: "static", damage: "pf" }, solver: { tol: 0.1 } });
    expect(host.querySelector("[data-setup-in-use]")).not.toBeNull();
    shell.syncDocument({ ...store.getState(), authored: {} });
    expect(host.querySelectorAll("[data-guided-questions] input:checked")).toHaveLength(0);
    shell.destroy();
  });
});
