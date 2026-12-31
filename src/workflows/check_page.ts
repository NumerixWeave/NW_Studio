/** The page that says whether the open case can run, and what to do when it cannot. */

import type { CaseCheck, CaseFinding } from "../platform/api.generated.ts";
import { groupsOf, studyNote, type CaseCheckController } from "../platform/case_check.ts";
import type { JsonPatchOp } from "../platform/document_store.ts";
import { optionsText } from "../platform/run_history.ts";
import { readable } from "../platform/value_summary.ts";
import { OPT_IN_FIELD } from "../schema/experimental.ts";

/** What the shell does for the page. */
export interface CheckPageTools {
  /** Where a field is, in the words of the guided pages. */
  placeOf: (pointer: string) => string;
  goToField: (pointer: string) => void;
  showRunOptions: () => void;
  patch: (ops: JsonPatchOp[]) => void;
}

export interface CheckPageOptions extends CheckPageTools {
  controller: CaseCheckController;
  onRun: () => void;
  /** Whether a file is in the folder of the open case or below it. */
  isBesideCase: (path: string) => boolean;
  /** Let the service read a folder; it restarts. */
  onAllowFolder: (folder: string) => void;
}

const ALLOW_FOLDER = "Allow this folder";

export interface CheckPage {
  /** Check the case, unless there is an answer from just before. */
  refresh(): void;
  /** The case was edited. */
  changed(): void;
  destroy(): void;
}

