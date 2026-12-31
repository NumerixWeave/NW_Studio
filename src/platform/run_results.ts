/** Results of a run for the picture, as the desktop shell reads them from the files of the run. */

import type { CracksAsked } from "./run_analysis.ts";

/** How several numbers at one place become the one that is shown. */
export type Reduce = "length" | "mises" | { component: number } | { invariant: string };

/** Which number an element shows of those at its integration points. */
export type Over = "mean" | "largest" | "smallest";

/** A number that can be shown of a field. The shell knows the formulas, so it also has the words. */
export interface Choice {
  reduce: Reduce;
  /** Empty for a field with one number at a place. */
  name: string;
  /** Empty for a number without a unit, null where the run names none. */
  unit: string | null;
  /** What one has to know to read it, or empty. */
  about: string;
  can_recover: boolean;
}

export interface FieldInfo {
  at: "node" | "element" | "cell";
  /** Names of the numbers at one place; empty when the run gives none. */
  components: string[];
  /** Of the components. The shown number has its own. */
  unit: string | null;
  measure: string | null;
  /** `eroded`: not zero for the elements that the run has taken out. */
  quantity: string | null;
  /** What can be shown, the best first. */
  choices: Choice[];
  /** Why there are no invariants, for a field that looks like a tensor. */
  missing: string | null;
  /** Integration points in each element, else 1. */
  points: number;
  /** There are values at nodes, recovered from those at the integration points. */
  can_recover: boolean;
  /** Why not, for a field with real numbers at integration points. */
  why_not: string | null;
}

/** The field that is shown first. The list has all by their names, and a solver writes many that few look at. */
export function firstField(fields: Record<string, FieldInfo>): string {
  const names = Object.keys(fields);
  const kindOf = (name: string): string => fields[name]!.quantity ?? name;
  const isOf = (kind: string): string | undefined =>
    names.find((name) => fields[name]!.quantity === kind) ?? names.find((name) => name.toLowerCase() === kind);
  const isAside = (name: string): boolean => /mass|force|^eroded$/i.test(kindOf(name));
  return isOf("displacement") ?? isOf("stress") ?? names.find((name) => !isAside(name)) ?? names[0]!;
}

export interface Grid {
  shape: [number, number, number];
  spacing: [number, number, number];
  origin: [number, number, number];
}

export interface Overview {
  /** Goes with every question, because the numbers of a newer writing would not fit the picture. */
  version: string;
  /** A run has either a grid or a mesh. */
  grid: Grid | null;
  elements: number;
  nodes: number;
  length_unit: string | null;
  /** The run says to which region each element belongs. */
  has_regions: boolean;
  /** The number of each region and words for it. Empty when the run has no list of them. */
  regions: [number, string][];
  /** Their names. */
  node_sets: string[];
  face_sets: string[];
  element_sets: string[];
  /** The solver has written energies for every step. */
  has_energies: boolean;
  /** Node sets for which it has written the force for every step. */
  reactions: string[];
  steps: { step: number; time: number | null; fields: string[] }[];
  fields: Record<string, FieldInfo>;
  /** Fields that can move the nodes of a mesh. Those that the run does not name need the word of the user. */
  displacements: Displacement[];
}

/** The number of the elements that belong to no region. */
export const NO_REGION = -1;

export function wordsOfRegion({ regions }: Overview, region: number): string {
  if (region === NO_REGION) return "the elements without a region";
  return regions.find(([number]) => number === region)?.[1] ?? `region ${region}`;
}

export interface Displacement {
  name: string;
  /** The run says that it is the displacement. */
  is_named: boolean;
  /** The shell brings it to the unit of the mesh. Else it is taken to have that unit. */
  has_units: boolean;
}

/** Faces whose corners move: those of the picture, or those around the cracks of a step. */
export type ShiftOf = { drawn: { cut: Cut | null; eroded_in: number | null } } | { cracks: { asked: CracksAsked; step: number } };

/** Elements whose middle lies beyond a plane are hidden. */
export interface Cut {
  /** Across x, y or z: 0, 1 or 2. */
  axis: number;
  at: number;
  /** Show the side with the higher coordinates. */
  above: boolean;
}

export interface Wanted {
  step: number;
  field: string;
  reduce: Reduce;
  /** Axis (0, 1 or 2) and place of a layer of a grid. */
  layer: [number, number] | null;
  /** A cut through a mesh. */
  cut: Cut | null;
  /** Leave out the elements that are eroded in this step, from the range as well. */
  without_eroded: boolean;
  /** Values at nodes, recovered from those at the integration points. */
  recovered: boolean;
  over: Over;
}

export interface Probe {
  value: number | null;
  components: (number | null)[];
  /** Integration points behind the means, else 1. */
  points: number;
  /** `weighted` by the volume of each point. */
  mean: "none" | "plain" | "weighted";
  /** The least and the greatest number at the integration points behind the means. */
  at_points: [number | null, number | null] | null;
  /** The run has taken this place out. For a node only known while eroded elements are left out. */
  is_eroded: boolean;
}

/** The recovered value at a node, for the elements of one region around it. */
export interface Recovered {
  /** Null when the run names no regions. */
  region: number | null;
  value: number | null;
  components: (number | null)[];
  /** Around the node. */
  elements: number;
  /**
   * `fit` to the points around the node; `linear` where these do not allow the quadratic fit that goes
   * with the elements; the fits of `neighbours`, or `linear_neighbours` when these are linear in the same
   * way; or the `mean` of the points, because no fit holds.
   */
  source: "fit" | "linear" | "neighbours" | "linear_neighbours" | "mean";
}

