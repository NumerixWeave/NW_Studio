import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { AgentLink, AgentNews, AgentShell, HistoryLine } from "../../src/platform/agent_client.ts";
import { mountAgentPanel, type AgentPanel, type AgentPanelOptions } from "../../src/workflows/agent_panel.ts";

const flush = async (): Promise<void> => {
  for (let turn = 0; turn < 12; turn += 1) await Promise.resolve();
};

const PROGRAM = "/Applications/Numerix Weave.app/Contents/MacOS/studio";
let host: HTMLElement;
let panel: AgentPanel;
let tell: (news: AgentNews) => void;
let current: { path: string | null; dirty: boolean; authored: unknown; text: string };
let lines: HistoryLine[];
let shell: { [K in keyof AgentShell]: ReturnType<typeof vi.fn> };
let options: AgentPanelOptions;

const find = <T extends HTMLElement = HTMLElement>(selector: string): T | null => host.querySelector<T>(selector);
const action = (name: string): HTMLButtonElement | null => find<HTMLButtonElement>(`[data-agent-action="${name}"]`);
const press = async (name: string): Promise<void> => {
  action(name)!.click();
  await flush();
};
const log = (): string => find("[role=log]")!.textContent!;
const status = (): string => find("[data-agent-status]")!.textContent!;
const box = (): HTMLElement => find("[data-agent-link]")!;
const input = (): HTMLTextAreaElement => find<HTMLTextAreaElement>("textarea")!;
const link = async (state: AgentLink["state"], held = false, name = "codex"): Promise<void> => {
  tell({ event: "link", state, name, held });
  await flush();
};
const write = async (text: string): Promise<void> => {
  input().value = text;
  await press("send");
};
const end = async (how: "finished" | "stopped_by_user" | "changed_outside" | "silent" | "connection_lost"): Promise<void> => {
  tell({ event: "turn_ended", turn: 1, end: how });
  tell({ event: "ready" });
  await flush();
};