export function mountCheckPage(host: HTMLElement, options: CheckPageOptions): CheckPage {
  const { controller } = options;
  const root = document.createElement("section");
  root.className = "nw-check";
  root.setAttribute("data-check-page", "");
  // One head for the life of the page, so that screen readers announce each change of it.
  const head = element("div", "nw-check__head");
  head.setAttribute("role", "status");
  const title = element("h1");
  title.tabIndex = -1;
  const text = element("p");
  head.append(title, text);
  const body = element("div", "nw-check__main");
  const main = element("div", "nw-check__main-column");
  main.append(head, body);
  root.append(main);
  host.replaceChildren(root);

  function paint(): void {
    const active = document.activeElement;
    const focused = active !== null && root.contains(active) ? active.getAttribute("data-check-action") : undefined;
    draw();
    if (focused === undefined) return;
    const same = focused === null ? null : root.querySelector<HTMLButtonElement>(`[data-check-action="${focused}"]`);
    (same && !same.disabled ? same : title).focus({ preventScroll: true });
  }

  function draw(): void {
    const { status, check, error, folder } = controller.getState();
    const outdated = status === "done" && !controller.isCurrent();
    root.dataset["status"] = outdated ? "outdated" : status;
    body.replaceChildren();
    root.querySelector(".nw-check__side")?.remove();
    if (status === "none" || status === "checking") {
      title.textContent = "Checking the case…";
      text.textContent = "Studio compares the settings, the files and the mesh. A large mesh takes a while.";
      return;
    }
    const again = button("Check again", "again", () => void controller.run());
    if (status === "failed" || check === null) {
      title.textContent = "The case could not be checked";
      text.textContent = error;
      if (folder !== "") body.appendChild(button(ALLOW_FOLDER, "folder", () => options.onAllowFolder(folder)));
      body.appendChild(again);
      return;
    }
    const groups = groupsOf(check);
    title.textContent = check.ready ? "This case can run" : "This case cannot run yet";
    text.textContent = outdated ? "You have changed the case since this check." : summary(check);
    if (outdated) body.appendChild(again);
    for (const group of groups) {
      const section = element("section", "nw-check__group");
      section.setAttribute("data-check-group", group.id);
      const heading = element("h2");
      heading.textContent = group.title;
      const list = element("ul");
      for (const finding of group.findings) list.appendChild(renderFinding(finding, outdated));
      section.append(heading, list);
      body.appendChild(section);
    }
    root.appendChild(renderSide(check, outdated, again));
  }

  function renderFinding(finding: CaseFinding, outdated: boolean): HTMLElement {
    const item = element("li");
    item.setAttribute("data-finding", finding.code);
    const words = element("div");
    const message = element("strong");
    message.textContent = finding.message;
    const place = element("small");
    const pointer = finding.pointer ?? "";
    const aboutOptions = finding.scope === "run_options";
    place.textContent = aboutOptions ? `Run options${pointer === "" ? "" : `: ${readable(pointer.slice(1))}`}` : pointer === "" ? "Whole case" : options.placeOf(pointer);
    words.append(message, place);
    item.appendChild(words);
    // A service before protocol 1.4 has no such field.
    if (finding.folder) item.appendChild(button(ALLOW_FOLDER, "folder", () => options.onAllowFolder(finding.folder)));
    const action = actionFor(finding, aboutOptions, pointer);
    if (action) {
      const [label, id, act, edits] = action;
      const control = button(label, id, act);
      // A proposal was made for the case as it was.
      control.disabled = edits && outdated;
      item.appendChild(control);
    }
    return item;
  }

  function actionFor(
    finding: CaseFinding,
    aboutOptions: boolean,
    pointer: string
  ): [label: string, id: string, act: () => void, edits: boolean] | null {
    if (aboutOptions) return ["Go to the run options", "options", options.showRunOptions, false];
    if (finding.level === "ask") {
      const allow: JsonPatchOp[] = [{ op: "add", path: `/${OPT_IN_FIELD}`, value: true }];
      return ["Allow it for this case", "allow", () => change(allow), true];
    }
    const patch = (finding.patch ?? []) as JsonPatchOp[];
    if (patch.length > 0) return ["Apply this change", "apply", () => change(patch), true];
    return pointer === "" ? null : ["Go to the field", "field", () => options.goToField(pointer), false];
  }

  function change(ops: JsonPatchOp[]): void {
    options.patch(ops);
    void controller.run();
  }

  function renderSide(check: CaseCheck, outdated: boolean, again: HTMLElement): HTMLElement {
    const side = element("aside", "nw-check__side");
    const files = element("h2");
    files.textContent = "Files this case reads";
    side.appendChild(files);
    const inputs = check.inputs ?? [];
    if (inputs.length === 0) {
      const none = element("p");
      none.textContent = check.valid ? "None." : "Not looked at yet, because the case is not complete.";
      side.appendChild(none);
    } else {
      const list = element("ul");
      for (const input of inputs) {
        const item = element("li");
        item.title = input.resolved;
        const name = element("strong");
        name.textContent = input.authored;
        const found = element("span");
        // The service also looks in the NumerixWeave folder, where a file of the same name can lie.
        const elsewhere = input.exists && input.resolved !== input.authored && !options.isBesideCase(input.resolved);
        if (!input.exists) found.textContent = `Missing. Expected ${input.resolved}`;
        else found.textContent = elsewhere ? `Found at ${input.resolved}` : "Found";
        if (elsewhere) item.setAttribute("data-input-elsewhere", "");
        item.append(name, found);
        list.appendChild(item);
      }
      side.appendChild(list);
    }
    const run = element("h2");
    run.textContent = "Checked for this run";
    const chosen = element("p");
    chosen.textContent = optionsText(controller.getState().options);
    const limits = element("small");
    limits.textContent =
      "The check says whether the case is complete and can run. It does not say whether the physics is right.";
    side.append(run, chosen);
    const study = studyNote(check);
    if (study !== "") {
      const note = element("small");
      note.textContent = study;
      side.appendChild(note);
    }
    side.appendChild(limits);
    if (check.ready && !outdated) side.appendChild(button("Run this case", "run", options.onRun, "primary"));
    if (!outdated) side.appendChild(again);
    return side;
  }

  const stop = controller.subscribe(paint);
  paint();
  return {
    refresh() {
      paint();
      void controller.ensure();
    },
    changed() {
      if (controller.getState().status === "done") paint();
    },
    destroy() {
      stop();
      root.remove();
    },
  };
}

function summary(check: CaseCheck): string {
  const count = Object.fromEntries(groupsOf(check).map((group) => [group.id, group.findings.length]));
  const fix = count["fix"] ?? 0;
  const decide = count["decide"] ?? 0;
  const know = count["know"] ?? 0;
  if (check.ready) {
    return know === 0 ? "Nothing to add." : `${know === 1 ? "One note" : `${know} notes`} for you. Notes do not stop a run.`;
  }
  return [
    fix > 0 ? `${fix === 1 ? "One thing" : `${fix} things`} must be fixed.` : "",
    decide > 0 ? `${decide === 1 ? "One thing needs" : `${decide} things need`} your decision.` : "",
  ].filter((part) => part !== "").join(" ");
}

function element<K extends keyof HTMLElementTagNameMap>(tag: K, className = ""): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className !== "") node.className = className;
  return node;
}

function button(label: string, id: string, act: () => void, tone = "secondary"): HTMLButtonElement {
  const control = element("button", `nw-button nw-button--${tone} nw-button--small`);
  control.type = "button";
  control.textContent = label;
  control.setAttribute("data-check-action", id);
  control.addEventListener("click", act);
  return control;
}
