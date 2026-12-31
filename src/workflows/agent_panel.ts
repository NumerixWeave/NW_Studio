/**
 * The panel in which the user talks to an agent about the open case.
 *
 * What the agent says is text of the agent. What happened to the case is told by Studio, from the
 * file and from its own check.
 */

import type { AgentCard, AgentInfo, AgentLink, AgentNews, AgentShell, HistoryLine, HistoryPoint, KeptConversation } from "../platform/agent_client.ts";
import type { DocumentChange } from "../platform/document_changes.ts";
import { messageOf } from "../platform/results_folder.ts";
import { changeTexts } from "../platform/value_summary.ts";
import { chip, FIRST_WORDS, renderTerminalLink } from "./terminal_link.ts";
import { callText, cardWords, endText, fileName, outcomeText } from "./agent_words.ts";

/** After this time without a sign of the agent, the panel says so. */
const SILENT_MS = 60_000;
const TICK_MS = 1_000;
const MAX_CHANGES = 12;
/** After this time a message that a program in the terminal has not read needs a hint. */
const UNTAKEN_MS = 10_000;
/** A new request takes no click for this long: a second click may be meant for the one before. */
const UNREAD_MS = 600;

export interface AgentPanelOptions {
  shell: AgentShell;
  /** The open case, whether the screen shows more than the file has, and the text of the file that it shows. */
  current: () => { path: string | null; dirty: boolean; authored: unknown; text: string | null };
  /** Save the case, asking for a name when it has none. False when it was not saved. */
  save: () => Promise<boolean>;
  /** Show the file as an allowed change has left it; the changes are what the user sees change. */
  adopt: () => Promise<readonly DocumentChange[]>;
  /** Studio's own check, in a sentence; "" when there is none. */
  check: () => Promise<string>;
  /** Put a text back into the file, in place of what is there now. */
  restore: (text: string) => Promise<void>;
  /** The agent works, so nothing else may change, save or run the case. */
  lock: (locked: boolean) => void;
  /** Look at the file now: the agent has stopped, and the file may be another one. */
  look: () => void;
  labelOf: (pointer: string) => string;
  confirm: (question: string, agree: string) => Promise<boolean>;
  onClose: () => void;
}

export interface AgentPanel {
  open(): Promise<void>;
  /** The open case may be another one now. */
  caseChanged(): void;
  /** The agent has the case: the user can look at it only. */
  isWorking(): boolean;
  /** The user has unsaved changes, or has none any more. */
  refresh(): void;
  destroy(): void;
}

interface Talk {
  id: string;
  agent: AgentInfo;
  path: string;
}

/** A place in a kept conversation from which a new one goes on. */
interface Earlier {
  point: HistoryPoint;
  started: number;
  /** What the agent is told, with the conversations before. */
  lines: readonly HistoryLine[];
}

/** While "sending", the shell prepares the turn, which reads the input files and can take a while. */
type Phase = "idle" | "starting" | "sending" | "working" | "stopping";

