import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentNews, AgentShell, HistoryLine, KeptConversation } from "../../src/platform/agent_client.ts";
import { mountAgentPanel, type AgentPanel, type AgentPanelOptions } from "../../src/workflows/agent_panel.ts";

const flush = async (): Promise<void> => {
  for (let turn = 0; turn < 12; turn += 1) await Promise.resolve();
};

let host: HTMLElement;
let panel: AgentPanel;
let tell: (news: AgentNews, conversation?: string) => void;
let current: { path: string | null; dirty: boolean; authored: unknown; text: string };
let kept: KeptConversation[];
let lines: HistoryLine[];
let shell: { [K in keyof AgentShell]: ReturnType<typeof vi.fn> };
let options: AgentPanelOptions;

/** A new request takes no click at first. */
const read = (): Promise<unknown> => vi.advanceTimersByTimeAsync(700);

const press = async (action: string): Promise<void> => {
  host.querySelector<HTMLButtonElement>(`[data-agent-action="${action}"]`)!.click();
  await flush();
};
const has = (action: string): boolean => host.querySelector(`[data-agent-action="${action}"]`) !== null;
const log = (): string => host.querySelector("[role=log]")!.textContent!;
const status = (): string => host.querySelector("[data-agent-status]")!.textContent!;
const cardOf = (): HTMLElement | null => host.querySelector("[data-agent-card]");

async function send(text: string): Promise<void> {
  host.querySelector("textarea")!.value = text;
  await press("send");
}

const patch = (id = "c1"): AgentNews => ({
  event: "card", id, turn: 1, tool: "case_patch", file: "/cases/plate.yaml", preview: null, opens: [], text: "",
  arguments: { patch: [{ op: "replace", path: "/time/n_steps", value: 200 }] },
});

beforeEach(async () => {
  vi.useFakeTimers();
  host = document.createElement("aside");
  document.body.replaceChildren(host);
  current = { path: "/cases/plate.yaml", dirty: false, authored: { time: { n_steps: 100 } }, text: "" };
  kept = [];
  lines = [];
  shell = {
    list: vi.fn(async () => ({ agents: [{ id: "one", name: "Agent One", place: "Stays on this computer", note: "", label: "", program: null }], hint: "" })),
    start: vi.fn(async () => ({ id: "talk-1", notice: "" })),
    send: vi.fn(async () => undefined),
    answer: vi.fn(async () => true),
    stop: vi.fn(async () => undefined),
    close: vi.fn(async () => undefined),
    admit: vi.fn(async () => true),
    takeOver: vi.fn(async () => undefined),
    letGoOn: vi.fn(async () => undefined),
    textBefore: vi.fn(async () => "old text"),
    history: vi.fn(async () => ({ keep: true, conversations: kept })),
    read: vi.fn(async () => lines),
    until: vi.fn(async (from: { lines: number }) => ({ lines: lines.slice(0, from.lines), is_whole: true })),
    delete: vi.fn(async () => undefined),
    keep: vi.fn(async () => undefined),
    listen: vi.fn(async (hear: (conversation: string, news: AgentNews) => void) => {
      tell = (news, conversation = "talk-1") => hear(conversation, news);
      return () => undefined;
    }),
  };
  options = {
    shell: shell as unknown as AgentShell,
    current: () => current,
    save: vi.fn(async () => {
      current = { ...current, dirty: false, path: current.path ?? "/cases/new.yaml" };
      return true;
    }),
    adopt: vi.fn(async () => [{ pointer: "/time/n_steps", before: 100, after: 200 }]),
    check: vi.fn(async () => "Studio checked the case: it can run. No simulation was started."),
    restore: vi.fn(async () => undefined),
    lock: vi.fn(),
    look: vi.fn(),
    labelOf: (pointer) => (pointer === "/time/n_steps" ? "Time steps" : pointer),
    confirm: vi.fn(async () => true),
    onClose: vi.fn(),
  };
  panel = mountAgentPanel(host, options);
  await panel.open();
  await flush();
});

afterEach(() => {
  panel.destroy();
  vi.useRealTimers();
});

