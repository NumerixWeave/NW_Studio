/** Analyses of the results of a run: what is selected, and tables over all steps. The shell computes. */

import type { Cut, Over, Reduce, Wanted } from "./run_results.ts";
import type { ChosenPlace } from "../workflows/result_saving.ts";

/** Cells of a grid are elements that count along z first, then y, then x. */
export type Kind = "nodes" | "elements";

type Point = [number, number, number];

/** A rule for nodes also chooses the elements that have one of them, and one for elements their nodes. */
export type Rule =
  | { nodes: number[] }
  | { elements: number[] }
  | { node_set: string }
  | { element_set: string }
  /** The nodes of the faces, or the elements that have one of them. */
  | { face_set: string }
  | { region: number }
  | { box: { low: Point; high: Point } }
  | { sphere: { middle: Point; radius: number } }
  /** The nodes on a plane across x, y or z: 0, 1 or 2. */
  | { plane: { axis: number; at: number } }
  | { end: { axis: number; is_high: boolean } }
  /** A face on the outside, and those that are connected over edges with no more than an angle in degrees. */
  | { face: { element: number; nodes: number[]; angle: number; is_flat: boolean } }
  | { value: { step: number; field: string; reduce: Reduce; over: Over; is_above: boolean; limit: number; without_eroded: boolean } };

export type Change = { add: Rule } | { remove: Rule } | "invert";

/** The changes are made in their order, beginning with nothing. */
export interface Selection {
  of: Kind;
  changes: Change[];
}

/** The picture in which a selection is to be seen. */
export interface Seen {
  step: number;
  cut: Cut | null;
  without_eroded: boolean;
  layer: [number, number] | null;
}

export interface Selected {
  count: number;
  /** Of these, taken out by the run up to the step. */
  eroded: number;
  /** 1 where it is selected: for each corner of the drawn faces, or for each cell of the layer. */
  marks: Uint8Array;
}

export function readSelected(bytes: ArrayBuffer): Selected {
  const [count, eroded] = new Uint32Array(bytes, 0, 2);
  return { count: count!, eroded: eroded!, marks: new Uint8Array(bytes, 8) };
}

/**
 * How far a number can be trusted, from the best to the worst. `balanced`: forces of a run whose nodes
 * without a load keep none. `computed`: from the values of the step, which nothing checks. `unchecked`:
 * forces that could not be compared with anything. `not_balanced`: they can be wrong. `trial`: the method
 * itself still has to be compared with known solutions.
 */
export type Status = "checked" | "balanced" | "computed" | "from_file" | "estimate" | "trial" | "unchecked" | "not_balanced";

export interface Column {
  name: string;
  /** Empty for a number without a unit, null where nobody has named it. */
  unit: string | null;
  /** Numbers of nodes or elements, which are not drawn as a curve. */
  is_place: boolean;
  /** The rows with the least and the greatest value. */
  ends: [number, number] | null;
  /** Null where that of the table counts. */
  status: Status | null;
  /** Among those that are drawn at first. In a table without any it is the first column. */
  is_drawn: boolean;
  /** Drawn as single dots and not as a line. */
  is_dots: boolean;
}

export interface Row {
  /** Null for a curve that does not come from a run. */
  step: number | null;
  time: number | null;
  values: (number | null)[];
}

/** A number that belongs to the whole table; null when there is none. */
export interface Single {
  name: string;
  unit: string;
  value: number | null;
}

/** Something that must hold for the numbers of a table. */
export interface Checked {
  /** Whose rule it is, and what its failure means. */
  rule: string;
  holds: boolean;
  text: string;
}

/** The same number from Studio and from the solver. */
export interface Compared {
  name: string;
  unit: string | null;
  /** The last step that both have, and the numbers there. */
  step: number;
  own: number;
  solver: number;
  /** The greatest difference in any step, as a part of the greatest number, and its step. */
  part: number | null;
  part_step: number;
  /** Why they differ; empty when they are the same but for rounding. */
  why: string;
  /** False for different numbers: how far they are apart is then no difference between Studio and the solver. */
  is_same: boolean;
}