beforeEach(async () => {
  vi.useFakeTimers();
  host = document.createElement("aside");
  document.body.replaceChildren(host);
  current = { path: "/cases/plate.yaml", dirty: false, authored: { steps: 1 }, text: "steps: 1\n" };
  lines = [];
  shell = {
    list: vi.fn(async () => ({
      agents: [
        { id: "t", name: "Agent from a terminal", place: "To its provider", note: "It can go around Studio.", label: "", program: PROGRAM },
        { id: "o", name: "Other", place: "Elsewhere", note: "", label: "experimental", program: null },
      ],
      hint: "",
    })),
    start: vi.fn(async () => ({ id: "talk", notice: "" })),
    send: vi.fn(async () => undefined),
    answer: vi.fn(async () => true),
    stop: vi.fn(async () => undefined),
    close: vi.fn(async () => undefined),
    admit: vi.fn(async () => true),
    takeOver: vi.fn(async () => undefined),
    letGoOn: vi.fn(async () => undefined),
    textBefore: vi.fn(async () => ""),
    history: vi.fn(async () => ({ keep: true, conversations: [{ id: "k", started: 1, case: "/cases/plate.yaml", agent: "Agent from a terminal", title: "Old", readable: true }] })),
    read: vi.fn(async () => lines),
    until: vi.fn(async () => ({ lines, is_whole: true })),
    delete: vi.fn(async () => undefined),
    keep: vi.fn(async () => undefined),
    listen: vi.fn(async (hear: (conversation: string, news: AgentNews) => void) => {
      tell = (news) => hear("talk", news);
      return () => undefined;
    }),
  };
  options = {
    shell: shell as unknown as AgentShell,
    current: () => current,
    save: vi.fn(async () => true),
    adopt: vi.fn(async () => []),
    check: vi.fn(async () => ""),
    restore: vi.fn(async () => undefined),
    lock: vi.fn(),
    look: vi.fn(),
    labelOf: (pointer) => pointer,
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

describe("an agent from a terminal", () => {
  it("is told apart from the others before the choice, with what Studio cannot prevent", () => {
    const [first, second] = host.querySelectorAll(".nw-agent__list li");
    expect(first!.textContent).toContain("It can go around Studio.");
    expect(first!.querySelector("button")!.textContent).toBe("Connect");
    expect(first!.querySelector(".nw-agent__chip")).toBeNull();
    expect(second!.querySelector(".nw-agent__chip")!.textContent).toBe("experimental");
  });

  it("shows how to connect each program while it waits, and sends nothing", async () => {
    await press("use-t");
    expect(box().dataset["agentLink"]).toBe("waiting");
    const commands = [...box().querySelectorAll("pre")].map((item) => item.textContent);
    const own = `nw-studio -- '${PROGRAM}' --agent-relay`;
    expect(commands).toEqual([
      `claude mcp add --scope user ${own}`,
      `codex mcp add ${own}`,
      `copilot mcp add ${own}`,
      `grok mcp add ${own}`,
      `agy mcp add ${own}`,
      "Work with me in NumerixWeave Studio",
    ]);
    const labels = [...box().querySelectorAll("[data-agent-program]")].map((item) => item.querySelector(".nw-agent__chip")?.textContent);
    expect(labels).toEqual([undefined, "experimental", "experimental", "experimental", "experimental"]);
    input().value = "hello";
    expect(action("send")!.disabled).toBe(true);
    find("form")!.dispatchEvent(new Event("submit", { cancelable: true }));
    await flush();
    expect(shell.send).not.toHaveBeenCalled();
    expect(options.lock).toHaveBeenLastCalledWith(false);
  });

  it("takes the name of the program, and hears one that was faster than the start", async () => {
    shell.start.mockImplementationOnce(async () => {
      tell({ event: "link", state: "connected", name: "codex", held: false });
      return { id: "talk", notice: "" };
    });
    await press("use-t");
    expect(box().textContent).toContain("calls itself “codex”");
    expect(find("h2")!.textContent).toBe("codex");
    await write("hello");
    expect(shell.send).toHaveBeenCalledWith("hello", "steps: 1\n");
    tell({ event: "text", text: "Hi." });
    expect(log()).toContain("codexHi.");
  });

  it("says when a message is not read, and gives it back when it never was", async () => {
    await press("use-t");
    await link("connected");
    await write("hello");
    expect(status()).toContain("Waiting until codex reads your message");
    await vi.advanceTimersByTimeAsync(12_000);
    expect(status()).toContain("Work with me in NumerixWeave Studio");
    tell({ event: "thinking" });
    expect(status()).toContain("Working");
    await vi.advanceTimersByTimeAsync(61_000);
    expect(status()).toContain("Look at its terminal");
    await end("finished");
    await write("again");
    tell({ event: "not_taken", text: "again" });
    await link("lost");
    await end("connection_lost");
    expect(input().value).toBe("again");
    expect(log()).toContain("has not read your message");
    expect(action("send")!.disabled).toBe(true);
    expect(box().dataset["agentLink"]).toBe("lost");
    expect(options.lock).toHaveBeenLastCalledWith(false);
  });

  it("locks the case before something from the terminal begins", async () => {
    await press("use-t");
    await link("connected");
    shell.admit.mockImplementationOnce(async () => {
      expect(options.lock).toHaveBeenLastCalledWith(true);
      return true;
    });
    tell({ event: "asked", id: 7 });
    await flush();
    expect(shell.admit.mock.calls).toEqual([[7, "yes", "steps: 1\n"]]);
    tell({ event: "begun" });
    expect(log()).toContain("Asked in the terminal.");
    expect(panel.isWorking()).toBe(true);
    await end("finished");
    expect(log()).toContain("The answer is in the terminal.");
    expect(panel.isWorking()).toBe(false);
  });

  it("begins nothing over unsaved changes, while it is busy, or when Studio waits no longer", async () => {
    await press("use-t");
    await link("connected");
    current = { ...current, dirty: true };
    tell({ event: "asked", id: 1 });
    await flush();
    expect(log()).toContain("Save the case, then ask again.");
    expect(panel.isWorking()).toBe(false);
    current = { ...current, dirty: false };
    shell.admit.mockResolvedValueOnce(false);
    tell({ event: "asked", id: 2 });
    await flush();
    expect(panel.isWorking()).toBe(false);
    await write("hello");
    tell({ event: "asked", id: 3 });
    await flush();
    expect(shell.admit.mock.calls).toEqual([[1, "unsaved"], [2, "yes", "steps: 1\n"], [3, "busy"]]);
  });

  it("lets a message take the place of what was asked in the terminal", async () => {
    await press("use-t");
    await link("connected");
    tell({ event: "asked", id: 1 });
    await flush();
    tell({ event: "begun" });
    await write("do this instead");
    expect(shell.takeOver).toHaveBeenCalledTimes(1);
    expect(shell.send).not.toHaveBeenCalled();
    await end("finished");
    expect(shell.send.mock.calls).toEqual([["do this instead", "steps: 1\n"]]);
    expect(log()).not.toContain("The answer is in the terminal.");
    await end("finished");
    // The same when Studio has given up what was asked before it began.
    let answer: (goesOn: boolean) => void = () => undefined;
    shell.admit.mockImplementationOnce(() => new Promise((resolve) => (answer = resolve)));
    tell({ event: "asked", id: 2 });
    await flush();
    await write("and this");
    answer(false);
    await flush();
    expect(shell.send).toHaveBeenLastCalledWith("and this", "steps: 1\n");
    // For a message of the user, the next one waits as with every agent.
    expect(action("send")!.disabled).toBe(true);
  });

  it("shows a change against the case that is on screen, or says that it cannot", async () => {
    await press("use-t");
    await link("connected");
    const ask = async (id: string, text: string): Promise<string> => {
      tell({ event: "card", id, turn: 1, tool: "case_patch", file: "/cases/plate.yaml", preview: null, opens: [], text, arguments: { patch: [{ op: "replace", path: "/steps", value: 1 }] } });
      await flush();
      return find("[data-agent-card]")!.textContent!;
    };
    expect(await ask("a", "steps: 1\n")).toContain("No setting gets another value.");
    const other = await ask("b", "steps: 5\n");
    expect(other).not.toContain("No setting gets another value.");
    expect(other).toContain("not as you see it in Studio");
    expect(other).toContain("/steps");
  });

  it("offers to let the terminal go on after a stop", async () => {
    await press("use-t");
    await link("connected");
    expect(action("allow-requests")).toBeNull();
    await link("connected", true);
    await end("stopped_by_user");
    await press("allow-requests");
    expect(shell.letGoOn).toHaveBeenCalledTimes(1);
    await link("connected", false);
    expect(action("allow-requests")).toBeNull();
  });

  it("says who may have changed the case, and can be used again", async () => {
    await press("use-t");
    await link("connected");
    await write("hello");
    await end("changed_outside");
    expect(log()).toContain("may have changed it with its own tools");
    expect(options.look).toHaveBeenCalled();
    expect(action("send")!.disabled).toBe(false);
  });

  it("keeps the lines on screen while the user copies one", async () => {
    await press("use-t");
    const before = box();
    current = { ...current, dirty: true };
    panel.refresh();
    expect(box()).toBe(before);
  });

  it("leaves nothing of the connection for another agent", async () => {
    await press("use-t");
    await link("connected");
    await press("new");
    expect(find("[data-agent-link]")).toBeNull();
    await press("use-o");
    expect(find("[data-agent-link]")).toBeNull();
    expect(action("send")!.disabled).toBe(false);
    expect(find("h2")!.textContent).toBe("Other");
  });

  it("shows a kept conversation with the name of its program", async () => {
    lines = [
      { kind: "start", agent: "Agent from a terminal" },
      { kind: "connected", name: "codex" },
      { kind: "user", text: "(Asked in the terminal)", from: "terminal" },
      { kind: "agent", text: "Done." },
      { kind: "end", end: "changed_outside" },
      { kind: "disconnected", name: "codex" },
    ];
    await press("history");
    await press("show");
    const page = find("[data-agent-page]")!.textContent!;
    for (const part of ["codex is connected.", "Asked in the terminal.", "codexDone.", "its own tools", "The connection to codex is lost."]) expect(page).toContain(part);
    expect(action("from-here")).not.toBeNull();
  });
});