/** The eroded elements of a step. */
export interface Eroded {
  count: number;
  /** The same for two steps with the same eroded elements, which have the same surface. */
  key: string;
}

export interface ResultShell {
  open(runId: string): Promise<Overview>;
  /** `erodedIn` is the step whose eroded elements are left out. */
  surface(runId: string, version: string, cut: Cut | null, erodedIn: number | null): Promise<ArrayBuffer>;
  eroded(runId: string, version: string, step: number): Promise<Eroded>;
  /** How far the corners move in a step, see `readShift`. */
  shift(runId: string, version: string, step: number, field: string, of: ShiftOf): Promise<ArrayBuffer>;
  /** x, y and z of both ends of each sharp edge of the drawn faces, before the displacement. */
  outline(runId: string, version: string, cut: Cut | null, erodedIn: number | null): Promise<ArrayBuffer>;
  numbers(runId: string, version: string, wanted: Wanted): Promise<ArrayBuffer>;
  probe(runId: string, version: string, wanted: Wanted, place: number[]): Promise<Probe>;
  /** One value for each region that meets at the node; none when no element is left there. */
  probeRecovered(runId: string, version: string, wanted: Wanted, node: number): Promise<Recovered[]>;
  /** Give the memory back. */
  close(): Promise<void>;
}

/** Faces with four corners of their own each. A triangle has its last corner twice. */
export interface Surface {
  /** Lowest and highest x, y and z of the whole part, whatever is hidden. */
  ends: [number, number][];
  /** x, y and z of each corner. */
  places: Float32Array;
  /** The element behind each face. */
  owner: Uint32Array;
  /** The node at each corner. */
  nodes: Uint32Array;
}

export function readSurface(bytes: ArrayBuffer): Surface {
  const faces = new Uint32Array(bytes, 0, 1)[0]!;
  const ends = new Float32Array(bytes, 4, 6);
  return {
    ends: [0, 1, 2].map((axis) => [ends[axis]!, ends[axis + 3]!]),
    places: new Float32Array(bytes, 28, faces * 12),
    owner: new Uint32Array(bytes, 28 + faces * 48, faces),
    nodes: new Uint32Array(bytes, 28 + faces * 52, faces * 4),
  };
}

/** How far each corner moves, in the unit of the mesh. */
export interface Shift {
  longest: number;
  /** x, y and z of each corner, in the order of the places. */
  by: Float32Array;
}

/** Null when a corner has no number. */
export function readShift(bytes: ArrayBuffer): Shift | null {
  const longest = new Float32Array(bytes, 0, 1)[0]!;
  return Number.isFinite(longest) ? { longest, by: new Float32Array(bytes, 4) } : null;
}

export interface Extreme {
  value: number;
  /** Node, element, or place within the layer. */
  place: number;
}

export interface Range {
  low: Extreme;
  high: Extreme;
}

export interface Numbers {
  /** Means over the integration points of each element. */
  isMean: boolean;
  /** The means are weighted by the volume of each point. */
  isWeighted: boolean;
  /** Some elements have plain means all the same, because the volumes are not known there. */
  isPartlyPlain: boolean;
  /** Some place has no number. */
  hasGaps: boolean;
  /** Of the whole mesh, also inside of it, or of the layer; null when there is no number at all. */
  range: Range | null;
  /** For recovered values. `values` are then these, and the other keys are about the raw ones. */
  recovered: {
    /** Of the drawn faces only, with nodes as places. */
    range: Range | null;
    /** Some drawn node has no number. */
    hasGaps: boolean;
    /** Drawn nodes whose value is a mean because no fit holds. */
    means: number;
    /** Drawn nodes with the value that the fits of their neighbours give. */
    neighbours: number;
    /** Drawn nodes with linear fits, also of neighbours, where quadratic ones do not hold. */
    linear: number;
  } | null;
  /** One for each corner of the surface, or for each cell of the layer. */
  values: Float32Array;
}

export function readNumbers(bytes: ArrayBuffer): Numbers {
  const marks = new Uint32Array(bytes, 0, 1)[0]!;
  const isRecovered = (marks & 8) !== 0;
  const whole = new Uint32Array(bytes, 0, isRecovered ? 12 : 5);
  const real = new Float32Array(bytes, 0, whole.length);
  const rangeAt = (n: number): Range | null => {
    const low = { value: real[n]!, place: whole[n + 1]! };
    const high = { value: real[n + 2]!, place: whole[n + 3]! };
    return Number.isNaN(low.value) ? null : { low, high };
  };
  return {
    isMean: (marks & 1) !== 0,
    isWeighted: (marks & 4) !== 0,
    isPartlyPlain: (marks & 32) !== 0,
    hasGaps: (marks & 2) !== 0,
    range: rangeAt(1),
    recovered: isRecovered
      ? { range: rangeAt(5), hasGaps: (marks & 16) !== 0, means: whole[9]!, neighbours: whole[10]!, linear: whole[11]! }
      : null,
    values: new Float32Array(bytes, 4 * whole.length),
  };
}

/** The two axes of a layer; the first runs fastest in its numbers. */
export function axesOfLayer(axis: number): [number, number] {
  if (axis === 0) return [1, 2];
  return axis === 1 ? [0, 2] : [0, 1];
}

/** The cell behind a number of a layer. */
export function cellOfLayer(grid: Grid, axis: number, layer: number, place: number): [number, number, number] {
  const [first, second] = axesOfLayer(axis);
  const cell: [number, number, number] = [layer, layer, layer];
  cell[first] = place % grid.shape[first]!;
  cell[second] = Math.floor(place / grid.shape[first]!);
  return cell;
}
