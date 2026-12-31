/** The deformed shape in the picture of results: what the user chooses, and where the corners of faces are then. */

import type { Displacement, Shift, Surface } from "../platform/run_results.ts";
import { createButton, labelledInput, labelledSelect } from "../ui/components.ts";

type Point = [number, number, number];

export interface Shape {
  field: string;
  /** 1 for the true size. */
  factor: number;
}

/** The part of its size by which the part moves with the suggested factor. */
const SEEN = 0.1;
/** A larger one would show rounding of the coordinates. */
const MOST_SUGGESTED = 1e6;
const MOST = 1e9;

export interface ShapeOptions {
  displacements: readonly Displacement[];
  lengthUnit: string | null;
  /** Another field, or the outline, has to be read. */
  read(): void;
  /** What has been read is enough. */
  paint(): void;
}

export function shapeControls(options: ShapeOptions) {
  const { displacements, lengthUnit } = options;
  const named = displacements.filter((one) => one.is_named);
  const offered = named.length > 0 ? named : displacements;
  let factor: number | null = null;
  let suggested: number | null = null;

  const way = labelledSelect("Shape", "shape", [["", "not deformed"], ["true", "deformed, true size"], ["times", "deformed, times a factor"]]);
  const field = labelledSelect("Displacement", "shape-field", [["", "not said"], ...offered.map(({ name }) => [name, name] as const)]);
  if (named.length === 1) field.control.value = named[0]!.name;
  const times = labelledInput("Factor", "shape-factor", "number");
  times.control.min = "0";
  times.control.step = "any";
  const suggest = createButton("", { size: "small", variant: "quiet", onClick: () => setFactor(suggested!) });
  suggest.setAttribute("data-result-suggest", "");
  const outline = document.createElement("input");
  outline.type = "checkbox";
  outline.setAttribute("data-result-control", "shape-outline");
  const outlineLabel = document.createElement("label");
  outlineLabel.className = "nw-results__check";
  outlineLabel.append(outline, "Outline of the part before");
  const row = document.createElement("div");
  row.className = "nw-results__row";
  row.append(way.label, field.label, times.label, suggest, outlineLabel);
  const hint = document.createElement("p");
  hint.className = "nw-field__hint";
  hint.setAttribute("data-result-shape-hint", "");
  const root = document.createElement("div");
  root.className = "nw-results__saving";
  root.hidden = offered.length === 0;
  root.append(row, hint);

  way.control.addEventListener("change", () => {
    update();
    // Without a deformation there is nothing to read.
    if (chosen()) options.read();
    else options.paint();
  });
  field.control.addEventListener("change", () => {
    // It belongs to the size of the other field.
    factor = null;
    times.control.value = "";
    update();
    if (chosen()) options.read();
    else options.paint();
  });
  outline.addEventListener("change", () => options.read());
  times.control.addEventListener("change", () => {
    const typed = Number(times.control.value);
    if (times.control.value.trim() !== "" && typed > 0 && typed <= MOST) setFactor(typed);
    else {
      times.control.value = factor === null ? "" : String(factor);
      hint.textContent = `The factor must be above 0 and at most ${MOST}.`;
    }
  });
  update();

  function setFactor(next: number): void {
    factor = next;
    times.control.value = String(next);
    options.paint();
  }

  function isOn(): boolean {
    return way.control.value !== "";
  }

  /** Null while nothing is to be deformed, or nobody has said by which field. */
  function chosen(): Shape | null {
    if (!isOn() || field.control.value === "") return null;
    return { field: field.control.value, factor: way.control.value === "times" ? (factor ?? 1) : 1 };
  }

  /** With `isSeen` the picture is there, so a factor that is still missing has to be typed. */
  function update(longest: number | null = null, isSeen = false): void {
    const isTimes = way.control.value === "times";
    field.label.hidden = !isOn() || named.length === 1;
    times.label.hidden = !isTimes;
    outlineLabel.hidden = !isOn();
    suggest.hidden = !isTimes || suggested === null || suggested === factor;
    suggest.textContent = suggested === null ? "" : `Use ${suggested}, which suits this step`;
    hint.hidden = !isOn();
    const parts: string[] = [];
    if (field.control.value === "") parts.push("Choose the field that is the displacement. The part is drawn deformed then.");
    if (isSeen && isTimes && factor === null && chosen()) parts.push("Type a factor. Until then it is 1, also in saved pictures and in Blender.");
    if (longest !== null) {
      const unit = hasUnits() ? ` ${lengthUnit}` : " as in the file, because the units are not both known";
      parts.push(`Largest displacement on the drawn faces: ${Number(longest.toPrecision(4))}${unit}.`);
    }
    parts.push('A cut, and the places and volumes in "Analysis", are those before the displacement.');
    hint.textContent = parts.join(" ");
  }

  return {
    root,
    chosen,
    hasOutline: (): boolean => outline.checked,
    /** What the picture has to move, and the size of the whole part. With `isFixed` no factor is filled in. */
    saw(shift: Shift | null, size: number, isFixed: boolean): void {
      suggested = shift && suggestedFactor(shift.longest, size);
      if (!isFixed && way.control.value === "times" && factor === null && suggested !== null) {
        factor = suggested;
        times.control.value = String(factor);
      }
      update(shift && shift.longest, true);
    },
    name,
    /** For a title without a caption: `name` with the doubt about the units, then the same in fewer letters. */
    title(isMoved: boolean): [string, string] {
      const shape = chosen();
      const long = name(isMoved);
      if (!shape || !isMoved) return [long, long];
      const doubt = hasUnits() ? "" : " (unit unknown)";
      const short = shape.factor !== 1 ? `${shape.factor}x deformed` : doubt ? "deformed" : long;
      return [long + doubt, short + doubt];
    },
    /** What the reader of the picture has to know. `problem` says why the displacement could not be read. */
    notes(isMoved: boolean, step: number, hasField: boolean, isCut: boolean, problem: string): string[] {
      if (!isOn()) return [];
      const shape = chosen();
      if (!shape) return ["No field is named as the displacement, so the part is not deformed."];
      if (problem) return [`The displacement cannot be read, so the part is not deformed: ${problem}`];
      if (!isMoved) return [`${hasField ? `The field "${shape.field}" lacks numbers in step ${step}` : `Step ${step} has no field "${shape.field}"`}, so the part is not deformed.`];
      const notes: string[] = [];
      if (named.length === 0) notes.push(`The field "${shape.field}" is the displacement, as the user says.`);
      if (!hasUnits()) notes.push("The units of the mesh and of the displacement are not both known, so the size of the deformation may be wrong, for example by a factor of 1000.");
      if (isCut) notes.push("The cut follows the places before the displacement.");
      if (outline.checked) notes.push("The lines show the part before the displacement.");
      return notes;
    },
  };

  /** For the captions. Empty when the user has not asked for a deformed shape. */
  function name(isMoved: boolean): string {
    if (!isOn()) return "";
    const shape = chosen();
    if (!shape || !isMoved) return "not deformed";
    // Never rounded: 1.000001 is not the true size.
    if (shape.factor !== 1) return `deformed, ${shape.factor} times`;
    return hasUnits() ? "deformed, true size" : "deformed, as large as in the file";
  }

  /** The size of the displacement is certain, or there is none. */
  function hasUnits(): boolean {
    const shape = chosen();
    return !shape || offered.find((one) => one.name === shape.field)!.has_units;
  }
}