/** One row for each step, with what one has to know about the numbers. */
export interface Series {
  title: string;
  /** The worst of its columns. */
  status: Status;
  notes: string[];
  /** Those of the notes that explain the status. */
  reasons: string[];
  singles: Single[];
  checks: Checked[];
  /** Beside what the solver itself has written. */
  compared: Compared[];
  /** The column along the horizontal axis; null for the time. */
  across: number | null;
  /** What the times are: "time" for those of a run, with the unit where a file names one. */
  time_name: string;
  columns: Column[];
  rows: Row[];
}

export interface CurveAsked {
  field: string;
  reduce: Reduce;
  over: Over;
  recovered: boolean;
  of: "whole" | { place: number[] } | { selection: Selection };
  /** For the share of the volume with a value above it. */
  limit: number | null;
}

/** Which elements count as damaged. Eroded ones always do. */
export type Damage =
  | "eroded"
  | {
      value: {
        field: string;
        reduce: Reduce;
        is_above: boolean;
        limit: number;
        /** A second limit, which shows how much the results depend on the first. */
        other: number | null;
        /** Which integration points, or nodes, of an element must be beyond the limit. */
        points: "any" | "mean" | "all";
      };
    };

export interface CracksAsked {
  damage: Damage;
  /** A crack goes through at least so many elements along its length. */
  least: number;
  /** What two connected elements share. */
  by: "faces" | "edges" | "corners";
  /** What is taken out before the parts that are left are counted. */
  without: "cracks" | "eroded";
}

export interface FollowAsked extends CracksAsked {
  /** Saved steps in a row whose slope is the speed. */
  window: number;
  /** Of the part along the front, so that the area gives a mean length. */
  width: number | null;
  /** Where the crack grows to: along x, y or z. Without it, growth to all sides counts. */
  along: { axis: number; is_high: boolean } | null;
}

export interface Crack {
  /** Its lowest element, which names it within a step. */
  element: number;
  elements: number;
  /** Elements along its length. */
  along: number;
  /** Null when it closes on itself. */
  length: number | null;
  /** Null when it has a loop. */
  with_branches: number | null;
  area: number;
  volume: number | null;
  /** Volume by area. */
  thickness: number | null;
  /** The lowest and the highest coordinates. */
  ends: [Point, Point];
  middle: Point;
  normal: Point | null;
  direction: Point | null;
  off_plane: number | null;
  tips: { element: number; place: Point }[];
  /** Sides of the part. */
  touches: string[];
  cuts: boolean;
}

export interface CrackTotals {
  cracks: number;
  /** Those that close on themselves and so have no length. */
  closed: number;
  longest: number | null;
  /** With branches. */
  length: number | null;
  area: number;
  volume: number | null;
}

/** The cracks of a step, the longest first. */
export interface CracksFound {
  step: number;
  totals: CrackTotals;
  /** With the second limit. */
  others: CrackTotals | null;
  /** In the order of the rows of `list`, which has the definitions as notes. */
  cracks: Crack[];
  spread: { spots: number; elements: number; volume: number | null; share: number | null; largest: number };
  list: Series;
  parts: Series;
  part_count: number;
  /** Which elements count, in words. */
  rule: string;
  /** What can make the numbers mislead. */
  doubts: string[];
}

export interface CrackEvent {
  step: number;
  time: number | null;
  crack: number;
  /** The crack that it joins or splits off from. */
  other: number | null;
  text: string;
}

/** Cracks over all steps. Each has a number that stays. */
export interface Followed {
  all: Series;
  cracks: [number, Series][];
  /** Which crack a group of elements is in a step. */
  names: { step: number; element: number; crack: number }[];
  events: CrackEvent[];
}

/** Faces around cracks: the place of the crack in the list for each, and x, y and z of four corners. */
export interface CrackFaces {
  crack: Uint32Array;
  places: Float32Array;
}

