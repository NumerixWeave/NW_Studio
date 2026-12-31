import { describe, expect, it, vi } from "vitest";
import { lineChart, pathOf, ticks, type ChartCurve } from "../../src/ui/line_chart.ts";

const curve = (name: string, slot: number, numbers: (number | null)[]): ChartCurve => ({
  name,
  slot,
  points: numbers.map((y, n) => ({ x: n / 10, y, key: 5 * n })),
});

describe("a chart of curves", () => {
  it("has round numbers at its axes", () => {
    expect(ticks(0, 10)).toEqual([0, 2, 4, 6, 8, 10]);
    expect(ticks(-0.3, 0.32).map((x) => Number(x.toPrecision(6)))).toEqual([-0.2, 0, 0.2]);
    expect(ticks(1.2e9, 1.9e9)).toEqual([1.2e9, 1.4e9, 1.6e9, 1.8e9]);
    expect(ticks(3, 3)).toEqual([3]);
  });

  it("leaves a gap where a number is missing, and still shows a point alone", () => {
    const same = (x: number): number => x;
    const { points } = curve("a", 0, [1, 2, null, 4, null]);
    expect(pathOf(points, (x) => 10 * x, same)).toBe("M0 1L1 2M3 4h0.01");
  });

  it("goes to a step by click and by key, and says the values there", () => {
    const onChoose = vi.fn();
    const chart = lineChart({ title: "t", across: "time", up: "MPa", keyName: "step", chosen: 5, onChoose, curves: [curve("mean", 0, [1, 2, null, 4]), curve("most", 3, [10, 20, 30, 40])] });
    const plot = chart.root.querySelector("svg")!;
    expect(plot.getAttribute("role")).toBe("slider");
    expect(plot.getAttribute("aria-valuetext")).toBe("step 5, time 0.1: mean 2; most 20");
    expect([...chart.root.querySelectorAll("li")].map((item) => item.textContent)).toEqual(["mean", "most"]);
    expect(chart.root.querySelectorAll(".nw-chart__curve--4")).toHaveLength(2);
    plot.getBoundingClientRect = () => ({ left: 0, top: 0, width: 720, height: 300 }) as DOMRect;
    // The plot goes from 76 to 704, so the third of four points is at 495.
    plot.dispatchEvent(new MouseEvent("click", { clientX: 480, clientY: 5 }));
    expect(onChoose).toHaveBeenLastCalledWith(10);
    plot.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight" }));
    expect(onChoose).toHaveBeenLastCalledWith(10);
    expect(chart.root.querySelector(".nw-chart__readout")!.textContent).toContain("mean no number; most 30");
    plot.dispatchEvent(new KeyboardEvent("keydown", { key: "End" }));
    expect(onChoose).toHaveBeenLastCalledWith(15);
    chart.choose(0);
    expect(plot.getAttribute("aria-valuenow")).toBe("0");
    expect(chart.root.querySelectorAll("circle")).toHaveLength(2);
  });

  it("finds the nearest point of a curve that turns back", () => {
    const onChoose = vi.fn();
    const points = [[0, 0], [1, 1], [0, 2]].map(([x, y], n) => ({ x: x!, y: y!, key: n }));
    const chart = lineChart({ title: "t", across: "u", up: "N", keyName: "step", isFree: true, chosen: null, onChoose, curves: [{ name: "f", slot: 0, points }] });
    const plot = chart.root.querySelector("svg")!;
    plot.getBoundingClientRect = () => ({ left: 0, top: 0, width: 720, height: 300 }) as DOMRect;
    plot.dispatchEvent(new MouseEvent("click", { clientX: 80, clientY: 14 }));
    expect(onChoose).toHaveBeenLastCalledWith(2);
    plot.dispatchEvent(new MouseEvent("click", { clientX: 80, clientY: 250 }));
    expect(onChoose).toHaveBeenLastCalledWith(0);
  });

  it("without steps is a picture, and without numbers says so", () => {
    const none = { title: "t", across: "time", up: "N", keyName: "step", chosen: null, onChoose: vi.fn() };
    const measured = lineChart({ ...none, curves: [{ name: "m", slot: 0, points: [{ x: 0, y: 1, key: null }, { x: 1, y: 1, key: null }] }] });
    expect(measured.root.querySelector("svg")!.getAttribute("role")).toBe("img");
    expect(lineChart({ ...none, curves: [curve("a", 0, [null])] }).root.textContent).toContain("no numbers to draw");
  });
});
