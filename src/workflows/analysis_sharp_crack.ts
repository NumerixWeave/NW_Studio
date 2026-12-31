/** The section "J and K of a sharp crack": the selected nodes are its front, or a face that ends there. */

import { labelledInput, labelledSelect } from "../ui/components.ts";
import type { CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions } from "./analysis_panel.ts";
import { questionSection, selectedOf, type QuestionSection } from "./analysis_question.ts";
import { numberIn, pointIn, type SelectionSection } from "./analysis_selection.ts";

/** Rings around the front, until the user says otherwise. */
const RINGS = 6;

export function sharpCrackSection(options: AnalysisOptions, selection: SelectionSection, curves: CurveSection, answers: Answers): QuestionSection {
  const { overview } = options;
  const unit = overview.length_unit ? ` (${overview.length_unit})` : "";
  const of = labelledSelect("The selected nodes are", "sharp-of", [
    ["front", "the crack front"],
    ["face", "a face or the plane of the crack, which ends at the front"],
  ]);
  const model = labelledSelect("The mesh is", "sharp-model", [
    ["", "not said"],
    ["whole", "the whole body, with both faces of the crack"],
    ["half", "half of it, with the crack in the plane of symmetry"],
  ]);
  const state = labelledSelect("Along the front", "sharp-state", [
    ["", "not said"],
    ["strain", "plane strain, as inside a thick part"],
    ["stress", "plane stress, as in a thin sheet"],
  ]);
  const normal = labelledInput("Normal of the crack plane (x y z), if the mesh does not show it", "sharp-normal", "text");
  const grows = labelledSelect("The crack grows", "sharp-grows", [
    ["", "as the mesh or the displacement shows"],
    ["along", "along a direction"],
    ["away_from", "away from a point"],
  ]);
  const way = labelledInput("", "sharp-way", "text");
  const rings = labelledInput("Rings of elements around the front", "sharp-rings", "number", String(RINGS));
  const give = labelledSelect("Give", "sharp-give", [
    ["steps", "J and K over the steps"],
    ["along", "J and K along the front, in the step on the screen"],
  ]);

  return questionSection(options, curves, answers, {
    title: "J and K of a sharp crack",
    id: "sharp",
    controls: [of.label, model.label, state.label, normal.label, grows.label, way.label, rings.label, give.label],
    paint(): void {
      way.label.hidden = grows.control.value === "";
      way.name.textContent = grows.control.value === "along" ? "Direction (x y z)" : `Point (x y z)${unit}`;
    },
    isOneStep: () => give.control.value === "along",
    question() {
      const nodes = selectedOf(selection, "nodes");
      const count = numberIn(rings);
      if (!Number.isInteger(count) || count < 1) throw new Error(`"${rings.name.textContent}" needs a whole number from 1 on.`);
      const typed = grows.control.value === "" ? null : pointIn(way);
      return {
        analysis: {
          kind: "sharp_crack",
          of: of.control.value as "front" | "face",
          normal: normal.control.value.trim() === "" ? null : pointIn(normal),
          growth: typed && (grows.control.value === "along" ? { along: typed } : { away_from: typed }),
          is_half: model.control.value === "" ? null : model.control.value === "half",
          is_plane_stress: state.control.value === "" ? null : state.control.value === "stress",
          rings: count,
          is_along: give.control.value === "along",
        },
        nodes,
        elements: null,
      };
    },
  });
}