export function readCrackFaces(bytes: ArrayBuffer): CrackFaces {
  const [count] = new Uint32Array(bytes, 0, 1);
  return { crack: new Uint32Array(bytes, 4, count!), places: new Float32Array(bytes, 4 + 4 * count!) };
}

/** What the user says about the run, in place of what its index says. The names are those of the index. */
export interface Given {
  /** By quantity, as `displacement`. */
  fields?: Record<string, { name: string; unit?: string; measure?: string }>;
  /** Only the constants that are there replace those of the index. */
  materials?: ({ region: number | null } & Record<string, string | number | boolean | null>)[];
  analysis?: string;
  /** For the elements whose order the run does not name. */
  point_order?: string;
  /** In place of the order that the run names. */
  corrected_order?: string;
  length_unit?: string;
  /** Of everything whose unit neither the run nor another answer names. */
  units?: string;
}

export type Norm = "energy" | "plain";

/** Forces and moments, energies, J and K of a sharp crack, or the error of the mesh. */
export interface Question {
  analysis:
    /** The moment is about the middle of the nodes when `about` is null. */
    | { kind: "node_force"; about: Point | null }
    /** Without `about` the moment is about `point`, which moves with the elements there. */
    | { kind: "plane_force"; point: Point; normal: Point; about: Point | null }
    | { kind: "energies"; by_region: boolean; starts_unloaded: boolean }
    /** Of the whole part. The plain norm needs no elastic constants. */
    | { kind: "mesh_error"; norm: Norm }
    /** What the solver itself has written for every step: energies, or the force on a node set. */
    | { kind: "solver_energies" }
    /** Against the mean displacement along x, y or z (0, 1, 2), or over the time when null. */
    | { kind: "solver_force"; set: string; along: number | null }
    | {
        kind: "sharp_crack";
        /** What the nodes are: the front, or a face or the plane of the crack, which ends at the front. */
        of: "front" | "face";
        /** Null where the mesh shows it. */
        normal: Point | null;
        growth: { along: Point } | { away_from: Point } | null;
        /** Null while nobody has said it. */
        is_half: boolean | null;
        is_plane_stress: boolean | null;
        rings: number;
        /** A row for each node of the front, in one step. */
        is_along: boolean;
      }
    | {
        kind: "far_crack";
        cracks: CracksAsked;
        /** The crack by its lowest element in a step. */
        crack: { step: number; element: number };
        /** Null while nobody has said it, as for the next two. */
        growth: Point | null;
        is_half: boolean | null;
        is_plane_stress: boolean | null;
        /** At how many distances from the end of the crack, at most. */
        distances: number;
        /** None is farther out. */
        farthest: number | null;
        /** A row for each distance, in one step. */
        is_by_distance: boolean;
      };
  /** Their forces are summed, or do work, or they are the front of a crack. */
  nodes: Selection | null;
  /** Null when all elements take part. */
  elements: Selection | null;
  /** Null for all. */
  steps: number[] | null;
  given: Given;
}

/** Something that the run does not say. It stays when it is answered. */
export interface Ask {
  what:
    | { kind: "units" | "analysis" | "length_unit" | "point_order" | "corrected_order" }
    | { kind: "field"; quantity: string }
    | { kind: "unit"; quantity: string; name: string }
    | { kind: "measure"; name: string }
    | { kind: "material"; region: number | null; key: string };
  label: string;
  /** Value and words. Empty when a number is asked for. */
  choices: [string, string][];
  /** Of that number; empty when it has none. */
  units: string[];
  /** What the answer is good for, or empty. */
  about: string;
  /** A number that the run says without a unit. */
  said?: number | null;
  /** Something cannot be computed without an answer. */
  is_needed: boolean;
}

