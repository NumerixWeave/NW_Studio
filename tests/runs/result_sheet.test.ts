import { afterEach, describe, expect, it, vi } from "vitest";
import { broken, pngOf, sheetOf } from "../../src/workflows/result_sheet.ts";

const LOOK = { font: "serif", background: "#000", colours: [{ at: 0, rgb: [1, 2, 3] }, { at: 1, rgb: [4, 5, 6] }] };

/** jsdom cannot draw, so the calls are kept. A letter is half as wide as high. */
function fakePen() {
  const texts: { text: string; x: number; y: number; font: string }[] = [];
  const stops: [number, string][] = [];
  const pen = {
    font: "",
    fillRect: vi.fn(),
    drawImage: vi.fn(),
    createLinearGradient: vi.fn((..._ends: number[]) => ({ addColorStop: (at: number, colour: string) => void stops.push([at, colour]) })),
    measureText: (text: string) => ({ width: text.length * parseFloat(pen.font) * 0.5 }),
    fillText: (text: string, x: number, y: number) => void texts.push({ text, x, y, font: pen.font }),
  };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(pen as unknown as null);
  return { pen, texts, stops };
}

afterEach(() => vi.restoreAllMocks());

describe("the sheet of a saved picture", () => {
  it("has the drawing, the scale with both ends beside it, and the caption below", () => {
    const { pen, texts, stops } = fakePen();
    const drawing = document.createElement("canvas");
    const sheet = sheetOf(drawing, { width: 400, height: 300, ratio: 1 }, { high: "4 mm", low: "1 mm", caption: "Stress, step 5." }, LOOK);
    expect(pen.drawImage).toHaveBeenCalledWith(drawing, 0, 0, 400, 300);
    expect(sheet.width).toBeGreaterThan(400);
    const [high, low, caption] = texts;
    expect([high!.text, low!.text, caption!.text]).toEqual(["4 mm", "1 mm", "Stress, step 5."]);
    expect(high!.x).toBeGreaterThan(400);
    expect(high!.y).toBeLessThan(low!.y);
    expect(caption!.y).toBeGreaterThan(300);
    // The lowest colour is at the bottom, as in the window.
    const [, from, , to] = pen.createLinearGradient.mock.lastCall!;
    expect(from).toBeGreaterThan(to!);
    expect(stops).toEqual([[0, "rgb(1,2,3)"], [1, "rgb(4,5,6)"]]);
  });

  it("has the same size with a long caption, which stays whole and inside", () => {
    const { texts } = fakePen();
    const frame = { width: 300, height: 200, ratio: 1 };
    const short = sheetOf(document.createElement("canvas"), frame, { high: "", low: "", caption: "a" }, LOOK);
    texts.length = 0;
    const caption = "some words of a caption ".repeat(20).trim();
    const long = sheetOf(document.createElement("canvas"), frame, { high: "", low: "", caption }, LOOK);
    expect([long.width, long.height]).toEqual([short.width, short.height]);
    const lines = texts.slice(2);
    expect(lines.map(({ text }) => text).join(" ")).toBe(caption);
    expect(lines.length).toBeLessThanOrEqual(3);
    for (const { text, y, font } of lines) {
      expect(text.length * parseFloat(font) * 0.5).toBeLessThan(long.width);
      expect(y).toBeLessThan(long.height);
    }
  });

  it("grows as a whole", () => {
    fakePen();
    const texts = { high: "", low: "", caption: "a" };
    const one = sheetOf(document.createElement("canvas"), { width: 400, height: 300, ratio: 1 }, texts, LOOK);
    const two = sheetOf(document.createElement("canvas"), { width: 800, height: 600, ratio: 2 }, texts, LOOK);
    expect(two.width).toBe(2 * one.width);
    expect(Math.abs(two.height - 2 * one.height)).toBeLessThan(4);
  });

  it("breaks only between words", () => {
    expect(broken("aa bb cccccc d", (line) => line.length <= 5)).toEqual(["aa bb", "cccccc", "d"]);
  });

  it("says when the window cannot make the file", async () => {
    const sheet = document.createElement("canvas");
    sheet.toBlob = (done) => done(null);
    await expect(pngOf(sheet)).rejects.toThrow("of this size");
  });
});
