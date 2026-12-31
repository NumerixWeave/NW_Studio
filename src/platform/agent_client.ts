/** An agent in the desktop shell: what can be asked of it, and what it tells. */

export interface AgentInfo {
  id: string;
  name: string;
  /** Where the content of the case goes. */
  place: string;
  /** What the user should know before choosing it; "" for nothing. */
  note: string;
  /** How far it was tried; "" for an agent that belongs to the normal use. */
  label: string;
  /** Studio's own program, for an agent that the user starts in a terminal; null for the others. */
  program: string | null;
}

/** Whether a program in a terminal is connected. */
export interface AgentLink {
  state: "waiting" | "connected" | "lost";
  /** What the program calls itself; "" as long as none was connected. */
  name: string;
  /** Requests from the terminal are refused until the user lets them through again. */
  held: boolean;
}

export type AgentEnd =
  | "finished"
  | "no_answer"
  | "failed"
  | "stopped_by_user"
  | "changed_outside"
  | "too_many_refused"
  | "repeated"
  | "limit_reached"
  | "cut_off"
  | "not_certain"
  | "unexpected_tools"
  | "silent"
  | "connection_lost";

export type AgentOutcome = "written" | "written_not_ready" | "not_written" | "not_certain";

/** A call that waits for the user. The shell keeps the call; the window only answers yes or no. */
export interface AgentCard {
  id: string;
  turn: number;
  tool: string;
  arguments: Record<string, unknown>;
  file: string;
  /** What a workflow would change. */
  preview: { title?: string; replaced?: unknown; added?: unknown } | null;
  /** Files and folders that the agent can read after a yes. */
  opens: string[];
  /** The open case that the request is about; null when it is not known. */
  text: string | null;
}

export type AgentNews =
  | { event: "text"; text: string }
  | { event: "context"; used: number; window: number | null }
  /** The agent is at work without words to show. */
  | { event: "thinking" }
  /** Why the agent cannot answer, in the words of Studio. */
  | { event: "problem"; text: string }
  | { event: "ready" }
  | ({ event: "link" } & AgentLink)
  /** A program in the terminal wants to begin. The window locks the case and admits it. */
  | { event: "asked"; id: number }
  | { event: "begun" }
  /** The turn ended before the agent has seen the message. */
  | { event: "not_taken"; text: string }
  | { event: "call"; turn: number; id: number; tool: string; file: string | null }
  | { event: "call_ended"; turn: number; id: number; done: boolean }
  | ({ event: "card" } & AgentCard)
  | { event: "card_closed"; id: string; how: "yes" | "no" | "void" }
  | { event: "outcome"; id: string; outcome: AgentOutcome; files: string[] }
  | { event: "turn_ended"; turn: number; end: AgentEnd };

export interface KeptConversation {
  id: string;
  /** Milliseconds since 1970. */
  started: number;
  case: string;
  agent: string;
  title: string;
  readable: boolean;
}

/** One line of a kept conversation; the kind says which other members it has. */
export type HistoryLine = Record<string, unknown> & { kind: string; at?: number };

/** A point in a kept conversation: after that many of its lines. */
export interface HistoryPoint {
  conversation: string;
  lines: number;
}

/** Commands of the desktop shell. */
export interface AgentShell {
  /** What can be chosen now, and what the user can do to have more; "" for nothing. */
  list(): Promise<{ agents: AgentInfo[]; hint: string }>;
  /** Begin a conversation about a saved case, in place of the one before. The notice is for the user; "" for none. */
  start(casePath: string, agent: string, from?: HistoryPoint): Promise<{ id: string; notice: string }>;
  /** `shown` is the text of the case on screen. Nothing is sent when the file has another one. */
  send(text: string, shown: string | null): Promise<void>;
  answer(card: string, yes: boolean): Promise<boolean>;
  stop(): Promise<void>;
  close(): Promise<void>;
  /** The case is locked for what was asked in the terminal, or why not. False when that is over. */
  admit(id: number, admission: "unsaved" | "busy"): Promise<boolean>;
  /** `shown` is the text of the case on screen. Nothing begins when the file has another one. */
  admit(id: number, admission: "yes", shown: string | null): Promise<boolean>;
  /** End what was asked in the terminal, because the user writes a message now. */
  takeOver(): Promise<void>;
  /** Let requests from the terminal through again. */
  letGoOn(): Promise<void>;
  /** The case as it was before the latest message. */
  textBefore(): Promise<string>;
  history(): Promise<{ keep: boolean; conversations: KeptConversation[] }>;
  read(id: string): Promise<HistoryLine[]>;
  /** All that an agent would be told from this place on, also of the conversations before. */
  until(from: HistoryPoint): Promise<{ lines: HistoryLine[]; is_whole: boolean }>;
  /** One conversation, or all of them without an id. */
  delete(id: string | null): Promise<void>;
  keep(keep: boolean): Promise<void>;
  listen(hear: (conversation: string, news: AgentNews) => void): Promise<() => void>;
}
