/** The sheet of a saved picture: the drawing, its scale of colours to the right, a caption below. */

import type { Frame, Texts } from "./result_saving.ts";

// In pixels of the page, as in the window.
const SCALE_WIDTH = 92;
const BAR_WIDTH = 18;
const TEXT = 13;
const LINE = 1.4;
const GAP = 12;
/** Always the same number, so that all pictures of a series have one size. */
const LINES = 3;

export function sheetOf(
  drawing: CanvasImageSource,
  frame: Frame,
  texts: Texts,
  look: { font: string; background: string; colours: readonly { at: number; rgb: readonly number[] }[] }
): HTMLCanvasElement {
  const { width, height, ratio } = frame;
  const [column, bar, gap, line] = [SCALE_WIDTH, BAR_WIDTH, GAP, TEXT * LINE].map((x) => Math.round(x * ratio)) as [number, number, number, number];
  const sheet = document.createElement("canvas");
  sheet.width = width + column;
  sheet.height = height + LINES * line + 2 * gap;
  const pen = sheet.getContext("2d");
  if (!pen) throw new Error("This window cannot make a picture of this size.");
  pen.fillStyle = look.background;
  pen.fillRect(0, 0, sheet.width, sheet.height);
  pen.drawImage(drawing, 0, 0, width, height);

  const top = gap + line;
  const bottom = height - gap - line;
  const colours = pen.createLinearGradient(0, bottom, 0, top);
  for (const { at, rgb } of look.colours) colours.addColorStop(at, `rgb(${rgb.join(",")})`);
  pen.fillStyle = colours;
  pen.fillRect(width + (column - bar) / 2, top, bar, bottom - top);
  pen.fillStyle = "#fff";
  pen.textBaseline = "middle";
  pen.textAlign = "center";
  let size = TEXT * ratio;
  pen.font = `${size}px ${look.font}`;
  const middle = width + column / 2;
  pen.fillText(texts.high, middle, gap + line / 2 - gap / 4, column - gap / 2);
  pen.fillText(texts.low, middle, height - gap - line / 2 + gap / 4, column - gap / 2);

  pen.textAlign = "left";
  const room = sheet.width - 2 * gap;
  const lines = (): string[] => broken(texts.caption, (text) => pen.measureText(text).width <= room);
  while (lines().length > LINES && size > 1) {
    size *= 0.9;
    pen.font = `${size}px ${look.font}`;
  }
  lines().forEach((text, n) => pen.fillText(text, gap, height + gap + (n + 0.5) * line, room));
  return sheet;
}

/** Lines of whole words. A word that is too long gets a line of its own. */
export function broken(text: string, fits: (line: string) => boolean): string[] {
  const lines: string[] = [];
  for (const word of text.split(" ")) {
    const longer = lines.length > 0 ? `${lines[lines.length - 1]} ${word}` : word;
    if (lines.length > 0 && fits(longer)) lines[lines.length - 1] = longer;
    else lines.push(word);
  }
  return lines;
}

export async function pngOf(sheet: HTMLCanvasElement): Promise<Uint8Array> {
  const blob = await new Promise<Blob | null>((resolve) => sheet.toBlob(resolve, "image/png"));
  // Gives the memory back at once.
  sheet.width = 0;
  if (blob?.type !== "image/png") throw new Error("This window cannot make a picture of this size.");
  return new Uint8Array(await blob.arrayBuffer());
}
