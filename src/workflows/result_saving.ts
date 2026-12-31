/** Saving what the results view shows: one picture, or one for each step. */

import { messageOf } from "../platform/results_folder.ts";
import { createButton, decorateControl } from "../ui/components.ts";

/** Size of the drawing in a saved picture, in pixels. The scale and the caption come on top of it. */
export interface Frame {
  width: number;
  height: number;
  /** Pixels of the picture for one pixel of the page, so that texts grow with the drawing. */
  ratio: number;
}

/** What stands beside and below the drawing. */
export interface Texts {
  high: string;
  low: string;
  caption: string;
}

export interface Range {
  low: number;
  high: number;
}

/** A place that the user has chosen. Only the desktop shell knows the whole path. */
export interface ChosenPlace {
  id: number;
  /** Of the file or folder. */
  name: string;
}

export interface PictureShell {
  /** Ask for a file, or for the folder of a series; null when the user gives up. */
  file(name: string): Promise<ChosenPlace | null>;
  folder(name: string): Promise<ChosenPlace | null>;
  /** Gives the name of the file. `number` counts the pictures of a series. */
  write(place: number, number: number, png: Uint8Array): Promise<string>;
}

export interface SavingOptions {
  shell: PictureShell;
  /** A name for the files. */
  name(isSeries: boolean): string;
  frame(times: number): Frame;
  /** The picture on the screen. */
  png(frame: Frame, isSeries: boolean): Promise<Uint8Array>;
  /** Where the steps are that have the field on the screen. */
  steps(): number[];
  /** The step on the screen, and the colours that the user has fixed. */
  now(): { at: number; colours: Range | null };
  /** Draw a step. Gives the range of its numbers, null when it has none. */
  show(at: number, colours: Range | null): Promise<Range | null>;
  /** Keep the user from changing the view while a series runs. */
  hold(isHeld: boolean): void;
  isClosed(): boolean;
}

export function savingControls(options: SavingOptions) {
  const { shell } = options;
  let isReady = false;
  let isWorking = false;
  let isStopped = false;

  const size = document.createElement("select");
  size.setAttribute("data-result-control", "picture-size");
  size.add(new Option("as in the window", "1"));
  size.add(new Option("twice as large", "2"));
  decorateControl(size);
  const sizeLabel = document.createElement("label");
  sizeLabel.append("Size of the picture", size);
  const one = createButton("Save picture", { size: "small", onClick: () => void work(saveOne) });
  one.setAttribute("data-result-save", "one");
  const all = createButton("Save all steps", { size: "small", onClick: () => void work(saveAll) });
  all.setAttribute("data-result-save", "all");
  const stop = createButton("Stop", { size: "small", onClick: () => (isStopped = true) });
  stop.setAttribute("data-result-save", "stop");
  const row = document.createElement("div");
  row.className = "nw-results__row";
  row.append(sizeLabel, one, all, stop);
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-result-saved", "");
  const hint = document.createElement("p");
  hint.className = "nw-field__hint";
  hint.textContent =
    "\"Save all steps\" uses one range of colours for all pictures: the one that you have set, or else the range over all steps. " +
    "Colours that change from picture to picture mislead.";
  const root = document.createElement("div");
  root.className = "nw-results__saving";
  root.append(row, news, hint);
  update();

  function update(): void {
    one.disabled = all.disabled = size.disabled = isWorking || !isReady;
    all.hidden = hint.hidden = options.steps().length < 2;
    stop.hidden = true;
  }

  async function work(save: () => Promise<string>): Promise<void> {
    isWorking = true;
    update();
    news.textContent = "";
    let text: string;
    try {
      text = await save();
    } catch (error) {
      text = messageOf(error);
    }
    const hadFocus = document.activeElement === stop;
    isWorking = false;
    update();
    news.textContent = text;
    if (hadFocus) all.focus();
  }

  async function saveOne(): Promise<string> {
    // Taken before the dialog, so that it is what the user saw at the click.
    const name = options.name(false);
    const png = await options.png(options.frame(Number(size.value)), false);
    if (options.isClosed()) return "";
    const place = await shell.file(name);
    return place && !options.isClosed() ? `Saved as "${await shell.write(place.id, 1, png)}".` : "";
  }

  async function saveAll(): Promise<string> {
    const steps = options.steps();
    const before = options.now();
    // All pictures get the same size, also when the window changes its size meanwhile.
    const frame = options.frame(Number(size.value));
    const isOver = (): boolean => isStopped || options.isClosed();
    isStopped = false;
    options.hold(true);
    try {
      const place = await shell.folder(options.name(true));
      if (!place || options.isClosed()) return "";
      stop.hidden = false;
      stop.focus();
      let saved = 0;
      let problem = "Stopped.";
      try {
        const colours = before.colours ?? (await rangeOver(steps, isOver));
        for (const at of steps) {
          if (isOver()) break;
          news.textContent = `Saving picture ${saved + 1} of ${steps.length}…`;
          await options.show(at, colours);
          if (isOver()) break;
          const png = await options.png(frame, true);
          if (isOver()) break;
          await shell.write(place.id, saved + 1, png);
          saved += 1;
        }
      } catch (error) {
        problem = messageOf(error);
      }
      // What went wrong while the first step is drawn again is said by the view itself.
      if (!options.isClosed()) await options.show(before.at, before.colours).catch(() => null);
      if (saved === steps.length) return `Saved ${saved} pictures in "${place.name}", all with the same range of colours.`;
      return `${problem} ${saved} of ${steps.length} pictures ${saved === 1 ? "is" : "are"} saved in "${place.name}".`;
    } finally {
      options.hold(false);
    }
  }

  async function rangeOver(steps: number[], isOver: () => boolean): Promise<Range | null> {
    let all: Range | null = null;
    for (const [n, at] of steps.entries()) {
      if (isOver()) break;
      news.textContent = `Finding the range of colours, step ${n + 1} of ${steps.length}…`;
      const range = await options.show(at, null);
      if (range) all = all ? { low: Math.min(all.low, range.low), high: Math.max(all.high, range.high) } : range;
    }
    return all;
  }

  return {
    root,
    /** Whether a picture is on the screen that belongs to the controls. */
    setReady(ready: boolean): void {
      isReady = ready;
      if (!isWorking) update();
    },
  };
}