/** 1, 2 or 5 times a power of ten, so that the part moves by about a tenth of its size. Null when nothing moves. */
export function suggestedFactor(longest: number, size: number): number | null {
  const wanted = (SEEN * size) / longest;
  if (!(longest > 0) || !(wanted > 0)) return null;
  if (wanted <= 1) return 1;
  if (wanted >= MOST_SUGGESTED) return MOST_SUGGESTED;
  const power = 10 ** Math.floor(Math.log10(wanted) + 1e-9);
  return power * [5, 2, 1].find((one) => one * power <= wanted * (1 + 1e-9))!;
}

export function movedPlaces(places: Float32Array, shift: Shift, factor: number): Float32Array {
  const moved = new Float32Array(places.length);
  for (let n = 0; n < moved.length; n++) moved[n] = places[n]! + factor * shift.by[n]!;
  return moved;
}

/** The shares of three corners in a point of their plane. One is below zero outside of the triangle; none is a number when it has no area. */
export function sharesIn(a: Point, b: Point, c: Point, point: Point): Point {
  const minus = (p: Point, q: Point): Point => [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
  const dot = (p: Point, q: Point): number => p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
  const [u, v, w] = [minus(b, a), minus(c, a), minus(point, a)];
  const area = dot(u, u) * dot(v, v) - dot(u, v) ** 2;
  const second = (dot(v, v) * dot(w, u) - dot(u, v) * dot(w, v)) / area;
  const third = (dot(u, u) * dot(w, v) - dot(u, v) * dot(w, u)) / area;
  return [1 - second - third, second, third];
}

/** A point on a face by the shares of its four corners, so that it can follow them. */
export interface OnFace {
  face: number;
  shares: [number, number, number, number];
}

export function onFace(surface: Surface, face: number, point: Point): OnFace {
  const at = (corner: number): Point => Array.from(surface.places.subarray(12 * face + 3 * corner, 12 * face + 3 * corner + 3)) as Point;
  const [a, b, c, d] = [at(0), at(1), at(2), at(3)];
  const [first, second] = [sharesIn(a, b, c, point), sharesIn(a, c, d, point)];
  if (Math.min(...second) > Math.min(...first) || !first.every(Number.isFinite)) {
    if (second.every(Number.isFinite)) return { face, shares: [second[0], 0, second[1], second[2]] };
    return { face, shares: [1, 0, 0, 0] };
  }
  return { face, shares: [...first, 0] };
}

export function placeOf(surface: Surface, { face, shares }: OnFace): Point {
  return [0, 1, 2].map((axis) => shares.reduce((sum, share, corner) => sum + share * surface.places[12 * face + 3 * corner + axis]!, 0)) as Point;
}
