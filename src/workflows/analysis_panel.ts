/**
 * "Analysis" below the picture of results. Each part of it is a section with a file of its own: what is
 * selected, and what is computed of it. Another analysis is one more entry in `sections`. It takes the
 * selection from the first one. Its table can stand among the curves: that is `show` in analysis_curves.ts.
 */

import type { AnalysisShell, CracksAsked, Kind } from "../platform/run_analysis.ts";
import { compareSection } from "./analysis_compare.ts";
import { meshErrorSection } from "./analysis_mesh_error.ts";
import type { Choice, Overview, Wanted } from "../platform/run_results.ts";
import { crackSection } from "./analysis_cracks.ts";
import { curveSection } from "./analysis_curves.ts";
import { energySection } from "./analysis_energies.ts";
import { farCrackSection } from "./analysis_far_crack.ts";
import { forceSection } from "./analysis_forces.ts";
import { answersOf, type Answered } from "./analysis_given.ts";
import { selectionSection } from "./analysis_selection.ts";
import { sharpCrackSection } from "./analysis_sharp_crack.ts";
import { toughnessSection } from "./analysis_toughness.ts";

/** A click in the picture. */
export type Click = { element: number; node: number; nodes: number[] } | { cell: number[] };

export interface AnalysisOptions {
  shell: AnalysisShell;
  runId: string;
  overview: Overview;
  /** What the picture shows, and the marked place; null while there is none. */
  shown(): { wanted: Wanted; choice: Choice; place: number[] | null } | null;
  /** Show the step with this number. */
  goTo(step: number): void;
  /** Lay a colour over what is selected. False when it is too much to draw. */
  highlight(of: Kind, marks: Uint8Array | null): boolean;
  /** Draw faces inside of the part, four corners and a colour each. The part can be looked through then. */
  drawInside(faces: Inside | null): void;
  /** Draw other numbers in place of the field, in each step until the next call. */
  drawInstead(numbers: Instead | null): void;
  /** Runs that can be compared with this one. */
  others(): Promise<OtherRun[]>;
  open(runId: string): Promise<Overview>;
  answered: Answered;
}

export interface OtherRun {
  id: string;
  /** As in the list of runs, with the time when several have one name. */
  name: string;
}

/** Numbers that an analysis computes for the picture. */
export interface Instead {
  /** What a value belongs to, when that is not the same as for the field. */
  at?: "element";
  /** `wanted` is what the picture would show of the field. An error is shown in place of the picture. */
  read(wanted: Wanted): Promise<{ bytes: ArrayBuffer; words: InsteadWords }>;
  /** What there is at a clicked place. */
  probe(wanted: Wanted, place: number[]): Promise<string>;
  /** Whether a step has such numbers, for a series of pictures. */
  has(step: number): boolean;
}

export interface InsteadWords {
  title: string;
  /** Null where nobody has named it. */
  unit: string | null;
  /** Plus and minus have colours of their own, with the same range on both sides of zero. */
  isSigned: boolean;
  /** Sentences that have to stand beside the picture, also when it is saved. */
  notes: string[];
}

export interface Inside {
  /** x, y and z of four corners for each face. */
  places: Float32Array;
  /** Red, green and blue from 0 to 255 for each face. */
  colours: Uint8Array;
  /** Whose faces they are, so that they can move with the deformed shape. */
  of: { asked: CracksAsked; step: number };
}

export interface Section {
  root: HTMLElement;
  /** Another step, field or part is on the screen, or another place is marked. */
  refresh(): void;
}

export function analysisPanel(options: AnalysisOptions) {
  const root = document.createElement("details");
  root.className = "nw-results__blender nw-analysis";
  root.setAttribute("data-result-analysis", "");
  const summary = document.createElement("summary");
  summary.textContent = "Analysis";
  const selection = selectionSection(options, () => refresh());
  const curves = curveSection(options, selection);
  const answers = answersOf(options.answered, options.runId, options.overview.version, () => refresh());
  const cracks = crackSection(options, curves, () => far.refresh());
  const far = farCrackSection(options, cracks, curves, answers);
  const forces = forceSection(options, selection, curves, answers);
  const energies = energySection(options, selection, curves, answers);
  const sharp = sharpCrackSection(options, selection, curves, answers);
  const toughness = toughnessSection(options, curves);
  // The picture shows the numbers of one section at a time.
  const drawing: AnalysisOptions = {
    ...options,
    drawInstead(numbers): void {
      if (numbers) for (const section of [compare, meshError]) section.letGo(numbers);
      options.drawInstead(numbers);
    },
  };
  const compare = compareSection(drawing, selection, curves, answers);
  const meshError = meshErrorSection(drawing, curves, answers);
  // In the order of the work: follow a crack, compute J, draw both, and get the toughness.
  const sections: Section[] = [selection, curves, compare, forces, energies, meshError, cracks, far, sharp, toughness];
  root.append(summary, ...sections.map((section) => section.root));
  root.addEventListener("toggle", refresh);

  function refresh(): void {
    // The marks of a selection follow the picture also while the panel is closed.
    if (root.open || selection.now() || cracks.isShown()) for (const section of sections) section.refresh();
  }

  return {
    root,
    refresh,
    /** The picture went through other steps and came back. */
    cameBack(): void {
      selection.forgetMarks();
      refresh();
    },
    picked(click: Click): void {
      if (root.open) selection.picked(click);
    },
    close(): void {
      for (const section of [curves, compare, forces, energies, meshError, cracks, far, sharp, toughness]) section.close();
    },
  };
}
