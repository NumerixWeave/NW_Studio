/** The section "Forces": force and moment on the selected nodes, or through a plane, over the steps. */

import { labelledInput, labelledSelect } from "../ui/components.ts";
import type { CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions } from "./analysis_panel.ts";
import { questionSection, selectedOf, type QuestionSection } from "./analysis_question.ts";
import { pointIn, type SelectionSection } from "./analysis_selection.ts";

const NORMALS: Record<string, [number, number, number]> = { x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };

export function forceSection(options: AnalysisOptions, selection: SelectionSection, curves: CurveSection, answers: Answers): QuestionSection {
  const { overview } = options;
  const unit = overview.length_unit ? ` (${overview.length_unit})` : "";
  const of = labelledSelect("Force", "force-of", [
    ["nodes", "on the selected nodes"],
    ["plane", "through a plane"],
    ["part", "through a plane, in the selected elements"],
    ...(overview.reactions.length > 0 ? [["solver", "of the supports on a node set, at every step, as the solver has written it"] as const] : []),
  ]);
  const set = labelledSelect("Node set", "force-set", overview.reactions.map((name) => [name, name] as const));
  const over = labelledSelect("Drawn over", "force-over", [["time", "time"], ["0", "its mean displacement along x"], ["1", "its mean displacement along y"], ["2", "its mean displacement along z"]]);
  const isOfSolver = (): boolean => of.control.value === "solver";
  const across = labelledSelect("Plane across", "force-across", [["x", "x"], ["y", "y"], ["z", "z"], ["other", "another direction"]]);
  const normal = labelledInput("Direction (x y z)", "force-normal", "text");
  const point = labelledInput(`Through the point (x y z)${unit}`, "force-point", "text");
  const about = labelledInput("", "force-about", "text");

  return questionSection(options, curves, answers, {
    title: "Forces",
    id: "force",
    controls: [of.label, set.label, over.label, across.label, normal.label, point.label, about.label],
    paint(): void {
      const isPlane = !isOfSolver() && of.control.value !== "nodes";
      set.label.hidden = over.label.hidden = !isOfSolver();
      about.label.hidden = isOfSolver();
      across.label.hidden = point.label.hidden = !isPlane;
      normal.label.hidden = !isPlane || across.control.value !== "other";
      about.name.textContent = `Moments about (x y z)${unit}, if not about ${isPlane ? "the point in the plane" : "the middle of the nodes"}`;
    },
    hasOwnSteps: isOfSolver,
    question() {
      if (isOfSolver()) {
        const along = over.control.value === "time" ? null : Number(over.control.value);
        return { analysis: { kind: "solver_force", set: set.control.value, along }, nodes: null, elements: null };
      }
      const typed = about.control.value.trim() === "" ? null : pointIn(about);
      if (of.control.value === "nodes") {
        return { analysis: { kind: "node_force", about: typed }, nodes: selectedOf(selection, "nodes"), elements: null };
      }
      const direction = NORMALS[across.control.value] ?? pointIn(normal);
      if (direction.every((x) => x === 0)) throw new Error("The direction of the plane needs a number that is not zero.");
      const elements = of.control.value === "part" ? selectedOf(selection, "elements") : null;
      return { analysis: { kind: "plane_force", point: pointIn(point), normal: direction, about: typed }, nodes: null, elements };
    },
  });
}
