/** How an agent in a terminal is connected to Studio, and whether it is. */

import type { AgentLink } from "../platform/agent_client.ts";
import { commandLine, quoted } from "./assistant_section.ts";

/** What the user tells the agent to begin. */
export const FIRST_WORDS = "Work with me in NumerixWeave Studio";

/** The line that adds Studio to each program; the first one is the one that was tried most. */
const PROGRAMS: readonly { name: string; add: string; label: string }[] = [
  { name: "Claude Code", add: "claude mcp add --scope user nw-studio --", label: "" },
  { name: "Codex", add: "codex mcp add nw-studio --", label: "experimental" },
  { name: "Copilot CLI", add: "copilot mcp add nw-studio --", label: "experimental" },
  { name: "Grok", add: "grok mcp add nw-studio --", label: "experimental" },
  { name: "Antigravity", add: "agy mcp add nw-studio --", label: "experimental" },
];

/** `program` is Studio's own, as a terminal starts it. */
export function renderTerminalLink(link: AgentLink, program: string, allow: () => void): HTMLElement {
  const box = document.createElement("section");
  box.className = "nw-agent__link";
  box.setAttribute("data-agent-link", link.state);
  box.setAttribute("aria-label", "Connection to the terminal");
  if (link.state === "connected") {
    box.append(paragraph(`Connected. The program calls itself “${link.name}”.`));
  } else if (link.state === "lost") {
    box.append(
      title(`The connection to ${link.name} is lost`),
      paragraph("Start it again in the terminal, and tell it:"),
      commandLine(FIRST_WORDS),
      fold("Connect another program", programs(program))
    );
  } else {
    const steps = document.createElement("ol");
    steps.append(
      step("Add Studio to your program. You do this once, in a terminal:", programs(program)),
      step("Start the program in a terminal. Start it again if it was open already.", []),
      step("Tell it:", [commandLine(FIRST_WORDS)])
    );
    box.append(title("Waiting for a program in your terminal"), steps);
  }
  if (link.held) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "nw-button nw-button--secondary nw-button--small";
    button.textContent = "Allow requests from the terminal";
    button.setAttribute("data-agent-action", "allow-requests");
    button.addEventListener("click", allow);
    box.append(paragraph("Studio refuses what you ask in the terminal now, because the agent was stopped. Send a message here, or allow it again:"), button);
  }
  return box;
}

function programs(program: string): HTMLElement[] {
  const parts = PROGRAMS.map(({ name, add, label }) => {
    const part = document.createElement("div");
    part.setAttribute("data-agent-program", name);
    const words = document.createElement("strong");
    words.textContent = name;
    part.append(words);
    if (label !== "") part.append(" ", chip(label));
    part.append(commandLine(`${add} ${quoted(program)} --agent-relay`));
    return part;
  });
  return [...parts.slice(0, 1), fold("Codex, Copilot CLI, Grok or Antigravity", parts.slice(1))];
}

/** A word beside a name that says how far something was tried. */
export function chip(text: string): HTMLElement {
  const item = document.createElement("span");
  item.className = "nw-agent__chip";
  item.textContent = text;
  return item;
}

function fold(name: string, parts: readonly HTMLElement[]): HTMLElement {
  const box = document.createElement("details");
  const summary = document.createElement("summary");
  summary.textContent = name;
  box.append(summary, ...parts);
  return box;
}

function step(text: string, parts: readonly HTMLElement[]): HTMLElement {
  const item = document.createElement("li");
  item.append(paragraph(text), ...parts);
  return item;
}

function title(text: string): HTMLElement {
  const item = document.createElement("h3");
  item.textContent = text;
  return item;
}

function paragraph(text: string): HTMLElement {
  const item = document.createElement("p");
  item.textContent = text;
  return item;
}
