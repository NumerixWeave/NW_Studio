/** The section "Error of the mesh": how far the stress is from the recovered one, in the picture, in a list and over the steps. */

import { messageOf } from "../platform/results_folder.ts";
import type { MeshErrorAsked, MeshErrorFound, Norm } from "../platform/run_analysis.ts";
import { createButton, labelledInput, labelledSelect } from "../ui/components.ts";
import { shortNumber } from "../ui/line_chart.ts";
import { listOf, type CurveSection } from "./analysis_curves.ts";
import type { Answers } from "./analysis_given.ts";
import type { AnalysisOptions, Instead } from "./analysis_panel.ts";
import { questionSection, rowOf, type QuestionSection } from "./analysis_question.ts";

/** Percent, until the user names another one. */
const AIM = "5";

export interface MeshErrorSection extends QuestionSection {
  /** Other numbers than these take the place of the field from now on. */
  letGo(numbers: Instead): void;
}

export function meshErrorSection(options: AnalysisOptions, curves: CurveSection, answers: Answers): MeshErrorSection {
  const { shell, runId, overview } = options;
  const { version } = overview;
  let found: MeshErrorFound | null = null;
  /** What the picture shows of this section. */
  let source: Instead | null = null;
  let isClosed = false;
  /** What the picture was asked for last. */
  let drawnFor = "";

  const norm = labelledSelect("Measured by", "mesh-error-norm", [["energy", "the energy norm, which needs the elastic constants"], ["plain", "the plain norm of the stress difference"]]);
  const aim = labelledInput("Wanted error (%)", "mesh-error-aim", "number", AIM);
  aim.control.min = "0";
  const as = labelledSelect("In the picture", "mesh-error-as", [["error", "the error of each element"], ["finer", "how many times finer it should be"]]);
  const show = createButton("", { size: "small", onClick: () => draw(source === null) });
  show.setAttribute("data-mesh-error", "show");
  const news = document.createElement("p");
  news.setAttribute("role", "status");
  news.setAttribute("data-mesh-error-step", "");
  const result = document.createElement("div");
  result.className = "nw-results__saving nw-analysis__result";

  const section = questionSection(options, curves, answers, {
    title: "Error of the mesh",
    id: "mesh-error",
    controls: [norm.label],
    paint: () => undefined,
    question: () => ({ analysis: { kind: "mesh_error", norm: norm.control.value as Norm }, nodes: null, elements: null }),
  });
  section.root.append(rowOf([as.label, aim.label, show]), news, result);
  for (const { control } of [norm, aim, as]) control.addEventListener("change", again);
  section.root.hidden = overview.grid !== null;
  paint();

  function asked(): MeshErrorAsked {
    const typed = Number(aim.control.value);
    if (aim.control.value.trim() === "" || !(typed > 0 && typed < 100)) throw new Error("The wanted error must be above 0 and below 100 %.");
    return { analysis: { kind: "mesh_error", norm: norm.control.value as Norm }, given: answers.given(), aim: typed };
  }

  function keyOf(): string {
    try {
      return JSON.stringify([asked(), as.control.value]);
    } catch {
      return "";
    }
  }

  /** Another constant, norm or aim is seen at once. */
  function again(): void {
    if (source && keyOf() !== drawnFor) draw(true);
  }

  function draw(isWanted: boolean): void {
    source = isWanted ? error() : null;
    drawnFor = keyOf();
    found = null;
    news.textContent = "";
    paint();
    options.drawInstead(source);
  }

  function error(): Instead {
    let last: { key: string; found: MeshErrorFound } | null = null;
    const numbers: Instead = {
      at: "element",
      async read(wanted) {
        try {
          const question = asked();
          const kind = as.control.value as "error" | "finer";
          const key = JSON.stringify([question, wanted.step]);
          const next = last?.key === key ? last.found : await shell.meshErrorStep(runId, version, question, wanted.step);
          last = { key, found: next };
          const bytes = await shell.meshErrorNumbers(runId, version, question, kind, wanted);
          if (!isClosed && source === numbers) {
            found = next;
            news.textContent = "";
            paint();
          }
          const words = kind === "error" ? { title: `Estimated error of the mesh: ${next.name}, by element`, unit: next.unit } : { title: `How many times finer the mesh should be for an error of ${next.aim} %`, unit: "" };
          return { bytes, words: { ...words, isSigned: false, notes: [wholeOf(next), ...next.doubts] } };
        } catch (problem) {
          if (!isClosed && source === numbers) {
            found = null;
            paint();
            news.textContent = messageOf(problem);
          }
          throw problem;
        }
      },
      async probe(wanted, place) {
        const [own, finer] = await shell.meshErrorAt(runId, version, asked(), wanted.step, place[0]!);
        if (own === null) return "it has no error, because it is eroded or has no usable shape or stress.";
        return `${found?.name ?? "norm of the error"} ${shortNumber(own)}${found?.unit ? ` ${found.unit}` : ""}; for the wanted error it should be ${shortNumber(finer)} times finer.`;
      },
      has: (step) => found?.steps.includes(step) ?? false,
    };
    return numbers;
  }

  const wholeOf = ({ relative }: MeshErrorFound): string => `Estimated error of the stress in the whole part: ${relative === null ? "no number" : `${shortNumber(relative)} %`}.`;

  function paint(): void {
    show.textContent = source ? "Show the field again" : "Show the error in this step";
    show.setAttribute("aria-pressed", String(source !== null));
    result.hidden = found === null;
    result.replaceChildren(...(found ? partsOf(found) : []));
  }

  function partsOf(now: MeshErrorFound): HTMLElement[] {
    const unit = now.unit ? ` ${now.unit}` : "";
    const text = document.createElement("p");
    text.setAttribute("data-mesh-error-summary", "");
    const whole = document.createElement("strong");
    whole.textContent = wholeOf(now);
    const hold = `Half of the squared error is in ${now.holders} of ${now.elements} elements, ${shortNumber(100 * now.holders_volume)} % of the volume.`;
    const hint = now.relative !== null && now.relative <= now.aim
      ? `This is below the wanted ${now.aim} %.`
      : `For ${now.aim} %, ${now.too_large} elements should be smaller, most of all around the places of the list.`;
    text.append(whole, ` The ${now.name} is ${shortNumber(now.error)}${unit}, that of the stress ${shortNumber(now.stress)}${unit}. ${hold} ${hint}`);
    const doubts = document.createElement("p");
    doubts.className = "nw-analysis__status nw-analysis__status--estimate";
    doubts.setAttribute("data-mesh-error-doubts", "");
    doubts.textContent = now.doubts.join(" ");
    const notes = document.createElement("p");
    notes.className = "nw-field__hint";
    notes.textContent = now.notes.join(" ");
    return [text, doubts, ...listOf(now.largest), notes];
  }

  return {
    root: section.root,
    refresh(): void {
      section.refresh();
      again();
    },
    letGo(numbers): void {
      if (source === numbers) return;
      source = null;
      found = null;
      paint();
    },
    close(): void {
      isClosed = true;
      section.close();
    },
  };
}