export function mountAgentPanel(host: HTMLElement, options: AgentPanelOptions): AgentPanel {
  let talk: Talk | null = null;
  let phase: Phase = "idle";
  let card: AgentCard | null = null;
  /** Tools of the cards, for the sentence about what became of them. */
  const tools = new Map<string, string>();
  const calls = new Map<number, string>();
  let lastSign = 0;
  let turnStart = 0;
  let context: { used: number; window: number | null } | null = null;
  let changedInTurn = false;
  let answering = false;
  /** The request on screen, with its buttons. */
  let drawn: { id: string; buttons: HTMLButtonElement[]; since: number } | null = null;
  /** Only the check of the latest change is worth telling. */
  let lastCheck = 0;
  let locked = false;
  let wasDirty = false;
  /**
   * Changes are shown one after the other. A request waits for them, because its old values come
   * from the case on screen, and so does the end of the turn.
   */
  let shown: Promise<void> = Promise.resolve();
  /** An agent is being started, maybe beside a conversation that is still open. */
  let isStarting = false;
  /** The choice on screen goes on from this conversation about this case. */
  let boundChoice: { conversation: string; path: string | null } | null = null;
  /** The page of a kept conversation, with the open case for which it was drawn. */
  let pageOfCase: { path: string | null; draw: () => void } | null = null;
  /** The connection to the terminal; null for an agent that Studio has started. */
  let link: AgentLink | null = null;
  let drawnLink = "";
  /** What the agent works on was asked for in the terminal. */
  let isFromTerminal = false;
  /** The message in the field is sent when what was asked in the terminal has ended. */
  let isNext = false;
  /** The agent was heard in this turn, and has said something in it. */
  let wasHeard = false;
  let hasSpoken = false;
  /** News of a conversation that is just beginning. */
  let early: { conversation: string; news: AgentNews }[] = [];
  /** The paragraph that the agent is writing. */
  let speech: HTMLElement | null = null;

  const head = element("header", "nw-agent__head");
  const connection = element("div");
  const log = element("div", "nw-agent__log");
  log.setAttribute("role", "log");
  log.setAttribute("aria-label", "Conversation");
  const decision = element("div", "nw-agent__decision");
  // Says that a decision is needed, once and without the clock of the status line.
  const announcer = element("p", "visually-hidden");
  announcer.setAttribute("role", "status");
  const status = element("p", "nw-agent__status");
  status.setAttribute("data-agent-status", "");
  const form = element("form", "nw-agent__form");
  const label = element("label");
  label.textContent = "Your message";
  label.htmlFor = "nw-agent-text";
  const input = element("textarea");
  input.id = "nw-agent-text";
  input.rows = 3;
  const send = button("Send", "send", () => undefined, "nw-button--primary");
  send.type = "submit";
  const sendNote = element("small");
  const row = element("div", "nw-agent__row");
  row.append(send, sendNote);
  form.append(label, input, row);
  host.classList.add("nw-agent");
  host.replaceChildren(head, connection, log, announcer, decision, status, form);

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void submit();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    void submit();
  });

  const timer = window.setInterval(paintStatus, TICK_MS);
  let stopListening: () => void = () => undefined;
  let gone = false;
  const listening = options.shell.listen((conversation, news) => {
    if (talk !== null && conversation === talk.id) hear(news);
    else if (isStarting) early.push({ conversation, news });
  }).then((stop) => {
    if (gone) stop();
    else stopListening = stop;
  });

  function setLock(lock: boolean): void {
    if (lock === locked) return;
    locked = lock;
    options.lock(lock);
  }

  // --- The conversation ------------------------------------------------------------------------

  /** With `earlier` the agent is told what was said up to a point in a kept conversation. */
  async function start(agent: AgentInfo, earlier?: Earlier): Promise<void> {
    if (phase !== "idle") return;
    let hasBegun = false;
    let isOtherCase = false;
    isStarting = true;
    early = [];
    phase = "starting";
    paint();
    try {
      await listening;
      setLock(true);
      const saved = await savedCase();
      if (saved === null) {
        if (earlier !== undefined) problem("The case was not saved, so no new conversation has begun.");
        return;
      }
      // The shell ends the conversation that is open only when the new one has begun.
      const { id, notice } = await options.shell.start(saved, agent.id, earlier?.point);
      if (options.current().path !== saved) {
        await options.shell.close();
        talk = null;
        link = null;
        isOtherCase = true;
        return;
      }
      talk = { id, agent, path: saved };
      link = agent.program === null ? null : { state: "waiting", name: "", held: false };
      hasBegun = true;
      boundChoice = null;
      card = null;
      calls.clear();
      context = null;
      changedInTurn = false;
      log.replaceChildren(...(earlier === undefined ? [] : [earlierBox(earlier, `Earlier conversation, ${new Date(earlier.started).toLocaleString()}`)]));
      const rule = link === null
        ? "It reads this file and its input files, and asks you before every change."
        : "Through Studio it reads this file and its input files, and Studio asks you before every change that it makes this way.";
      step(`The agent works on ${fileName(saved)}. ${rule} What it writes can be wrong: rely on the values that Studio shows.`);
      for (const part of notice.split("\n\n")) if (part !== "") step(part);
    } catch (error) {
      problem(messageOf(error));
    } finally {
      isStarting = false;
      phase = "idle";
      setLock(false);
      paint();
      // The old conversation, when its case was saved under another name meanwhile.
      followCase();
      for (const { conversation, news } of early.splice(0)) if (talk?.id === conversation) hear(news);
      if (isOtherCase) {
        await showChoice();
        problem("Another case was opened meanwhile. Choose the agent again.");
      } else if (hasBegun || (talk !== null && earlier !== undefined)) input.focus();
      else if (earlier !== undefined) await showChoice(earlier);
    }
  }

  /** The path of the case, saved as it is on screen; null when it was not saved. */
  async function savedCase(): Promise<string | null> {
    const { path, dirty } = options.current();
    if ((path === null || dirty) && !(await options.save())) return null;
    const now = options.current();
    if (now.dirty) throw new Error("The case still has unsaved changes, so nothing was sent.");
    return now.path;
  }

  async function submit(): Promise<void> {
    const text = input.value.trim();
    if (talk === null || text === "" || !canSend()) return;
    if (phase === "working") {
      isNext = true;
      phase = "stopping";
      paint();
      // The rest follows when the agent is ready.
      await options.shell.takeOver().catch((error: unknown) => {
        isNext = false;
        if (phase === "stopping") phase = "working";
        problem(messageOf(error));
        paint();
      });
      return;
    }
    phase = "starting";
    paint();
    const own = talk;
    let isRefused = false;
    try {
      // From here on, or an edit made during the save would be lost with the agent's first change.
      setLock(true);
      const saved = await savedCase();
      // Saving under another name begins another case.
      if (saved === null || talk !== own || saved !== own.path) return;
      phase = "sending";
      paint();
      changedInTurn = false;
      calls.clear();
      turnStart = lastSign = Date.now();
      wasHeard = hasSpoken = false;
      const said = message("You", text);
      said.classList.add("nw-agent__own");
      input.value = "";
      try {
        await options.shell.send(text, options.current().text);
        // The answer can be there before this call returns.
        if (phase === "sending") phase = "working";
      } catch (error) {
        said.remove();
        input.value = text;
        isRefused = true;
        throw error;
      }
    } catch (error) {
      phase = "idle";
      problem(messageOf(error));
    } finally {
      // Still "starting" when the case was not saved.
      if (phase === "starting") phase = "idle";
      if (phase === "idle") setLock(false);
      // The file may be another one, and the user has to see that before the next try.
      if (isRefused) options.look();
      paint();
    }
  }

  /** Send works while the agent does, when that is for something asked in the terminal. */
  function canSend(): boolean {
    if (link !== null && link.state !== "connected") return false;
    return phase === "idle" || (phase === "working" && isFromTerminal);
  }

  /** Something was asked in the terminal. The case is locked first, so that no edit gets lost. */
  async function admit(id: number): Promise<void> {
    const own = talk;
    const { dirty, path, text } = options.current();
    if (own === null || phase !== "idle" || path !== own.path) {
      await options.shell.admit(id, "busy");
      return;
    }
    if (dirty) {
      problem(`${speaker()} was asked in the terminal to work on the case, but you have changes that are not saved. Save the case, then ask again.`);
      await options.shell.admit(id, "unsaved");
      return;
    }
    phase = "working";
    isFromTerminal = true;
    wasHeard = hasSpoken = false;
    changedInTurn = false;
    calls.clear();
    turnStart = lastSign = Date.now();
    setLock(true);
    paint();
    const goesOn = await options.shell.admit(id, "yes", text).catch(() => false);
    if (goesOn || talk !== own) return;
    phase = "idle";
    isFromTerminal = false;
    setLock(false);
    paint();
    sendNext();
  }

  /** Send the message that has waited for the end of what was asked in the terminal. */
  function sendNext(): void {
    if (!isNext) return;
    isNext = false;
    void submit();
  }

  async function allowRequests(): Promise<void> {
    await options.shell.letGoOn().catch((error: unknown) => problem(messageOf(error)));
  }

  /** Who the agent is on screen: in a terminal it has a name of its own. */
  function speaker(): string {
    return link !== null && link.name !== "" ? link.name : (talk?.agent.name ?? "Agent");
  }

  /** What the shell says about the connection, which is no sign that the agent is at work. */
  function hearOfTerminal(news: AgentNews): boolean {
    switch (news.event) {
      case "link": {
        const before = link?.state;
        link = { state: news.state, name: news.name, held: news.held };
        if (link.state !== before && link.state === "connected") step(`${link.name} is connected.`);
        // The end of a turn says it too.
        if (link.state !== before && link.state === "lost" && phase === "idle") step(`The connection to ${link.name} is lost.`);
        paint();
        return true;
      }
      case "asked":
        void admit(news.id).catch((error: unknown) => problem(messageOf(error)));
        return true;
      case "begun":
        step("Asked in the terminal.");
        return true;
      case "not_taken": {
        const isBack = input.value.trim() === "";
        if (isBack) input.value = news.text;
        problem(`The agent has not read your message.${isBack ? " It is in the field again." : ""}`);
        return true;
      }
      default:
        return false;
    }
  }

  function hear(news: AgentNews): void {
    if (hearOfTerminal(news)) return;
    lastSign = Date.now();
    wasHeard = true;
    if (phase === "sending") phase = "working";
    switch (news.event) {
      case "text":
        hasSpoken = true;
        speak(news.text);
        break;
      case "thinking":
        break;
      case "problem":
        problem(news.text);
        break;
      case "context":
        context = { used: news.used, window: news.window };
        break;
      case "call":
        calls.set(news.id, callText(news.tool, news.file));
        speech = null;
        break;
      case "call_ended": {
        const text = calls.get(news.id) ?? "";
        calls.delete(news.id);
        if (text !== "" && news.done) step(text);
        break;
      }
      case "card":
        card = news;
        void shown.then(paintDecision);
        // What became of a setup is told by its outcome.
        if (news.tool === "case_workflow") calls.clear();
        answering = false;
        tools.set(news.id, news.tool);
        speech = null;
        break;
      case "card_closed":
        if (card?.id === news.id) card = null;
        if (news.how === "no") step("You refused this.");
        paintDecision();
        break;
      case "outcome": {
        const tool = tools.get(news.id) ?? "";
        const text = outcomeText(news.outcome, tool, news.files);
        const wrote = news.outcome === "written" || news.outcome === "written_not_ready";
        const isCase = wrote && tool !== "case_new" && tool !== "case_freeze";
        if (isCase) changedInTurn = true;
        const place = step(text);
        if (isCase) shown = shown.then(() => showChange(place));
        break;
      }
      case "turn_ended": {
        if (phase !== "idle") phase = "stopping";
        card = null;
        calls.clear();
        speech = null;
        const text = endText(news.end, link !== null);
        if (news.end === "finished" && isFromTerminal && !hasSpoken && !isNext) step("The answer is in the terminal.");
        if (text !== "") problem(text);
        paintDecision();
        break;
      }
      case "ready":
        // The last change is on screen before the user can edit again.
        void shown.then(() => {
          if (phase === "idle") return;
          phase = "idle";
          isFromTerminal = false;
          setLock(false);
          options.look();
          paint();
          sendNext();
        });
        break;
    }
    paintStatus();
  }

  async function showChange(place: HTMLElement): Promise<void> {
    try {
      if (options.current().dirty) {
        // The look at the end of the turn asks the user about the two versions.
        problem("You have unsaved changes, so the changed case is not shown yet.");
        return;
      }
      const changes = await options.adopt();
      if (changes.length > 0) place.appendChild(changeList(changes));
      void tellCheck();
    } catch (error) {
      problem(`The changed case could not be shown: ${messageOf(error)}`);
    }
  }

  /** A check can take minutes for a large mesh, so nothing waits for it. */
  async function tellCheck(): Promise<void> {
    const own = ++lastCheck;
    const about = talk;
    const text = await options.check().catch((error: unknown) => `Studio could not check the case: ${messageOf(error)}`);
    if (text !== "" && own === lastCheck && talk === about) step(text);
  }

  async function decide(id: string, yes: boolean): Promise<void> {
    if (card?.id !== id || answering || drawn?.id !== id || Date.now() - drawn.since < UNREAD_MS) return;
    // Until the shell has said that the card is closed, a second click does nothing.
    answering = true;
    paintDecision();
    try {
      if (!(await options.shell.answer(id, yes)) && card?.id === id) {
        card = null;
        step("This request was over before your answer.");
      }
    } catch (error) {
      problem(messageOf(error));
    }
    answering = false;
    paintDecision();
  }

  async function undo(): Promise<void> {
    if (phase !== "idle") return;
    phase = "starting";
    setLock(true);
    paint();
    try {
      if (options.current().dirty && !(await options.confirm("Discard what you have changed since, and go back?", "Go back"))) return;
      await options.restore(await options.shell.textBefore());
      changedInTurn = false;
      step("The case is again as it was before your last message.");
    } catch (error) {
      problem(messageOf(error));
    } finally {
      phase = "idle";
      setLock(false);
      paint();
    }
  }

  async function stop(): Promise<void> {
    if (phase !== "working" && phase !== "sending") return;
    phase = "stopping";
    paint();
    await options.shell.stop().catch((error: unknown) => problem(messageOf(error)));
  }

  async function leave(): Promise<void> {
    if (talk === null) return;
    talk = null;
    link = null;
    isNext = isFromTerminal = false;
    card = null;
    phase = "idle";
    setLock(false);
    paint();
    await options.shell.close().catch((error: unknown) => problem(messageOf(error)));
  }

  /** What is on screen belongs to one case. */
  function followCase(): void {
    const { path } = options.current();
    if (talk === null) {
      if (boundChoice !== null && boundChoice.path !== path) void showChoice();
      return;
    }
    if (path === talk.path) return;
    const name = fileName(talk.path);
    void leave().then(async () => {
      await showChoice();
      step(`The conversation about ${name} has ended, because another case is open now.`);
    });
  }

  async function choose(): Promise<void> {
    if (phase !== "idle") return;
    await leave();
    log.replaceChildren();
    paint();
    await showChoice();
  }

  // --- What is on screen ------------------------------------------------------------------------

  function paint(): void {
    const title = element("div");
    const name = element("h2");
    name.textContent = speaker();
    const place = element("small");
    place.textContent = talk ? `${talk.agent.place} · ${fileName(talk.path)}` : "It works on the open case and asks before every change.";
    title.append(name, place);
    const actions = element("div", "nw-agent__row");
    const isBusy = phase === "working" || phase === "sending" || phase === "stopping";
    // The buttons are made anew, and the keyboard must not fall out of the panel.
    const focused = head.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset["agentAction"] : undefined;
    if (isBusy) {
      const stopButton = button("Stop", "stop", () => void stop());
      stopButton.disabled = phase === "stopping";
      actions.append(stopButton);
    } else {
      if (talk && changedInTurn) actions.append(button("Undo the last changes", "undo", () => void undo()));
      if (talk) actions.append(button("New conversation", "new", () => void choose()));
      actions.append(button("Earlier conversations", "history", () => void showHistory()));
      actions.append(button("Close", "close", options.onClose));
    }
    for (const item of actions.querySelectorAll("button")) if (phase === "starting") item.disabled = true;
    head.replaceChildren(title, actions);
    form.hidden = talk === null;
    paintLink();
    if (focused !== undefined) {
      const same = head.querySelector<HTMLButtonElement>(`[data-agent-action="${focused}"]:not(:disabled)`);
      (same ?? (form.hidden ? null : input))?.focus();
    }
    send.disabled = !canSend();
    const { dirty } = options.current();
    wasDirty = dirty;
    send.textContent = dirty ? "Save and send" : "Send";
    sendNote.textContent = noteOnSend(dirty);
    paintDecision();
    paintStatus();
  }

  function noteOnSend(dirty: boolean): string {
    if (link !== null && link.state !== "connected") return "You can send when a program is connected.";
    if (phase === "working" && isFromTerminal) return "A message from here ends what you asked in the terminal. The fields of the case are locked until then.";
    if (phase !== "idle") return "The fields of the case are locked while the agent works.";
    if (dirty) return "The agent works on the saved file, so your changes are saved first.";
    return link === null ? "The agent cannot start a run. You do that with Run." : "Through Studio the agent cannot start a run. You do that with Run.";
  }

  function paintLink(): void {
    const program = talk?.agent.program ?? null;
    // Drawn only when it is different, because the user may be copying from it.
    const next = link === null || program === null ? "" : JSON.stringify([talk!.id, link]);
    if (next === drawnLink) return;
    drawnLink = next;
    const hadFocus = connection.contains(document.activeElement);
    connection.replaceChildren(...(next === "" ? [] : [renderTerminalLink(link!, program!, () => void allowRequests())]));
    if (hadFocus && !form.hidden) input.focus();
  }

  function paintStatus(): void {
    status.textContent = statusText();
    status.hidden = status.textContent === "";
    const silent = phase === "working" && card === null && Date.now() - lastSign >= SILENT_MS;
    status.toggleAttribute("data-silent", silent);
  }

  function statusText(): string {
    const used = context === null ? "" : `Context ${count(context.used)}${context.window ? ` of ${count(context.window)}` : ""} tokens`;
    const join = (...parts: string[]): string => parts.filter((part) => part !== "").join(" · ");
    if (phase === "starting") return "Preparing…";
    if (phase === "sending") return "Reading the case and its input files…";
    if (phase === "stopping") return "Finishing…";
    if (phase !== "working") return used;
    if (card !== null) return join("Waiting for you", used);
    const now = Date.now();
    const quiet = now - lastSign;
    if (link !== null && !isFromTerminal && !wasHeard) {
      return now - turnStart < UNTAKEN_MS
        ? `Waiting until ${link.name} reads your message`
        : `${link.name} has not read your message yet. When it does nothing, tell it in the terminal: ${FIRST_WORDS}`;
    }
    if (quiet >= SILENT_MS && link !== null) return join(`Nothing from ${link.name} for ${seconds(quiet)}. Look at its terminal, or stop it.`, used);
    if (quiet >= SILENT_MS) return join(`No sign of the agent for ${seconds(quiet)}. You can stop it.`, used);
    const doing = [...calls.values()].filter((text) => text !== "").pop();
    return join("Working", doing ?? "", seconds(now - turnStart), used);
  }

  function paintDecision(): void {
    if (card === null || talk === null) {
      const hadFocus = decision.contains(document.activeElement);
      decision.replaceChildren();
      announcer.textContent = "";
      drawn = null;
      if (hadFocus) input.focus();
      return;
    }
    // The buttons stay while the answer is on its way, and with them the focus.
    if (drawn?.id !== card.id) drawCard(card, talk.agent.place);
    paintChoices();
  }

  function drawCard(asked: AgentCard, place: string): void {
    const { authored, text } = options.current();
    const words = cardWords(asked, place, options.labelOf, authored, asked.text === text);
    const box = element("section");
    box.setAttribute("data-agent-card", asked.id);
    box.setAttribute("aria-label", "Your decision");
    const title = element("h3");
    title.textContent = words.title;
    box.append(title);
    if (words.warning !== "") {
      const warning = paragraph(words.warning);
      warning.setAttribute("data-agent-warning", "");
      box.append(warning);
    }
    if (words.rows.length > 0) box.append(rows(words.rows));
    for (const note of words.notes) box.append(paragraph(note));
    const actions = element("div", "nw-agent__row");
    const buttons = [
      button("Allow", "allow", () => void decide(asked.id, true), "nw-button--primary"),
      button("Refuse", "refuse", () => void decide(asked.id, false)),
    ];
    actions.append(...buttons);
    box.append(actions);
    const hadFocus = decision.contains(document.activeElement);
    decision.replaceChildren(box);
    decision.scrollTop = 0;
    drawn = { id: asked.id, buttons, since: Date.now() };
    window.setTimeout(paintChoices, UNREAD_MS);
    announcer.textContent = `The agent asks for your decision. ${words.title} ${words.warning}`.trim();
    if (hadFocus) input.focus();
  }

  function paintChoices(): void {
    if (drawn === null) return;
    const waits = answering || Date.now() - drawn.since < UNREAD_MS;
    for (const item of drawn.buttons) item.setAttribute("aria-disabled", String(waits));
  }

  /** Add to the log, and follow it unless the user has scrolled back. */
  function add(item: HTMLElement): void {
    const follows = log.scrollHeight - log.scrollTop - log.clientHeight < 40;
    log.appendChild(item);
    if (follows) log.scrollTop = log.scrollHeight;
  }

  function message(who: string, text: string): HTMLElement {
    const item = messageItem(who, text);
    speech = null;
    add(item);
    return item;
  }

  function speak(text: string): void {
    if (speech === null) {
      text = text.trimStart();
      if (text === "") return;
      speech = message(speaker(), "").querySelector("p");
    }
    const follows = log.scrollHeight - log.scrollTop - log.clientHeight < 40;
    speech!.textContent += text;
    if (follows) log.scrollTop = log.scrollHeight;
  }

  function step(text: string): HTMLElement {
    const last = log.lastElementChild;
    // An agent often looks at the same thing twice.
    if (last instanceof HTMLElement && last.dataset["agentStep"] === text) return last;
    const item = stepItem(text);
    speech = null;
    add(item);
    return item;
  }

  function problem(text: string): void {
    const item = stepItem(text);
    item.setAttribute("role", "alert");
    item.classList.add("nw-agent__problem");
    speech = null;
    add(item);
  }

  function changeList(changes: readonly DocumentChange[]): HTMLElement {
    const list = rows(
      changes.slice(0, MAX_CHANGES).map((change) => {
        const [before, after] = changeTexts(change.before, change.after);
        return { name: options.labelOf(change.pointer), before, after };
      })
    );
    if (changes.length > MAX_CHANGES) {
      const more = element("li");
      more.textContent = `and ${changes.length - MAX_CHANGES} more`;
      list.appendChild(more);
    }
    return list;
  }

  // --- Choosing an agent, and earlier conversations ----------------------------------------------

  /** With `earlier`, an agent did not start: the reason stays on screen, and another one can go on. */
  async function showChoice(earlier?: Earlier): Promise<void> {
    let offered: Awaited<ReturnType<AgentShell["list"]>>;
    const looking = paragraph("Looking for agents…");
    log.append(looking);
    try {
      offered = await options.shell.list();
    } catch (error) {
      problem(messageOf(error));
      return;
    } finally {
      looking.remove();
    }
    if (talk !== null) return;
    const choice = element("div", "nw-agent__choice");
    if (earlier !== undefined) choice.append(paragraph("Choose an agent to go on from the earlier conversation:"));
    choice.append(agentList(offered.agents, (agent) => void start(agent, earlier)));
    if (offered.hint !== "") choice.append(paragraph(offered.hint));
    // A program that was started, or a model that was loaded, meanwhile.
    choice.append(button("Look again", "look-again", () => void showChoice(earlier)));
    if (earlier === undefined) {
      boundChoice = null;
      log.replaceChildren(choice);
      return;
    }
    boundChoice = { conversation: earlier.point.conversation, path: options.current().path };
    choice.append(button("Begin without the earlier conversation", "without-earlier", () => void showChoice()));
    log.querySelector(".nw-agent__choice")?.remove();
    log.append(choice);
    // The button that was pressed is gone, and the keyboard must not fall out of the panel.
    if (document.activeElement === document.body) choice.querySelector("button")?.focus();
  }

  function agentList(agents: readonly AgentInfo[], use: (agent: AgentInfo) => void): HTMLElement {
    const list = element("ul", "nw-agent__list");
    for (const agent of agents) {
      const item = element("li");
      const words = element("div");
      const name = element("strong");
      name.textContent = agent.name;
      if (agent.label !== "") name.append(" ", chip(agent.label));
      const place = element("small");
      place.textContent = agent.place;
      words.append(name, place);
      if (agent.note !== "") {
        const note = element("small");
        note.textContent = agent.note;
        words.append(note);
      }
      item.append(words, button(agent.program === null ? "Use" : "Connect", `use-${agent.id}`, () => use(agent)));
      list.append(item);
    }
    return list;
  }

  async function showHistory(): Promise<void> {
    let kept: Awaited<ReturnType<AgentShell["history"]>>;
    try {
      kept = await options.shell.history();
    } catch (error) {
      problem(messageOf(error));
      return;
    }
    openPage("Earlier conversations", (page, again) => {
      const keep = element("label", "nw-agent__keep");
      const box = element("input");
      box.type = "checkbox";
      box.checked = kept.keep;
      box.setAttribute("data-agent-keep", "");
      box.addEventListener("change", () => void act(() => options.shell.keep(box.checked), again));
      keep.append(box, "Keep new conversations on this computer");
      page.append(keep, paragraph("They hold your messages, the answers and what you allowed. They do not hold what the case tools returned. The provider of the agent may keep a copy of its own."));
      if (kept.conversations.length === 0) {
        page.append(paragraph("There are none."));
        return;
      }
      const list = element("ul", "nw-agent__list");
      for (const entry of kept.conversations) list.append(historyItem(entry, again));
      page.append(list, button("Delete all", "delete-all", () => void remove(null, "Delete all conversations?", again)));
    });
  }

  function historyItem(entry: KeptConversation, again: () => void): HTMLElement {
    const item = element("li");
    item.setAttribute("data-agent-kept", entry.id);
    const words = element("div");
    const title = element("strong");
    title.textContent = entry.readable ? entry.title || "No message" : "Written by another version of Studio";
    const facts = element("small");
    facts.textContent = [entry.started > 0 ? new Date(entry.started).toLocaleString() : "", fileName(entry.case), entry.agent].filter((text) => text !== "").join(" · ");
    words.append(title, facts);
    const actions = element("div", "nw-agent__row");
    if (entry.readable) actions.append(button("Show", "show", () => void showKept(entry)));
    actions.append(button("Delete", "delete", () => void remove(entry.id, "Delete this conversation?", again)));
    item.append(words, actions);
    return item;
  }

  /** `instead` is a page of this conversation that is drawn anew, unless the user has left it. */
  async function showKept(entry: KeptConversation, instead?: HTMLElement): Promise<void> {
    let lines: HistoryLine[];
    try {
      lines = await options.shell.read(entry.id);
    } catch (error) {
      problem(messageOf(error));
      return;
    }
    if (instead !== undefined && !instead.isConnected) return;
    const page = openPage(entry.title || "Conversation", (page) => {
      page.append(paragraph(`${new Date(entry.started).toLocaleString()} · ${entry.case}`));
      const isSame = entry.case === options.current().path;
      let shownLines = 0;
      for (const end of turnEnds(lines)) {
        page.append(...keptItems(lines.slice(shownLines, end), entry.agent, options.labelOf));
        shownLines = end;
        const point = { conversation: entry.id, lines: end };
        if (isSame) page.append(button("New conversation from here", "from-here", () => void showGoOn(point, entry)));
      }
      page.append(...keptItems(lines.slice(shownLines), entry.agent, options.labelOf));
      if (!isSame && shownLines > 0) page.append(paragraph(`To go on from here, open ${fileName(entry.case)} first.`));
    });
    pageOfCase = { path: options.current().path, draw: () => void showKept(entry, page) };
  }

  /** Choose who is told about the earlier conversation. It can be somebody else than before. */
  async function showGoOn(point: HistoryPoint, entry: KeptConversation): Promise<void> {
    const title = "New conversation from here";
    const page = openPage(title, (page) => page.append(paragraph("Looking for agents…")));
    pageOfCase = { path: options.current().path, draw: () => void showKept(entry, page) };
    try {
      const [offered, before] = await Promise.all([options.shell.list(), options.shell.until(point)]);
      // The user has gone on meanwhile.
      if (!page.isConnected) return;
      const earlier = { point, started: entry.started, lines: before.lines };
      const told = earlierBox(earlier, "What the agent can be told");
      page.lastElementChild!.remove();
      page.append(paragraph("The agent that you choose gets your messages and the answers up to this place, and what you allowed and refused. It does not get what the case tools returned."));
      if (before.lines.filter((line) => line.kind === "start").length > 1) {
        page.append(paragraph("This conversation went on from an earlier one. The agent gets that one too, also when you had it with another agent."));
      }
      if (!before.is_whole) page.append(paragraph("An earlier part was deleted, so the agent does not get it."));
      page.append(told, paragraph("A model with little room gets only the newest messages that fit. Studio then says how many."));
      page.append(paragraph("The case stays as it is now. A change that was made after this place is not taken back."));
      if (talk !== null) page.append(paragraph("The conversation that is open now ends."));
      page.append(agentList(offered.agents, (agent) => void goOn(agent, earlier)));
      if (offered.hint !== "") page.append(paragraph(offered.hint));
    } catch (error) {
      if (page.isConnected) page.lastElementChild!.replaceWith(paragraph(messageOf(error)));
    }
  }

  async function goOn(agent: AgentInfo, earlier: Earlier): Promise<void> {
    closePage();
    if (phase === "idle") await start(agent, earlier);
    else problem("The agent is still working. Stop it first, or wait until it has finished.");
  }

  function earlierBox(earlier: Earlier, name: string): HTMLElement {
    const box = element("details", "nw-agent__earlier");
    box.setAttribute("data-agent-earlier", "");
    const title = element("summary");
    title.textContent = name;
    box.append(title, ...keptItems(earlier.lines, "Agent", options.labelOf));
    return box;
  }

  async function remove(id: string | null, question: string, again: () => void): Promise<void> {
    if (!(await options.confirm(question, "Delete"))) return;
    await act(async () => {
      await options.shell.delete(id);
      // The one that was open is closed by this.
      if (talk !== null && (id === null || id === talk.id)) {
        talk = null;
        link = null;
        log.replaceChildren();
        paint();
        await showChoice();
      } else if (talk === null && boundChoice !== null && (id === null || id === boundChoice.conversation)) {
        await showChoice();
      }
    }, again);
  }

  async function act(work: () => Promise<void>, then: () => void): Promise<void> {
    await work().catch((error: unknown) => problem(messageOf(error)));
    then();
  }

  /** A page over the conversation, which goes on behind it. */
  function openPage(title: string, fill: (page: HTMLElement, again: () => void) => void): HTMLElement {
    closePage();
    const page = element("section", "nw-agent__page");
    page.setAttribute("data-agent-page", "");
    page.setAttribute("aria-label", title);
    const heading = element("h2");
    heading.textContent = title;
    const back = button("Back", "back", closePage);
    page.append(back, heading);
    fill(page, () => void showHistory());
    host.append(page);
    back.focus();
    return page;
  }

  function closePage(): void {
    host.querySelector("[data-agent-page]")?.remove();
    pageOfCase = null;
  }

  paint();

  return {
    async open() {
      paint();
      if (talk === null) await showChoice();
    },
    caseChanged() {
      // What the page offers depends on the open case.
      if (pageOfCase !== null && pageOfCase.path !== options.current().path) {
        const { draw } = pageOfCase;
        pageOfCase = null;
        draw();
      }
      if (!isStarting) followCase();
    },
    isWorking: () => locked,
    refresh() {
      if (options.current().dirty !== wasDirty) paint();
    },
    destroy() {
      gone = true;
      window.clearInterval(timer);
      stopListening();
      host.replaceChildren();
    },
  };
}