/** What is known before the work begins. */
export interface Facts {
  /** An analysis is possible when nothing is missing. At least one must be. */
  analyses: { key: string; name: string; missing: string[] }[];
  asks: Ask[];
  /** What the run says, and can be wrong when the forces do not balance. */
  corrections: Ask[];
  /** What Studio has found in the mesh, and how much the work needs. */
  found: string[];
}

/** A column of one of the tables that go with a question. */
export interface Taken {
  table: number;
  column: number;
  /** In place of that of the column. */
  unit: string | null;
}

/** JIc from curves that are there. */
export interface ToughnessAsked {
  tables: Series[];
  curve:
    | { from: "growth"; j: Taken; extension: Taken }
    | {
        from: "test";
        force: Taken;
        displacement: Taken;
        crack: Taken;
        crack_as: "size" | "extension";
        /** For a model of a part of the specimen. */
        force_times: number;
        displacement_times: number;
        stiffness: "young" | "plane_strain";
      };
  /** What the extension contains. */
  extension: "with_blunting" | "only_tearing" | "from_compliance";
  /** Points before the maximum force; null when the force tells it, or when it does not matter. */
  before_maximum: number | null;
  /** W, a0, B and BN in one unit. */
  specimen: { kind: "bend" | "compact" | "disk"; width: number; crack: number; thickness: number; net_thickness: number; unit: string };
  metal: { yield_strength: number; ultimate_strength: number; unit: string; young: number; young_unit: string; poisson: number };
  /** Crack sizes at nine places or more, at the start and at the end. */
  fronts: "uniform" | { at: { first: number[]; last: number[] } };
}

/** A run and its version. */
export interface RunKey {
  id: string;
  version: string;
}

/** A number of the shown run less that of another one. */
export interface CompareAsked {
  field: string;
  reduce: Reduce;
  over: Over;
  recovered: boolean;
  other_field: string;
  /** Each step is the nearest in time to the other one, or has the same number, or all go with one step. */
  matching: "time" | "number" | { step: number };
  /** In percent of the other run at the same place. */
  is_relative: boolean;
  /** The user says that what only one run names, and no question asks, is the same in both. */
  is_agreed: boolean;
  /** What the user says about the shown run, and about the other one. */
  given: Given;
  other_given: Given;
  /** For the texts. */
  other_name: string;
}

/** What the user can say about the units and the stress of the two runs. */
export interface CompareFacts {
  own: Ask[];
  other: Ask[];
}

export interface CompareFound {
  /** What is less what, for the picture. */
  title: string;
  step: number;
  time: number | null;
  other_step: number;
  other_time: number | null;
  /** The steps of this run that have a difference. */
  steps: number[];
  is_same_mesh: boolean;
  unit: string | null;
  summary: {
    /** Places with a difference, and those without one by the reason. */
    compared: number;
    outside: number;
    eroded: number;
    /** On a crack that only the other run has there. */
    crack: number;
    empty: number;
    /** Too small in the other run for a relative difference. */
    small: number;
    mean: number | null;
    mean_square: number | null;
    /** Percent of the root mean square of the other run. */
    relative: number | null;
    own_mean: number | null;
    other_mean: number | null;
    ends: [number, number] | null;
    ends_at: [number, number] | null;
  };
  largest: Series;
  doubts: string[];
  notes: string[];
}

/** The numbers of both runs at a place. `gap` says why there is no difference. */
export interface BothAt {
  /** Where several regions meet at a node and each has its own numbers. */
  region: number | null;
  own: number | null;
  other: number | null;
  gap: string | null;
}

/** The error of the mesh in one step. `aim` is the wanted relative error in percent. */
export interface MeshErrorAsked {
  analysis: { kind: "mesh_error"; norm: Norm };
  given: Given;
  aim: number;
}

export interface MeshErrorFound {
  step: number;
  time: number | null;
  /** The steps that have all that is needed. */
  steps: number[];
  /** Percent. */
  relative: number | null;
  aim: number;
  /** Of the norms. */
  unit: string | null;
  /** What the norm of the error is. */
  name: string;
  error: number;
  stress: number;
  elements: number;
  /** So many elements hold half of the squared error, in this part of the volume. */
  holders: number;
  holders_volume: number;
  /** Elements with more than their part of the wanted error. */
  too_large: number;
  largest: Series;
  doubts: string[];
  notes: string[];
}

