/** The section "J of a crack without sharp faces": the crack is the one that was picked in the list of "Cracks". */

import { labelledInput, labelledSelect } from "../ui/components.ts";
import type { CrackSection } from "./analysis_cracks.ts";
import type { CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions } from "./analysis_panel.ts";
import { questionSection, type QuestionSection } from "./analysis_question.ts";
import { numberIn, pointIn } from "./analysis_selection.ts";

/** Distances from the end of the crack, until the user says otherwise. */
const DISTANCES = 6;

export function farCrackSection(options: AnalysisOptions, cracks: CrackSection, curves: CurveSection, answers: Answers): QuestionSection {
  const { overview } = options;
  const unit = overview.length_unit ? ` (${overview.length_unit})` : "";
  const which = document.createElement("p");
  which.className = "nw-field__hint";
  which.setAttribute("data-far-crack", "");
  const growth = labelledInput("The crack grows along (x y z)", "far-growth", "text");
  const model = labelledSelect("The mesh is", "far-model", [
    ["", "not said"],
    ["whole", "the whole body around the crack"],
    ["half", "half of it, with the crack in the plane of symmetry"],
  ]);
  const state = labelledSelect("Along the front", "far-state", [
    ["", "not said"],
    ["strain", "plane strain, as inside a thick part"],
    ["stress", "plane stress, as in a thin sheet"],
  ]);
  const distances = labelledInput("Distances from the end of the crack, at most", "far-distances", "number", String(DISTANCES));
  const farthest = labelledInput(`None farther than${unit}, if wanted`, "far-farthest", "number");
  const give = labelledSelect("Give", "far-give", [
    ["steps", "J over the steps"],
    ["distances", "J against the distance, in the step on the screen"],
  ]);

  return questionSection(options, curves, answers, {
    title: "J of a crack without sharp faces",
    id: "far",
    controls: [which, growth.label, model.label, state.label, distances.label, farthest.label, give.label],
    paint(): void {
      const crack = cracks.chosen();
      const text = crack
        ? `For ${crack.name} of step ${crack.step}, as picked in "Cracks".`
        : 'For cracks of eroded elements, of a phase field or of other damage. Find them in "Cracks" and pick one in the list.';
      if (which.textContent !== text) which.textContent = text;
    },
    isOneStep: () => give.control.value === "distances",
    question() {
      const crack = cracks.chosen();
      if (!crack) throw new Error('Pick a crack in the list of "Cracks" above.');
      const count = numberIn(distances);
      if (!Number.isInteger(count) || count < 3) throw new Error(`"${distances.name.textContent}" needs a whole number from 3 on.`);
      return {
        analysis: {
          kind: "far_crack",
          cracks: crack.asked,
          crack: { step: crack.step, element: crack.element },
          growth: growth.control.value.trim() === "" ? null : pointIn(growth),
          is_half: model.control.value === "" ? null : model.control.value === "half",
          is_plane_stress: state.control.value === "" ? null : state.control.value === "stress",
          distances: count,
          farthest: farthest.control.value.trim() === "" ? null : numberIn(farthest),
          is_by_distance: give.control.value === "distances",
        },
        nodes: null,
        elements: null,
      };
    },
  });
}