describe("the agent panel", () => {
  it("saves an unsaved case before the agent sees it", async () => {
    current = { path: null, dirty: true, authored: {}, text: "" };
    await press("use-one");
    expect(shell.start).toHaveBeenCalledWith("/cases/new.yaml", "one", undefined);
    current = { ...current, dirty: true };
    panel.refresh();
    expect(host.querySelector("[data-agent-action=send]")!.textContent).toBe("Save and send");
    await send("hello");
    expect(options.save).toHaveBeenCalledTimes(2);
    expect(shell.send).toHaveBeenCalledWith("hello", "");
  });

  it("says at the start what the user should know about the case tools", async () => {
    shell.start.mockResolvedValueOnce({ id: "talk-1", notice: "Old case tools." });
    await press("use-one");
    expect(log()).toContain("Old case tools.");
  });

  it("sends the message with the case on screen, and looks at the file when that was refused", async () => {
    await press("use-one");
    current = { ...current, text: "steps: 1" };
    shell.send.mockRejectedValueOnce("The case was changed outside Studio.");
    vi.mocked(options.look).mockImplementation(() => expect(options.lock).toHaveBeenLastCalledWith(false));
    await send("freeze it");
    expect(shell.send).toHaveBeenCalledWith("freeze it", "steps: 1");
    expect(options.look).toHaveBeenCalledTimes(1);
    expect(host.querySelector("textarea")!.value).toBe("freeze it");
  });

  it("sends nothing when the user does not save", async () => {
    await press("use-one");
    current = { ...current, dirty: true };
    options.save = async () => false;
    await send("hello");
    expect(shell.send).not.toHaveBeenCalled();
    expect(options.lock).toHaveBeenLastCalledWith(false);
    expect(host.querySelector("textarea")!.value).toBe("hello");
  });

  it("shows what a request would change, from the case itself, and answers once", async () => {
    await press("use-one");
    await send("Use twice as many steps");
    expect(options.lock).toHaveBeenLastCalledWith(true);
    // A new paragraph after a call begins with empty lines.
    tell({ event: "text", text: "\n\nI would like " });
    tell({ event: "text", text: "200 steps." });
    tell(patch());
    await flush();
    expect(log()).toContain("Agent OneI would like 200 steps.");
    expect(cardOf()!.textContent).toContain("Change plate.yaml?");
    expect(cardOf()!.textContent).toContain("Time steps100 → 200");
    expect(status()).toContain("Waiting for you");
    await read();
    host.querySelector<HTMLButtonElement>("[data-agent-action=allow]")!.click();
    host.querySelector<HTMLButtonElement>("[data-agent-action=allow]")!.click();
    await flush();
    expect(shell.answer.mock.calls).toEqual([["c1", true]]);
  });

  it("shows an allowed change and Studio's own check before the fields are free again", async () => {
    let show: () => void = () => undefined;
    options.adopt = () => new Promise((resolve) => (show = () => resolve([{ pointer: "/time/n_steps", before: 100, after: 200 }])));
    await press("use-one");
    await send("go");
    tell(patch());
    await read();
    await press("allow");
    tell({ event: "card_closed", id: "c1", how: "yes" });
    tell({ event: "outcome", id: "c1", outcome: "written", files: [] });
    tell({ event: "turn_ended", turn: 1, end: "finished" });
    tell({ event: "ready" });
    await flush();
    expect(panel.isWorking()).toBe(true);
    show();
    await flush();
    expect(panel.isWorking()).toBe(false);
    expect(options.lock).toHaveBeenLastCalledWith(false);
    expect(log()).toContain("The case was changed, with your permission.Time steps100 → 200");
    expect(log()).toContain("Studio checked the case: it can run.");
    await press("undo");
    expect(options.restore).toHaveBeenCalledWith("old text");
    expect(has("undo")).toBe(false);
  });

  it("does not say that something was done which was refused", async () => {
    await press("use-one");
    await send("go");
    tell({ event: "call", turn: 1, id: 1, tool: "resource_inspect", file: "/cases/old.yaml" });
    expect(status()).toContain("Read old.yaml");
    tell({ event: "call_ended", turn: 1, id: 1, done: false });
    expect(log()).not.toContain("Read old.yaml");
    tell({ event: "call", turn: 1, id: 2, tool: "case_check", file: "/cases/plate.yaml" });
    tell({ event: "call_ended", turn: 1, id: 2, done: true });
    expect(log()).toContain("Checked plate.yaml");
  });

  it("takes a request away that ended without the user", async () => {
    await press("use-one");
    await send("go");
    tell(patch());
    tell({ event: "card_closed", id: "c1", how: "void" });
    expect(cardOf()).toBeNull();
    tell(patch("c2"));
    shell.answer.mockResolvedValueOnce(false);
    await read();
    await press("allow");
    expect(cardOf()).toBeNull();
    expect(log()).toContain("This request was over before your answer.");
  });

  it("says when the agent is silent, but not while the user is asked", async () => {
    await press("use-one");
    await send("go");
    await vi.advanceTimersByTimeAsync(59_000);
    expect(status()).toContain("Working");
    await vi.advanceTimersByTimeAsync(3_000);
    expect(status()).toContain("No sign of the agent for 1 min");
    tell(patch());
    await vi.advanceTimersByTimeAsync(120_000);
    expect(status()).toBe("Waiting for you");
    tell({ event: "card_closed", id: "c1", how: "void" });
    await vi.advanceTimersByTimeAsync(2_000);
    expect(status()).toContain("Working");
    expect(shell.stop).not.toHaveBeenCalled();
    await press("stop");
    expect(shell.stop).toHaveBeenCalledOnce();
  });

  it("shows the context only when the agent reports it", async () => {
    await press("use-one");
    await send("go");
    expect(status()).not.toContain("Context");
    tell({ event: "context", used: 12000, window: 258400 });
    expect(status()).toContain("Context 12,000 of 258,400 tokens");
    tell({ event: "context", used: 13000, window: null });
    expect(status()).toContain("Context 13,000 tokens");
  });

  it("does not take a stopped or uncertain turn for a finished one", async () => {
    await press("use-one");
    await send("go");
    tell({ event: "turn_ended", turn: 1, end: "not_certain" });
    tell({ event: "ready" });
    await flush();
    expect(host.querySelector("[role=alert]")!.textContent).toContain("not certain");
    expect(options.look).toHaveBeenCalled();
  });

  it("keeps the message when it could not be sent", async () => {
    await press("use-one");
    shell.send.mockRejectedValueOnce("The case tools did not start.");
    await send("go");
    expect(host.querySelector("textarea")!.value).toBe("go");
    expect(log()).toContain("The case tools did not start.");
    expect(panel.isWorking()).toBe(false);
  });

  it("warns about experimental options and about files that leave the computer", async () => {
    await press("use-one");
    await send("go");
    tell({ ...(patch() as object), tool: "allow_experimental_options", arguments: {} } as AgentNews);
    await flush();
    expect(cardOf()!.querySelector("[data-agent-warning]")!.textContent).toContain("may give wrong results");
    tell({ ...(patch("c2") as object), tool: "resource_inspect", arguments: {}, opens: ["/cases/old.yaml"] } as AgentNews);
    await flush();
    expect(cardOf()!.textContent).toContain("/cases/old.yaml");
    expect(cardOf()!.textContent).toContain("Stays on this computer");
  });

  it("ends the conversation when another case is opened, and ignores what still comes", async () => {
    await press("use-one");
    current = { ...current, path: "/cases/other.yaml" };
    panel.caseChanged();
    await flush();
    expect(shell.close).toHaveBeenCalledOnce();
    expect(log()).toContain("another case is open now");
    tell(patch());
    expect(cardOf()).toBeNull();
  });

  it("lists, shows and deletes earlier conversations", async () => {
    kept = [
      { id: "a", started: 1, case: "/cases/plate.yaml", agent: "Agent One", title: "More steps", readable: true },
      { id: "b", started: 0, case: "", agent: "", title: "", readable: false },
    ];
    lines = [
      { kind: "start" },
      { kind: "user", text: "More steps" },
      { kind: "agent", text: "I ask for 200." },
      { kind: "card", id: "c", tool: "case_patch", file: "/cases/plate.yaml", arguments: { patch: [{ op: "add", path: "/time/n_steps", value: 200 }] }, opens: [] },
      { kind: "answer", id: "c", how: "no" },
      { kind: "end", end: "stopped_by_user" },
    ];
    await press("history");
    expect(host.querySelectorAll("[data-agent-kept]")).toHaveLength(2);
    expect(host.querySelectorAll("[data-agent-action=show]")).toHaveLength(1);
    await press("show");
    const page = host.querySelector("[data-agent-page]")!.textContent!;
    for (const text of ["More steps", "I ask for 200.", "Asked: Change plate.yaml?", "Time steps200", "You refused this.", "You stopped the agent."]) {
      expect(page).toContain(text);
    }
    await press("back");
    await press("history");
    await press("delete");
    expect(shell.delete).toHaveBeenCalledWith("a");
    options.confirm = async () => false;
    await press("delete-all");
    expect(shell.delete).toHaveBeenCalledOnce();
    const keep = host.querySelector<HTMLInputElement>("[data-agent-keep]")!;
    keep.checked = false;
    keep.dispatchEvent(new Event("change"));
    await flush();
    expect(shell.keep).toHaveBeenCalledWith(false);
  });

  describe("going on from an earlier conversation", () => {
    beforeEach(() => {
      kept = [{ id: "a", started: 1, case: "/cases/plate.yaml", agent: "Agent Two", title: "More steps", readable: true }];
      lines = [
        { kind: "start", agent: "Agent Two" },
        { kind: "user", text: "More steps" },
        { kind: "agent", text: "Done." },
        { kind: "end", end: "finished" },
        { kind: "user", text: "Rename it" },
        { kind: "agent", text: "I ask." },
      ];
    });

    const page = (): HTMLElement => host.querySelector("[data-agent-page]")!;
    async function choosePlace(place: number): Promise<void> {
      await press("history");
      await press("show");
      host.querySelectorAll<HTMLButtonElement>("[data-agent-action=from-here]")[place]!.click();
      await flush();
    }
    async function use(where: HTMLElement): Promise<void> {
      where.querySelector<HTMLButtonElement>("[data-agent-action=use-one]")!.click();
      await flush();
    }

    it("tells the chosen agent up to the place, and shows what it is told", async () => {
      await press("use-one");
      shell.start.mockClear();
      shell.start.mockResolvedValueOnce({ id: "talk-1", notice: "The case stays.\n\nOld case tools." });
      await choosePlace(0);
      expect(page().textContent).toContain("Stays on this computer");
      expect(page().textContent).toContain("The conversation that is open now ends.");
      expect(page().querySelector("[data-agent-earlier]")!.textContent).toContain("Agent TwoDone.");
      expect(page().textContent).not.toContain("went on from an earlier one");
      await use(page());
      expect(shell.start).toHaveBeenCalledWith("/cases/plate.yaml", "one", { conversation: "a", lines: 4 });
      const earlier = host.querySelector("[data-agent-earlier]")!.textContent!;
      expect(earlier).toContain("Agent TwoDone.");
      expect(earlier).not.toContain("Rename it");
      expect(log()).toContain("The case stays.");
      expect(log()).toContain("Old case tools.");
      expect(page()).toBeNull();
      await send("Now 300");
      expect(shell.send).toHaveBeenCalledWith("Now 300", "");
    });

    it("says that conversations before it are told too, with who spoke in them", async () => {
      shell.until.mockResolvedValueOnce({
        lines: [{ kind: "start", agent: "Agent Zero" }, { kind: "user", text: "Secret" }, { kind: "agent", text: "Heard." }, ...lines],
        is_whole: true,
      });
      await choosePlace(1);
      expect(page().textContent).toContain("went on from an earlier one");
      expect(page().textContent).toContain("Agent ZeroHeard.");
      expect(page().textContent).toContain("Agent TwoDone.");
      await use(page());
      expect(shell.start).toHaveBeenCalledWith("/cases/plate.yaml", "one", { conversation: "a", lines: 6 });
      expect(host.querySelector("[data-agent-earlier]")!.textContent).toContain("Secret");
    });

    it("keeps the open conversation when the new one does not begin", async () => {
      await press("use-one");
      await send("hello");
      tell({ event: "text", text: "Here." });
      tell({ event: "ready" });
      await flush();
      current = { ...current, dirty: true };
      options.save = async () => false;
      await choosePlace(0);
      await use(page());
      expect(log()).toContain("Here.");
      expect(log()).toContain("The case was not saved");
      expect(shell.close).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(host.querySelector("textarea"));
      current = { ...current, dirty: false };
      await send("still there?");
      expect(shell.send).toHaveBeenLastCalledWith("still there?", "");
    });

    it("keeps the place when an agent does not start", async () => {
      await choosePlace(0);
      shell.start.mockRejectedValueOnce("Agent One is signed out.");
      await use(page());
      expect(log()).toContain("Agent One is signed out.");
      expect((document.activeElement as HTMLElement).dataset["agentAction"]).toBe("use-one");
      shell.start.mockRejectedValueOnce("Still signed out.");
      await use(host);
      expect(host.querySelectorAll("[data-agent-action=use-one]")).toHaveLength(1);
      await use(host);
      expect(shell.start).toHaveBeenCalledTimes(3);
      expect(shell.start).toHaveBeenLastCalledWith("/cases/plate.yaml", "one", { conversation: "a", lines: 4 });
      expect(host.querySelector("[data-agent-earlier]")).not.toBeNull();
    });

    it("does not open over a conversation to which the user went back meanwhile", async () => {
      await press("use-one");
      let found!: (value: Awaited<ReturnType<AgentShell["list"]>>) => void;
      shell.list.mockReturnValueOnce(new Promise((resolve) => { found = resolve; }));
      await choosePlace(0);
      expect(page().textContent).toContain("Looking for agents");
      await press("back");
      await send("hello");
      found({ agents: [], hint: "" });
      await flush();
      expect(page()).toBeNull();
    });

    it("lets nothing else begin while the new one starts", async () => {
      await press("use-one");
      let begun!: (value: { id: string; notice: string }) => void;
      await choosePlace(0);
      shell.start.mockReturnValueOnce(new Promise((resolve) => { begun = resolve; }));
      await use(page());
      const again = host.querySelector<HTMLButtonElement>("[data-agent-action=new]")!;
      expect(again.disabled).toBe(true);
      expect(host.querySelector<HTMLButtonElement>("[data-agent-action=send]")!.disabled).toBe(true);
      // Another case opened meanwhile does not unlock the start that is running.
      current = { ...current, path: "/cases/other.yaml" };
      panel.caseChanged();
      await flush();
      expect(panel.isWorking()).toBe(true);
      expect(shell.close).not.toHaveBeenCalled();
      begun({ id: "talk-2", notice: "" });
      await flush();
      expect(shell.close).toHaveBeenCalledOnce();
      expect(panel.isWorking()).toBe(false);
      expect(log()).toContain("Another case was opened meanwhile");
      expect(host.querySelector("[data-agent-action=without-earlier]")).toBeNull();
    });

    it("gives up the place with its case or its conversation, or when asked", async () => {
      const fail = async (): Promise<void> => {
        await choosePlace(0);
        shell.start.mockRejectedValueOnce("Signed out.");
        await use(page());
        expect(host.querySelector("[data-agent-action=without-earlier]")).not.toBeNull();
      };
      const isPlain = async (path: string): Promise<void> => {
        expect(host.querySelector("[data-agent-action=without-earlier]")).toBeNull();
        shell.start.mockRejectedValueOnce("Signed out.");
        await use(host);
        expect(shell.start).toHaveBeenLastCalledWith(path, "one", undefined);
      };
      await fail();
      current = { ...current, path: "/cases/other.yaml" };
      panel.caseChanged();
      await flush();
      await isPlain("/cases/other.yaml");
      current = { ...current, path: "/cases/plate.yaml" };
      await fail();
      await press("without-earlier");
      await isPlain("/cases/plate.yaml");
      await fail();
      await press("history");
      await press("delete");
      await press("back");
      await isPlain("/cases/plate.yaml");
    });

    it("says before the choice when a part was deleted, and leaves the focus on a page", async () => {
      shell.until.mockResolvedValueOnce({ lines, is_whole: false });
      await choosePlace(0);
      expect(page().textContent).toContain("An earlier part was deleted");
      expect(page().textContent).toContain("only the newest messages that fit");
      shell.start.mockRejectedValueOnce("Signed out.");
      let found!: (value: Awaited<ReturnType<AgentShell["list"]>>) => void;
      shell.list.mockReturnValueOnce(new Promise((resolve) => { found = resolve; }));
      await use(page());
      await press("history");
      found({ agents: [{ id: "one", name: "Agent One", place: "", note: "", label: "", program: null }], hint: "" });
      await flush();
      expect((document.activeElement as HTMLElement).dataset["agentAction"]).toBe("back");
    });

    it("follows the open case", async () => {
      current = { ...current, path: "/cases/other.yaml" };
      await press("history");
      await press("show");
      expect(host.querySelector("[data-agent-action=from-here]")).toBeNull();
      expect(page().textContent).toContain("open plate.yaml first");
      current = { ...current, path: "/cases/plate.yaml" };
      panel.caseChanged();
      panel.caseChanged();
      await flush();
      expect(host.querySelectorAll("[data-agent-page]")).toHaveLength(1);
      expect(host.querySelectorAll("[data-agent-action=from-here]")).toHaveLength(2);
      current = { ...current, path: "/cases/other.yaml" };
      panel.caseChanged();
      await flush();
      expect(host.querySelector("[data-agent-action=from-here]")).toBeNull();
    });
  });

  it("sends nothing while the screen has more than the file", async () => {
    await press("use-one");
    current = { ...current, dirty: true };
    // The user changed something else while this was saved.
    options.save = vi.fn(async () => true);
    await send("go");
    expect(shell.send).not.toHaveBeenCalled();
    expect(log()).toContain("still has unsaved changes");
    expect(panel.isWorking()).toBe(false);
  });

  it("keeps the case locked from the save on", async () => {
    await press("use-one");
    current = { ...current, dirty: true };
    let locked = false;
    options.save = async () => {
      locked = panel.isWorking();
      current = { ...current, dirty: false };
      return true;
    };
    await send("go");
    expect(locked).toBe(true);
  });

  it("does not replace unsaved changes with the file", async () => {
    await press("use-one");
    await send("go");
    current = { ...current, dirty: true };
    tell({ event: "outcome", id: "c1", outcome: "written", files: [] });
    await flush();
    expect(options.adopt).not.toHaveBeenCalled();
    expect(log()).toContain("not shown yet");
  });

  it("ends a conversation that began for a case that is not open any more", async () => {
    shell.start.mockImplementationOnce(async () => {
      current = { ...current, path: "/cases/other.yaml" };
      return "talk-1";
    });
    await press("use-one");
    expect(shell.close).toHaveBeenCalledOnce();
    expect(host.querySelector("form")!.hidden).toBe(true);
  });

  it("does not take the second click of a double click for the next request", async () => {
    await press("use-one");
    await send("go");
    tell(patch("c1"));
    await read();
    await press("allow");
    tell({ event: "card_closed", id: "c1", how: "yes" });
    tell(patch("c2"));
    await flush();
    await press("allow");
    expect(shell.answer.mock.calls).toEqual([["c1", true]]);
    await read();
    await press("refuse");
    expect(shell.answer).toHaveBeenLastCalledWith("c2", false);
  });

  it("asks the next question about the changed case, and waits for no check", async () => {
    options.check = () => new Promise(() => undefined);
    options.adopt = async () => {
      current = { ...current, authored: { time: { n_steps: 150 } } };
      return [];
    };
    await press("use-one");
    await send("go");
    tell({ event: "outcome", id: "c0", outcome: "written", files: [] });
    tell(patch());
    await flush();
    expect(cardOf()!.textContent).toContain("150 → 200");
    tell({ event: "turn_ended", turn: 1, end: "finished" });
    tell({ event: "ready" });
    await flush();
    expect(panel.isWorking()).toBe(false);
  });

  it("can be stopped while the case is read", async () => {
    let fail: (why: string) => void = () => undefined;
    shell.send.mockImplementationOnce(() => new Promise((_, reject) => (fail = reject)));
    await press("use-one");
    await send("go");
    await press("stop");
    expect(shell.stop).toHaveBeenCalledOnce();
    fail("You stopped this before the agent began.");
    await flush();
    expect(panel.isWorking()).toBe(false);
    expect(host.querySelector("textarea")!.value).toBe("go");
  });

  it("says that a decision is needed, and keeps the keyboard in the panel", async () => {
    await press("use-one");
    await send("go");
    tell(patch());
    await flush();
    expect(host.querySelector("[role=status]")!.textContent).toContain("Change plate.yaml?");
    await read();
    const allow = host.querySelector<HTMLButtonElement>("[data-agent-action=allow]")!;
    allow.focus();
    allow.click();
    await flush();
    expect(document.activeElement).toBe(allow);
    tell({ event: "card_closed", id: "c1", how: "yes" });
    expect(document.activeElement).toBe(host.querySelector("textarea"));
  });

  it("says what is missing when no agent can be used, and looks again", async () => {
    shell.list.mockResolvedValue({ agents: [], hint: "Load a model in LM Studio." });
    await press("look-again");
    expect(log()).toContain("Load a model in LM Studio.");
    expect(has("use-one")).toBe(false);
    shell.list.mockResolvedValue({ agents: [{ id: "two", name: "Two", place: "", note: "", label: "", program: null }], hint: "" });
    await press("look-again");
    expect(has("use-two")).toBe(true);
  });

  it("takes thinking for a sign, and says why there is no answer", async () => {
    await press("use-one");
    await send("go");
    await vi.advanceTimersByTimeAsync(50_000);
    tell({ event: "thinking" });
    await vi.advanceTimersByTimeAsync(20_000);
    expect(status()).toContain("Working");
    tell({ event: "problem", text: "LM Studio does not answer." });
    tell({ event: "turn_ended", turn: 1, end: "failed" });
    expect([...host.querySelectorAll("[role=alert]")].map((item) => item.textContent)).toEqual(["LM Studio does not answer."]);
  });
});
