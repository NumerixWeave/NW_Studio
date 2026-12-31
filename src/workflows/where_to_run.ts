/** The choice between this computer and a cluster, above the run options. */

import { getClusters, onClusterSettings, type Target } from "../platform/cluster_client.ts";
import { messageOf } from "../platform/results_folder.ts";
import { createButton, createField, createSelect } from "../ui/components.ts";
import { openClusterDialog } from "./cluster_submit.ts";

/**
 * Nothing is shown while no cluster program is chosen in the settings. `onChange` says whether the run
 * stays on this computer. Gives back what ends it.
 */
export function mountWhereToRun(host: HTMLElement, id: string, onChange: (isHere: boolean) => void): () => void {
  const clusters = getClusters();
  if (!clusters) return () => undefined;
  const root = document.createElement("section");
  root.className = "nw-run-options";
  root.setAttribute("data-where-to-run", "");
  root.setAttribute("aria-label", "Where to run");
  root.hidden = true;
  host.appendChild(root);
  let generation = 0;
  let chosen = "";

  function paint(targets: readonly Target[], caseProblem: string | null, problem: string): void {
    const select = createSelect({
      id,
      value: chosen,
      options: [{ label: "This computer", value: "" }, ...targets.map(({ name }) => ({ label: `Cluster ${name}`, value: name }))],
    });
    select.setAttribute("data-where", "");
    const about = document.createElement("p");
    about.className = "nw-field__hint";
    about.setAttribute("data-where-about", "");
    const send = createButton("", {
      variant: "primary",
      onClick: () => {
        const { name, path } = clusters!.currentCase();
        openClusterDialog({ shell: clusters!.shell, casePath: path, caseName: name, target: chosen });
      },
    });
    send.setAttribute("data-where-send", "");
    const show = (): void => {
      chosen = select.value;
      const isHere = chosen === "";
      send.hidden = isHere;
      const isUnsaved = clusters!.currentCase().path === null;
      if (isHere) about.textContent = problem;
      else about.textContent = caseProblem ?? (isUnsaved ? "Save the case first: what is saved is sent." : "What is saved is sent. You see the plan before anything is submitted.");
      send.textContent = caseProblem === null ? "Plan the job…" : "Send a prepared folder…";
      onChange(isHere);
    };
    select.addEventListener("change", show);
    root.replaceChildren(createField(select, { label: "Where to run" }), about, send);
    root.hidden = false;
    show();
  }

  async function load(): Promise<void> {
    const token = ++generation;
    const { shell } = clusters!;
    const settings = await shell.settings();
    if (token !== generation) return;
    if (settings.program === null) {
      chosen = "";
      root.hidden = true;
      onChange(true);
      return;
    }
    let targets: Target[] = [];
    let caseProblem: string | null = null;
    let problem = "";
    try {
      [targets, caseProblem] = await Promise.all([shell.targets(), shell.caseProblem()]);
    } catch (error) {
      problem = `The clusters are not known: ${messageOf(error)}`;
    }
    if (token !== generation) return;
    if (!targets.some(({ name }) => name === chosen)) chosen = "";
    paint(targets, caseProblem, problem);
  }

  const start = (): void => {
    load().catch((error: unknown) => console.warn("[where_to_run] the cluster settings were not read:", error));
  };
  const stop = onClusterSettings(start);
  start();
  return () => {
    generation += 1;
    stop();
    root.remove();
  };
}
