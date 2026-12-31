/** Sentences of the agent panel, for a running conversation and for a kept one. */

import type { AgentCard, AgentEnd, AgentOutcome } from "../platform/agent_client.ts";
import { documentChanges, type DocumentChange } from "../platform/document_changes.ts";
import { applyJsonPatch, jsonEqual, type JsonPatchOp } from "../platform/document_store.ts";
import { changeTexts, wholeText } from "../platform/value_summary.ts";

export const fileName = (path: string): string => path.split(/[\\/]/).pop() || path;

/** What a call without a card did. */
export function callText(tool: string, file: string | null): string {
  const name = fileName(file ?? "");
  switch (tool) {
    case "apps_list": return "Looked at the installed applications";
    case "app_describe": return "Looked up fields and options";
    case "case_check": return `Checked ${name}`;
    case "resource_inspect": return `Read ${name}`;
    case "result_summarize": return `Read the results in ${name}`;
    case "case_workflow": return "Looked at a ready setup";
    default: return "";
  }
}

/** `inTerminal` is for an agent that the user has started there. */
export function endText(end: AgentEnd, inTerminal = false): string {
  switch (end) {
    case "finished": return "";
    // The problem was told before.
    case "failed": return "";
    case "stopped_by_user": return "You stopped the agent.";
    case "no_answer": return "The agent ended without an answer. Send the message again, or ask in another way.";
    case "changed_outside": return `The case was changed, but not by something you allowed here, so Studio stopped the agent. Look at the case before you go on.${inTerminal ? " The program in the terminal may have changed it with its own tools." : ""}`;
    case "too_many_refused": return "Studio stopped the agent after three requests that were refused. Tell it what you want instead.";
    case "repeated": return "Studio stopped the agent because it asked for the same thing three times.";
    case "limit_reached": return "Studio stopped the agent because it used all the calls allowed for one message. Send another message to let it go on.";
    case "cut_off": return "The answer was cut off, because the model has no room left or wrote too much. A new conversation gives it room again.";
    case "not_certain": return "It is not certain what was written to the case. Look at the case before you go on.";
    case "unexpected_tools": return "Studio stopped the agent because it has tools that Studio does not know.";
    case "silent": return "Nothing came from the agent for a while, so you can edit the case again. What you had not allowed was not done.";
    case "connection_lost": return "The connection to the program in the terminal was lost. What you had not allowed was not done.";
  }
}

export function outcomeText(outcome: AgentOutcome, tool: string, files: readonly string[] = []): string {
  const done = tool === "case_new" ? "The new case was written" : tool === "case_freeze" ? "The case was frozen" : "The case was changed";
  const beside = files.length > 0 ? ` Also made: ${files.map(fileName).join(", ")}.` : "";
  switch (outcome) {
    case "written": return `${done}, with your permission.${beside}`;
    case "written_not_ready": return `${done}, with your permission. It cannot run yet.${beside}`;
    case "not_written": return "Nothing was written.";
    case "not_certain": return "It is not certain what was written.";
  }
}

export interface CardWords {
  title: string;
  rows: { name: string; before: string; after: string }[];
  notes: string[];
  warning: string;
}

/** Longer values are cut, and the card says so. */
const MAX_VALUE = 600;
const MAX_ROWS = 200;

/**
 * What a request would do. `authored` is the case as it is in the file; without it, as for a kept
 * conversation, the steps are shown as they were asked for. So they are when the request is about
 * another text of the case than `authored`: a comparison with that would be wrong.
 */
