/**
 * Checkpoint of ephemeral DOM state (focus and caret, disclosure state,
 * scroll) kept across the center pane's controlled rerenders.
 */

interface FocusCheckpoint {
  attribute: "data-path" | "data-knob-input" | "data-expert-search" | "id";
  value: string;
  /** Text as typed, for example "1.0" or unfinished JSON, which the document does not give back. */
  text: string | null;
  selectionStart: number | null;
  selectionEnd: number | null;
  selectionDirection: "forward" | "backward" | "none" | null;
}

interface ElementCheckpoint {
  route: number[];
  tagName: string;
}

interface DisclosureCheckpoint extends ElementCheckpoint {
  open: boolean;
}

interface ScrollCheckpoint extends ElementCheckpoint {
  top: number;
  left: number;
}

export interface InteractionCheckpoint {
  focus: FocusCheckpoint | null;
  disclosures: DisclosureCheckpoint[];
  scroll: ScrollCheckpoint[];
}

const FOCUS_ATTRIBUTES = [
  "data-path",
  "data-knob-input",
  "data-expert-search",
  "id",
] as const;

/** Capture only ephemeral DOM interaction state; configuration values stay in formState. */
export function captureInteractionState(root: HTMLElement): InteractionCheckpoint {
  const active = document.activeElement;
  const focus = active instanceof HTMLElement && root.contains(active)
    ? focusCheckpoint(active)
    : null;

  const disclosures = Array.from(root.querySelectorAll<HTMLDetailsElement>("details"))
    .map((details) => elementCheckpoint(root, details, { open: details.open }))
    .filter((item): item is DisclosureCheckpoint => item !== null);

  const scroll = [root, ...root.querySelectorAll<HTMLElement>("*")]
    .filter((element) => element.scrollTop !== 0 || element.scrollLeft !== 0)
    .map((element) =>
      elementCheckpoint(root, element, {
        top: element.scrollTop,
        left: element.scrollLeft,
      })
    )
    .filter((item): item is ScrollCheckpoint => item !== null);

  return { focus, disclosures, scroll };
}

/** Restore a checkpoint onto a freshly rendered instance of the same surface. */
export function restoreInteractionState(
  root: HTMLElement,
  checkpoint: InteractionCheckpoint | undefined
): void {
  if (checkpoint === undefined) return;

  for (const disclosure of checkpoint.disclosures) {
    const element = resolveRoute(root, disclosure);
    // A section that an error has opened stays open.
    if (element instanceof HTMLDetailsElement && !element.hasAttribute("data-has-problems")) {
      element.open = disclosure.open;
    }
  }

  if (checkpoint.focus !== null) {
    const control = findByAttribute(
      root,
      checkpoint.focus.attribute,
      checkpoint.focus.value
    );
    if (control !== null) {
      control.focus({ preventScroll: true });
      restoreText(control, checkpoint.focus.text);
      restoreSelection(control, checkpoint.focus);
    }
  }

  // Focusing may scroll an ancestor in older webviews; apply scroll last.
  for (const scroll of checkpoint.scroll) {
    const element = resolveRoute(root, scroll);
    if (element !== null) {
      element.scrollTop = scroll.top;
      element.scrollLeft = scroll.left;
    }
  }
}

function focusCheckpoint(element: HTMLElement): FocusCheckpoint | null {
  for (const attribute of FOCUS_ATTRIBUTES) {
    const value = element.getAttribute(attribute);
    if (value === null || value === "") continue;
    const selection = selectionOf(element);
    return { attribute, value, text: typedText(element), ...selection };
  }
  return null;
}

function selectionOf(element: HTMLElement): Pick<
  FocusCheckpoint,
  "selectionStart" | "selectionEnd" | "selectionDirection"
> {
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement)) {
    return { selectionStart: null, selectionEnd: null, selectionDirection: null };
  }
  try {
    return {
      selectionStart: element.selectionStart,
      selectionEnd: element.selectionEnd,
      selectionDirection: element.selectionDirection,
    };
  } catch {
    return { selectionStart: null, selectionEnd: null, selectionDirection: null };
  }
}

function typedText(element: HTMLElement): string | null {
  if (element instanceof HTMLTextAreaElement) return element.value;
  return element instanceof HTMLInputElement && element.type === "number" ? element.value : null;
}

function restoreText(element: HTMLElement, text: string | null): void {
  if (text === null) return;
  if (element instanceof HTMLTextAreaElement) {
    element.value = text;
    return;
  }
  if (!(element instanceof HTMLInputElement) || text === "" || Number(element.value) !== Number(text)) return;
  // Assigning the text also moves the caret to the end, where a number is being typed.
  element.value = "";
  element.value = text;
}

function restoreSelection(element: HTMLElement, checkpoint: FocusCheckpoint): void {
  if (
    checkpoint.selectionStart === null ||
    checkpoint.selectionEnd === null ||
    !(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement)
  ) {
    return;
  }
  try {
    element.setSelectionRange(
      checkpoint.selectionStart,
      checkpoint.selectionEnd,
      checkpoint.selectionDirection ?? undefined
    );
  } catch {
    // Number inputs and a few embedded-webview control types do not expose a caret.
  }
}

function findByAttribute(
  root: HTMLElement,
  attribute: FocusCheckpoint["attribute"],
  value: string
): HTMLElement | null {
  return (
    Array.from(root.querySelectorAll<HTMLElement>(`[${attribute}]`)).find(
      (element) => element.getAttribute(attribute) === value
    ) ?? null
  );
}

function elementCheckpoint<T extends object>(
  root: HTMLElement,
  element: HTMLElement,
  data: T
): (ElementCheckpoint & T) | null {
  const route = routeFromRoot(root, element);
  return route === null ? null : { route, tagName: element.tagName, ...data };
}

function routeFromRoot(root: HTMLElement, element: HTMLElement): number[] | null {
  if (element === root) return [];
  const route: number[] = [];
  let current: HTMLElement | null = element;
  while (current !== null && current !== root) {
    const parent: HTMLElement | null = current.parentElement;
    if (parent === null) return null;
    const index = Array.from(parent.children).indexOf(current);
    if (index < 0) return null;
    route.unshift(index);
    current = parent;
  }
  return current === root ? route : null;
}

function resolveRoute(
  root: HTMLElement,
  checkpoint: ElementCheckpoint
): HTMLElement | null {
  let current: HTMLElement = root;
  for (const index of checkpoint.route) {
    const child = current.children.item(index);
    if (!(child instanceof HTMLElement)) return null;
    current = child;
  }
  return current.tagName === checkpoint.tagName ? current : null;
}