/** The places after the turns that have a message of the user, also after one that was cut off by a crash. */
function turnEnds(lines: readonly HistoryLine[]): number[] {
  const ends: number[] = [];
  let hasMessage = false;
  lines.forEach((line, place) => {
    if (line.kind === "user") hasMessage = true;
    const isLast = place === lines.length - 1;
    if (!hasMessage || (line.kind !== "end" && !isLast)) return;
    ends.push(place + 1);
    hasMessage = false;
  });
  return ends;
}

/** A kept conversation as it was on screen, as far as it was kept. */
function keptItems(lines: readonly HistoryLine[], agent: string, labelOf: (pointer: string) => string): HTMLElement[] {
  const items: HTMLElement[] = [];
  const tools = new Map<string, string>();
  let inTerminal = false;
  for (const line of lines) {
    const text = (member: string): string => (typeof line[member] === "string" ? (line[member] as string) : "");
    switch (line.kind) {
      case "start":
        if (text("agent") !== "") agent = text("agent");
        if (lines[0] === line && line["from"] !== undefined) items.push(stepItem("This goes on from an earlier conversation."));
        break;
      case "connected":
        agent = text("name");
        inTerminal = true;
        items.push(stepItem(`${agent} is connected.`));
        break;
      case "disconnected":
        items.push(stepItem(`The connection to ${text("name")} is lost.`));
        break;
      case "user": {
        if (line["from"] === "terminal") {
          items.push(stepItem("Asked in the terminal."));
          break;
        }
        const item = messageItem("You", text("text"));
        item.classList.add("nw-agent__own");
        items.push(item);
        break;
      }
      case "agent":
        items.push(messageItem(agent, text("text").trim()));
        break;
      case "problem":
        items.push(stepItem(text("text")));
        break;
      case "card": {
        tools.set(text("id"), text("tool"));
        const words = cardWords(
          { tool: text("tool"), file: text("file"), arguments: record(line["arguments"]), opens: Array.isArray(line["opens"]) ? line["opens"].map(String) : [] },
          "",
          labelOf
        );
        const item = stepItem(`Asked: ${words.title}`);
        if (words.rows.length > 0) item.append(rows(words.rows));
        items.push(item);
        break;
      }
      case "answer":
        items.push(stepItem(line["how"] === "yes" ? "You allowed this." : line["how"] === "no" ? "You refused this." : "This ended without an answer."));
        break;
      case "outcome":
        items.push(stepItem(outcomeText(line["outcome"] as never, tools.get(text("id")) ?? "") ?? ""));
        break;
      case "end": {
        const words = endText(line["end"] as never, inTerminal) ?? "";
        if (words !== "") items.push(stepItem(words));
        break;
      }
    }
  }
  return items;
}

