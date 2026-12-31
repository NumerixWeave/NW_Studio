/**
 * Short form of a page: fields that matter stay in view, the others wait in a closed
 * "More options" section. The complete editor does not use it.
 */

/** One choice of a list that the provider supplies beside its schema. */
export interface FieldChoice {
  label: string;
  value: unknown;
  available?: boolean;
  experimental?: boolean;
}

export type Placement = "main" | "more";

export interface CompactView {
  /** Fields the provider calls essential stay in view, also without a value. */
  isEssential(pointer: string): boolean;
  /** Name the provider gives a field on this page; undefined leaves the name to the schema. */
  labelOf(pointer: string): string | undefined;
  /** Choices the provider lists for a field; undefined leaves them to the schema. */
  choicesOf(pointer: string): readonly FieldChoice[] | undefined;
  /**
   * Where each field was first shown. A field keeps its place while the page is open, so that
   * it does not jump away when the user fills it in or clears it.
   */
  placements: Map<string, Placement>;
  /** Sections the user has open, by key. */
  open: Set<string>;
}

export function createCompactView(
  rules: Partial<Pick<CompactView, "isEssential" | "labelOf" | "choicesOf">> = {}
): CompactView {
  return {
    isEssential: () => false,
    labelOf: () => undefined,
    choicesOf: () => undefined,
    ...rules,
    placements: new Map(),
    open: new Set(),
  };
}

/** Items move up when one is removed, so what was remembered for their positions no longer fits. */
export function forgetList(view: CompactView | undefined, pointer: string): void {
  if (!view) return;
  const below = (key: string): boolean => {
    const at = key.slice(key.indexOf("/"));
    return key.includes("/") && (at.startsWith(`${pointer}/`) || at.startsWith(`${pointer}:`));
  };
  for (const key of [...view.placements.keys()]) if (!key.startsWith("field:") && below(key)) view.placements.delete(key);
  for (const key of [...view.open]) if (below(key)) view.open.delete(key);
}

export function placeField(view: CompactView, key: string, matters: () => boolean): Placement {
  const known = view.placements.get(key);
  if (known) return known;
  const placement = matters() ? "main" : "more";
  view.placements.set(key, placement);
  return placement;
}

export interface MoreSection {
  root: HTMLDetailsElement;
  body: HTMLElement;
  /** Write the title once the fields are in; a section with an error opens itself. */
  finish(count: number, problems: number): void;
}

export function createMoreSection(view: CompactView, key: string): MoreSection {
  const root = document.createElement("details");
  root.className = "nw-more";
  root.setAttribute("data-more-options", key);
  const summary = document.createElement("summary");
  const body = document.createElement("div");
  body.className = "nw-more__body";
  root.append(summary, body);
  root.open = view.open.has(key);
  root.addEventListener("toggle", () => {
    if (!root.isConnected) return;
    if (root.open) view.open.add(key);
    else view.open.delete(key);
  });
  return {
    root,
    body,
    finish(count, problems) {
      summary.textContent = `More options (${count})`;
      if (problems === 0) return;
      summary.textContent += problems === 1 ? " · 1 needs attention" : ` · ${problems} need attention`;
      root.setAttribute("data-has-problems", "");
      root.open = true;
    },
  };
}
