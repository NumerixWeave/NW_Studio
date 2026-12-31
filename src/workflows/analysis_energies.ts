/** The section "Energies": kinetic, stored and plastic energy, the work of forces, and their balance. */

import { labelledSelect } from "../ui/components.ts";
import type { CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions } from "./analysis_panel.ts";
import { questionSection, selectedOf, type QuestionSection } from "./analysis_question.ts";
import type { SelectionSection } from "./analysis_selection.ts";

export function energySection(options: AnalysisOptions, selection: SelectionSection, curves: CurveSection, answers: Answers): QuestionSection {
  const of = labelledSelect("Energies of", "energy-of", [
    ["whole", "the whole part"],
    ["nodes", "the whole part, with the work of the forces on the selected nodes"],
    ["part", "the selected elements"],
    ...(options.overview.has_energies ? [["solver", "the whole part, at every step, as the solver has written them"] as const] : []),
  ]);
  const isOfSolver = (): boolean => of.control.value === "solver";
  const start = checkbox("Before the first saved step the body had no load", "energy-unloaded");
  const regions = checkbox("Each region too", "energy-regions");

  return questionSection(options, curves, answers, {
    title: "Energies",
    id: "energy",
    controls: [of.label, start.label, regions.label],
    paint(): void {
      start.label.hidden = isOfSolver();
      regions.label.hidden = isOfSolver() || !options.overview.has_regions;
    },
    hasOwnSteps: isOfSolver,
    question: () => ({
      analysis: isOfSolver() ? { kind: "solver_energies" } : { kind: "energies", by_region: regions.box.checked, starts_unloaded: start.box.checked },
      nodes: of.control.value === "nodes" ? selectedOf(selection, "nodes") : null,
      elements: of.control.value === "part" ? selectedOf(selection, "elements") : null,
    }),
  });
}

function checkbox(text: string, id: string): { box: HTMLInputElement; label: HTMLElement } {
  const box = document.createElement("input");
  box.type = "checkbox";
  box.setAttribute("data-result-control", id);
  const label = document.createElement("label");
  label.className = "nw-results__check";
  label.append(box, text);
  return { box, label };
}
