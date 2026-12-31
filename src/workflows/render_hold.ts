/**
 * Holds back redraws while the user is typing or clicking.
 *
 * A redraw replaces the control in use. The browser does not report unfinished text such as
 * "0." or "1e", so a new control cannot take it over, and a click whose target disappears
 * between press and release never happens.
 */

const TEXT_INPUTS = new Set(["text", "number", "search", "email", "url", "tel", "password"]);

export interface RenderHold {
  /** The user is typing or clicking. */
  held(): boolean;
  /** Draw now, or as soon as the user has left the control. */
  request(): void;
  /** A draw has happened, so nothing is waiting any more. */
  drawn(): void;
  destroy(): void;
}

export function createRenderHold(host: HTMLElement, draw: () => void): RenderHold {
  let typingIn: Element | null = null;
  let pointerDown = false;
  let waiting = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const stop = new AbortController();
  const signal = stop.signal;

  function held(): boolean {
    return pointerDown || (typingIn !== null && typingIn === document.activeElement && host.contains(typingIn));
  }

  /** After the current event, when the focus has arrived and the click has been delivered. */
  function release(): void {
    if (!waiting || timer !== null) return;
    timer = setTimeout(() => {
      timer = null;
      if (waiting && !held()) draw();
    }, 0);
  }

  host.addEventListener("input", (event) => {
    if (isTextControl(event.target)) typingIn = event.target;
  }, { signal });
  host.addEventListener("change", (event) => {
    if (event.target === typingIn) typingIn = null;
    release();
  }, { signal });
  host.addEventListener("focusout", () => {
    typingIn = null;
    release();
  }, { signal });
  host.addEventListener("pointerdown", () => {
    pointerDown = true;
  }, { signal, capture: true });
  for (const type of ["pointerup", "pointercancel"]) {
    document.addEventListener(type, () => {
      pointerDown = false;
      release();
    }, { signal, capture: true });
  }

  return {
    held,
    request() {
      waiting = true;
      if (!held() && timer === null) draw();
    },
    drawn() {
      waiting = false;
    },
    destroy() {
      stop.abort();
      if (timer !== null) clearTimeout(timer);
    },
  };
}

function isTextControl(target: EventTarget | null): target is HTMLInputElement | HTMLTextAreaElement {
  if (target instanceof HTMLTextAreaElement) return true;
  return target instanceof HTMLInputElement && TEXT_INPUTS.has(target.type);
}