export type CurveProgress = { stage: "start"; columns: Column[]; steps: number } | { stage: "row"; row: Row };

export interface AnalysisShell {
  select(runId: string, version: string, selection: Selection, seen: Seen): Promise<ArrayBuffer>;
  /** Bytes that a curve would read, about. */
  size(runId: string, version: string, asked: CurveAsked): Promise<number>;
  /** One at a time: a new curve ends the one before. After a stop it has the steps that were done. */
  curve(runId: string, version: string, asked: CurveAsked, hear: (progress: CurveProgress) => void): Promise<Series>;
  cracks(runId: string, version: string, asked: CracksAsked, step: number): Promise<CracksFound>;
  /** For `readCrackFaces`. */
  crackFaces(runId: string, version: string, asked: CracksAsked, step: number): Promise<ArrayBuffer>;
  /** Like a curve, it ends the work before, and can be stopped. */
  followCracks(runId: string, version: string, asked: FollowAsked, hear: (progress: CurveProgress) => void): Promise<Followed>;
  /** Ends the searches for the cracks of single steps, which fail then. */
  stopCracks(): Promise<void>;
  facts(runId: string, version: string, question: Question): Promise<Facts>;
  /** Bytes that a question would read, about. */
  questionSize(runId: string, version: string, question: Question): Promise<number>;
  /** Like a curve, it ends the work before, and can be stopped. */
  question(runId: string, version: string, question: Question, hear: (progress: CurveProgress) => void): Promise<Series>;
  compareFacts(run: RunKey, other: RunKey, asked: CompareAsked): Promise<CompareFacts>;
  compareStep(run: RunKey, other: RunKey, asked: CompareAsked, step: number): Promise<CompareFound>;
  /** For `readNumbers`. */
  compareNumbers(run: RunKey, other: RunKey, asked: CompareAsked, wanted: Wanted): Promise<ArrayBuffer>;
  /** At a node one for each region that meets there. */
  compareAt(run: RunKey, other: RunKey, asked: CompareAsked, step: number, place: number[]): Promise<BothAt[]>;
  /** Bytes that a comparison over all steps would read, about. */
  compareSize(run: RunKey, other: RunKey, asked: CompareAsked): Promise<number>;
  /** Over all steps: the difference or, with `of`, a curve of the other run. Like a curve, it ends the work before. */
  compareSeries(run: RunKey, other: RunKey, asked: CompareAsked, of: CurveAsked["of"] | null, hear: (progress: CurveProgress) => void): Promise<Series>;
  meshErrorStep(runId: string, version: string, asked: MeshErrorAsked, step: number): Promise<MeshErrorFound>;
  /** For `readNumbers`: the error of each element, or by what it should be finer. */
  meshErrorNumbers(runId: string, version: string, asked: MeshErrorAsked, shown: "error" | "finer", wanted: Wanted): Promise<ArrayBuffer>;
  /** Both numbers of an element. */
  meshErrorAt(runId: string, version: string, asked: MeshErrorAsked, step: number, element: number): Promise<[number | null, number | null]>;
  /** Returns when the work has ended. */
  stop(): Promise<void>;
  /** One curve against another of the same steps, with the area below it. */
  against(y: Series, yColumn: number, x: Series, xColumn: number): Promise<Series>;
  /** The J of a test when it is asked for, then JIc with its curve. */
  toughness(question: ToughnessAsked): Promise<Series[]>;
  /** Ask for a place for a table; null when the user gives up. */
  tableFile(name: string): Promise<ChosenPlace | null>;
  /** Gives the name of the file. */
  save(place: number, series: Series): Promise<string>;
  /** Ask for a file with measured curves, and read it. */
  load(): Promise<Series | null>;
}
