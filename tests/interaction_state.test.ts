import { afterEach, describe, expect, it } from "vitest";

import {
  captureInteractionState,
  restoreInteractionState,
} from "../src/workflows/interaction_state.ts";

afterEach(() => {
  document.body.replaceChildren();
});

function surface(): {
  root: HTMLElement;
  details: HTMLDetailsElement;
  input: HTMLInputElement;
  scroller: HTMLElement;
} {
  const root = document.createElement("main");
  const details = document.createElement("details");
  const summary = document.createElement("summary");
  summary.textContent = "Advanced";
  const scroller = document.createElement("div");
  const input = document.createElement("input");
  input.type = "text";
  input.value = "phase-seven";
  input.setAttribute("data-knob-input", "output.directory");
  scroller.appendChild(input);
  details.append(summary, scroller);
  root.appendChild(details);
  document.body.appendChild(root);
  return { root, details, input, scroller };
}

describe("workflow interaction checkpoints", () => {
  it("restores disclosure, focus, caret, and scroll on a rerendered surface", () => {
    const first = surface();
    first.details.open = true;
    first.input.focus();
    first.input.setSelectionRange(2, 7, "forward");
    first.root.scrollTop = 31;
    first.scroller.scrollLeft = 12;
    const checkpoint = captureInteractionState(first.root);

    const replacement = surface();
    first.root.replaceWith(replacement.root);
    restoreInteractionState(replacement.root, checkpoint);

    expect(replacement.details.open).toBe(true);
    expect(document.activeElement).toBe(replacement.input);
    expect(replacement.input.selectionStart).toBe(2);
    expect(replacement.input.selectionEnd).toBe(7);
    expect(replacement.root.scrollTop).toBe(31);
    expect(replacement.scroller.scrollLeft).toBe(12);
  });

  it("ignores checkpoints whose DOM route no longer resolves to the same element type", () => {
    const first = surface();
    first.details.open = true;
    const checkpoint = captureInteractionState(first.root);
    first.root.replaceChildren(document.createElement("p"));
    expect(() => restoreInteractionState(first.root, checkpoint)).not.toThrow();
  });
});