export function cardWords(
  card: Pick<AgentCard, "tool" | "arguments" | "file" | "opens"> & Partial<AgentCard>,
  place: string,
  labelOf: (pointer: string) => string,
  authored?: unknown,
  isShown = true
): CardWords {
  const name = fileName(card.file);
  const words: CardWords = { title: "", rows: [], notes: [], warning: "" };
  const show = (changes: DocumentChange[]): void => {
    for (const change of changes.flatMap(singleValues)) {
      if (words.rows.length === MAX_ROWS) {
        words.warning = `This changes more than ${MAX_ROWS} settings, and not all of them are shown here.`;
        return;
      }
      const [before, after] = [wholeText(change.before), wholeText(change.after)];
      const isLong = Math.max(before.length, after.length) > MAX_VALUE;
      if (isLong) words.warning = "Some values are too long for this list and are shown in part.";
      const texts = isLong ? changeTexts(change.before, change.after) : [before, after];
      words.rows.push({ name: labelOf(change.pointer), before: texts[0]!, after: texts[1]! });
    }
  };
  switch (card.tool) {
    case "case_patch": {
      words.title = `Change ${name}?`;
      const steps = list(card.arguments["patch"]);
      const after = authored === undefined || !isShown ? undefined : patched(authored, steps);
      if (after !== undefined) {
        // The whole patch at once: a later step can be about what an earlier one has moved.
        show(documentChanges(authored, after));
        if (words.rows.length === 0) words.notes.push("No setting gets another value.");
        break;
      }
      if (!isShown) words.warning = "The case in the file is not as you see it in Studio. These are the steps as the agent wrote them.";
      else if (authored !== undefined) words.warning = "Studio cannot work out what this does to your case. These are the steps as the agent wrote them.";
      for (const step of steps) {
        if (step["op"] === "test") continue;
        const pointer = String(step["path"] ?? "");
        const after = step["op"] === "remove" ? "removed" : wholeText(step["value"]).slice(0, MAX_VALUE);
        words.rows.push({ name: labelOf(pointer.replace(/\/-$/, "")), before: "", after });
      }
      break;
    }
    case "case_workflow": {
      words.title = `Apply ${card.preview?.title ? `“${card.preview.title}”` : "a ready setup"} to ${name}?`;
      show([
        ...list(card.preview?.replaced).map((step) => ({ pointer: String(step["path"] ?? ""), before: step["from"], after: step["to"] })),
        ...list(card.preview?.added).map((step) => ({ pointer: String(step["path"] ?? ""), before: undefined, after: step["value"] })),
      ]);
      break;
    }
    case "allow_experimental_options":
      words.title = `Allow experimental options in ${name}?`;
      words.warning = "Experimental options are not covered by the release tests. They may give wrong results, and they may change or disappear.";
      break;
    case "case_new":
      words.title = `Make a new case, ${name}?`;
      words.notes.push(`It is written to ${card.file}. Input files, such as a mesh, can be written beside it.`);
      break;
    case "case_freeze":
      words.title = `Freeze ${name}?`;
      words.notes.push("This keeps a copy of the case as it is now, for a run that can be repeated. It starts no run.");
      break;
    case "result_summarize":
      words.title = "Let the agent read these results?";
      break;
    default:
      words.title = "Let the agent read this file?";
  }
  if (card.opens.length > 0) {
    words.notes.push(`The agent can then read: ${card.opens.join(", ")}. A mesh or a case can name further files, which are read with it.`);
    if (place !== "") words.notes.push(place);
  }
  return words;
}

function patched(authored: unknown, steps: Record<string, unknown>[]): unknown {
  try {
    return applyJsonPatch(authored, steps as unknown as JsonPatchOp[]);
  } catch {
    return undefined;
  }
}

/** One change for each value of a block, because the name of a block does not say what is in it. */
function singleValues(change: DocumentChange): DocumentChange[] {
  const { pointer, before, after } = change;
  const parts = [before, after].map(membersOf);
  if (parts.every((part) => part === null)) return [change];
  // A block in place of a plain value: both sides have to be seen.
  const plain = [before, after].filter((value, side) => parts[side] === null && value !== undefined && value !== null);
  const rest = [...new Set(parts.flatMap((part) => Object.keys(part ?? {})))].flatMap((key) =>
    singleValues({ pointer: `${pointer}/${key.replace(/~/g, "~0").replace(/\//g, "~1")}`, before: parts[0]?.[key], after: parts[1]?.[key] })
  );
  const changed = rest.filter((item) => !jsonEqual(item.before ?? null, item.after ?? null));
  return plain.length > 0 ? [{ pointer, before: parts[0] ? "a block" : before, after: parts[1] ? "a block" : after }, ...changed] : changed;
}

/** The members of a block or of a list with blocks in it; null for a plain value. */
function membersOf(value: unknown): Record<string, unknown> | null {
  if (value === null || typeof value !== "object") return null;
  if (Array.isArray(value) && !value.some((item) => item !== null && typeof item === "object" && !Array.isArray(item))) return null;
  const members = { ...(value as Record<string, unknown>) };
  return Object.keys(members).length > 0 ? members : null;
}

function list(value: unknown): Record<string, unknown>[] {
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is Record<string, unknown> => item !== null && typeof item === "object");
}