function record(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
}

function rows(values: readonly { name: string; before: string; after: string }[]): HTMLElement {
  const list = element("ul", "nw-agent__changes");
  for (const { name, before, after } of values) {
    const item = element("li");
    const title = element("strong");
    title.textContent = name;
    const words = element("span");
    const now = element("b");
    now.textContent = after;
    if (before !== "") words.append(`${before} → `);
    words.append(now);
    item.append(title, words);
    list.append(item);
  }
  return list;
}

function messageItem(who: string, text: string): HTMLElement {
  const item = element("article", "nw-agent__message");
  const name = element("small");
  name.textContent = who;
  item.append(name, paragraph(text));
  return item;
}

function stepItem(text: string): HTMLElement {
  const item = element("div", "nw-agent__step");
  item.dataset["agentStep"] = text;
  item.append(paragraph(text));
  return item;
}

function paragraph(text: string): HTMLParagraphElement {
  const item = element("p");
  item.textContent = text;
  return item;
}

function button(text: string, action: string, act: () => void, kind = "nw-button--secondary"): HTMLButtonElement {
  const item = element("button", `nw-button ${kind} nw-button--small`);
  item.type = "button";
  item.textContent = text;
  item.setAttribute("data-agent-action", action);
  item.addEventListener("click", act);
  return item;
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, className = ""): HTMLElementTagNameMap[K] {
  const item = document.createElement(tag);
  if (className !== "") item.className = className;
  return item;
}

const count = (value: number): string => value.toLocaleString("en-US");

function seconds(ms: number): string {
  const all = Math.max(0, Math.round(ms / 1000));
  return all < 60 ? `${all} s` : `${Math.floor(all / 60)} min ${all % 60} s`;
}
