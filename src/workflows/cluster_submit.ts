/**
 * Send a job to a cluster: what, where, the plan, and the click.
 *
 * The plan is what the cluster program says it would do. Any change of the form takes it away, and
 * the desktop shell submits only the plan that was shown last.
 */

import {
  filesText,
  jobName,
  namesText,
  resourceFields,
  resourceName,
  type ClusterShell,
  type JobSource,
  type Outcome,
  type Resources,
  type ShownPlan,
  type Target,
} from "../platform/cluster_client.ts";
import { formatBytes, messageOf } from "../platform/results_folder.ts";
import { createButton, createField, decorateControl } from "../ui/components.ts";

export interface ClusterDialogOptions {
  shell: ClusterShell;
  /** The open case, when it is saved. */
  casePath: string | null;
  caseName: string;
  /** The cluster that is chosen first. */
  target?: string;
  /** After each submission, whatever became of it. */
  onEnd?: () => void;
  /** A submission has begun. */
  onStart?: () => void;
}

export function openClusterDialog(options: ClusterDialogOptions): void {
  if (document.querySelector("[data-cluster-dialog]")) return;
  const { shell } = options;
  const returnFocus = document.activeElement;
  const dialog = document.createElement("dialog");
  dialog.className = "nw-settings-dialog nw-cluster-dialog";
  dialog.setAttribute("data-cluster-dialog", "");
  dialog.setAttribute("aria-labelledby", "nw-cluster-title");
  const title = document.createElement("h2");
  title.id = "nw-cluster-title";
  title.textContent = "Send a job to a cluster";
  const form = document.createElement("div");
  form.className = "nw-cluster-dialog__part";
  const planPlace = document.createElement("section");
  planPlace.className = "nw-cluster-dialog__part";
  planPlace.setAttribute("data-cluster-plan", "");
  planPlace.setAttribute("aria-label", "Plan");
  const message = document.createElement("p");
  message.className = "nw-settings-dialog__message";
  message.setAttribute("role", "alert");
  message.setAttribute("data-cluster-message", "");
  const progress = hint("");
  progress.setAttribute("role", "status");
  const close = createButton("Close", { size: "small", onClick: leave });
  close.setAttribute("data-cluster-action", "close");
  const stop = createButton("Stop", { size: "small", variant: "danger" });
  stop.setAttribute("data-cluster-action", "stop");
  stop.hidden = true;
  const showPlan = createButton("Show the plan", { size: "small", variant: "primary", onClick: () => void plan() });
  showPlan.setAttribute("data-cluster-action", "plan");
  const actions = row(stop, close, showPlan);
  actions.classList.add("nw-settings-dialog__actions--end");
  dialog.append(title, form, planPlace, message, progress, actions);
  document.body.appendChild(dialog);

  let targets: Target[] = [];
  let caseProblem: string | null = null;
  let folder: string | null = null;
  let isBusy = false;
  let isGone = false;
  /** Counts the changes of the form: a plan for an older one is not shown. */
  let edits = 0;

  const where = document.createElement("select");
  where.id = "nw-cluster-where";
  const what = document.createElement("select");
  what.id = "nw-cluster-what";
  const name = document.createElement("input");
  name.id = "nw-cluster-name";
  name.value = jobName(options.caseName);
  const command = lines("nw-cluster-command", 3);
  const fetched = lines("nw-cluster-fetch", 2);
  for (const control of [where, what, name]) decorateControl(control);
  const folderText = hint("No folder is chosen.");
  folderText.setAttribute("data-cluster-folder", "");
  const chooseFolder = createButton("Choose the folder…", { size: "small", onClick: () => void pickFolder() });
  chooseFolder.setAttribute("data-cluster-action", "folder");
  const reach = hint("");
  reach.setAttribute("role", "status");
  const check = createButton("Check the connection", { size: "small", onClick: () => void tryConnection() });
  check.setAttribute("data-cluster-action", "check");
  const ownFolder = document.createElement("div");
  ownFolder.className = "nw-cluster-dialog__part";
  ownFolder.append(
    hint("Studio sends this folder as it is, and does not check what is in it. Paths in its files have to be right on the cluster."),
    row(chooseFolder),
    folderText,
    createField(command, {
      label: "What runs on the cluster",
      hint: "The program and its arguments, one on each line. It starts in the copy of the folder. No shell reads it, so use a script in the folder for more than one command.",
    }),
    createField(fetched, {
      label: "Results to fetch later",
      hint: "Files and folders that the job makes, one on each line, as paths inside the folder. Nothing else can be fetched afterwards.",
    })
  );
  const backend = document.createElement("select");
  backend.id = "nw-cluster-backend";
  backend.append(new Option("Choose…", ""), ...["cpu", "cuda", "metal", "vulkan"].map((name) => new Option(name, name)));
  const processes = document.createElement("input");
  processes.id = "nw-cluster-processes";
  processes.type = "number";
  processes.min = "1";
  processes.step = "1";
  processes.placeholder = "1";
  const program = document.createElement("input");
  program.id = "nw-cluster-program";
  program.value = "numerixweave-capabilities";
  program.spellcheck = false;
  let isProgramWritten = false;
  program.addEventListener("input", () => {
    isProgramWritten = true;
  });
  for (const control of [backend, processes, program]) decorateControl(control);
  const ownCase = document.createElement("div");
  ownCase.className = "nw-cluster-dialog__part";
  ownCase.setAttribute("data-cluster-case", "");
  ownCase.append(
    hint(
      "NumerixWeave freezes the case as it is saved, in the folder \"frozen\" beside it, and packs it with all its input files. Unsaved changes are not in it."
    ),
    createField(backend, { label: "Runs on", hint: "The device on the cluster: cpu for processors, cuda for NVIDIA GPUs." }),
    createField(processes, { label: "Processes" }),
    createField(program, {
      label: "NumerixWeave on the cluster",
      hint: "The program numerixweave-capabilities there, or its full path when the job does not find it by its name. Studio remembers it for this cluster. It needs the version that froze the case.",
    })
  );
  const resourcePlace = document.createElement("div");
  resourcePlace.className = "nw-cluster-dialog__resources";
  let resources = new Map<string, HTMLInputElement>();

  function paintForm(): void {
    const isUnsaved = options.casePath === null;
    const whatHint = hint(caseProblem ?? (isUnsaved ? "To send the open case, save it first." : ""));
    whatHint.setAttribute("data-case-problem", "");
    whatHint.hidden = whatHint.textContent === "";
    form.replaceChildren(
      createField(where, { label: "Cluster" }),
      row(check),
      reach,
      createField(what, { label: "What to send" }),
      whatHint,
      ownFolder,
      ownCase,
      createField(name, { label: "Name of the job", hint: "Letters, digits, - and _." }),
      resourcePlace
    );
    paintSource();
  }

  /** Where NumerixWeave was for the last case on this cluster, unless the user has written something. */
  function proposeProgram(): void {
    if (isProgramWritten) return;
    program.value = targets.find((item) => item.name === where.value)?.nw_program ?? "numerixweave-capabilities";
  }

  function paintSource(): void {
    ownFolder.hidden = what.value === "case";
    ownCase.hidden = !ownFolder.hidden;
  }

  function paintResources(): void {
    const target = targets.find((item) => item.name === where.value);
    resources = new Map();
    const fields = target ? resourceFields(target.resources) : [];
    resourcePlace.replaceChildren(
      ...fields.map((field) => {
        const value = target?.resources[field] ?? null;
        const input = document.createElement("input");
        input.id = `nw-cluster-resource-${field}`;
        input.setAttribute("data-cluster-resource", field);
        const kind = target?.kinds[field] ?? (typeof value === "number" ? "number" : "text");
        input.type = kind;
        if (input.type === "number") input.step = "1";
        input.value = value === null ? "" : String(value);
        input.placeholder = "not set";
        decorateControl(input);
        if (field === "partition" && target && target.partitions.length > 0) {
          const list = document.createElement("datalist");
          list.id = `${input.id}-list`;
          list.append(...target.partitions.map((item) => new Option(item, item)));
          input.setAttribute("list", list.id);
          resources.set(field, input);
          const labelled = createField(input, { label: resourceName(field) });
          labelled.appendChild(list);
          return labelled;
        }
        resources.set(field, input);
        return createField(input, { label: resourceName(field) });
      })
    );
  }

  /** null when nothing is written. */
  function wholeNumber(input: HTMLInputElement, label: string): number | null {
    const text = input.value.trim();
    // A browser gives no text for a number that is not one.
    if (input.validity?.badInput || (text !== "" && !/^\d+$/.test(text))) throw new Error(`${label} has to be a whole number.`);
    return text === "" ? null : Number(text);
  }

  /** All fields as they are in the form. */
  function readResources(): Resources {
    const found: Resources = {};
    for (const [field, input] of resources) {
      const text = input.value.trim();
      if (input.type !== "number") {
        found[field] = text === "" ? null : text;
        continue;
      }
      found[field] = wholeNumber(input, resourceName(field));
    }
    return found;
  }

  function source(): JobSource {
    if (what.value === "case" && options.casePath !== null) {
      if (backend.value === "") throw new Error("Choose what the case runs on.");
      return {
        kind: "case",
        path: options.casePath,
        program: program.value.trim(),
        options: { backend: backend.value, processes: wholeNumber(processes, "Processes") },
      };
    }
    if (folder === null) throw new Error("Choose the folder that is sent.");
    return { kind: "folder", command: wordsOf(command), fetch: wordsOf(fetched) };
  }

  /** The plan is no longer what would be sent. */
  function forgetPlan(): void {
    edits += 1;
    planPlace.replaceChildren();
    showPlan.hidden = false;
    message.textContent = "";
  }

  function setBusy(text: string, canStop: boolean): void {
    isBusy = text !== "";
    progress.textContent = text;
    form.toggleAttribute("inert", isBusy);
    showPlan.disabled = isBusy || targets.length === 0;
    stop.hidden = !canStop;
    stop.disabled = false;
  }

  async function pickFolder(): Promise<void> {
    try {
      const picked = await shell.chooseFolder();
      if (picked === null) return;
      forgetPlan();
      folder = picked;
      folderText.textContent = picked;
    } catch (error) {
      message.textContent = messageOf(error);
    }
  }

  async function tryConnection(): Promise<void> {
    const target = where.value;
    check.disabled = true;
    reach.textContent = `Asking ${target}…`;
    let text = "";
    try {
      const { answers, message: said } = await shell.check(target);
      text = answers ? `${target} answers.` : `${target} does not answer: ${said ?? "no reason given"}`;
    } catch (error) {
      text = messageOf(error);
    }
    check.disabled = targets.length === 0;
    if (where.value === target) reach.textContent = text;
  }

  async function plan(): Promise<void> {
    if (isBusy) return;
    forgetPlan();
    const asked = edits;
    try {
      const inForm = readResources();
      const usual = targets.find((item) => item.name === where.value)?.resources ?? {};
      const changed = Object.entries(inForm).filter(([field, value]) => value !== (usual[field] ?? null));
      const wanted = { target: where.value, name: name.value.trim(), source: source(), resources: Object.fromEntries(changed) };
      const isCase = wanted.source.kind === "case";
      setBusy(`${isCase ? "Freezing and packing the case, then" : "Reading the files and"} making the plan. Nothing is sent.`, true);
      const shown = await shell.plan(wanted);
      if (asked === edits && !isGone) paintPlan(shown, inForm);
    } catch (error) {
      message.textContent = messageOf(error);
    } finally {
      setBusy("", false);
    }
  }

  function paintPlan(shown: ShownPlan, inForm: Resources): void {
    const { plan, held, packed } = shown;
    const applied = plan.resources ?? inForm;
    const heading = document.createElement("h3");
    heading.textContent = "The plan";
    const facts = document.createElement("dl");
    const fact = (label: string, value: string): void => {
      const term = document.createElement("dt");
      term.textContent = label;
      const text = document.createElement("dd");
      text.textContent = value;
      facts.append(term, text);
    };
    fact("Cluster", plan.target);
    fact("Name", plan.name);
    const values = (from: Resources): string =>
      resourceFields(from)
        .filter((field) => from[field] !== null)
        .map((field) => `${resourceName(field)}: ${from[field]}`)
        .join(", ") || "nothing";
    fact("In the form", `${values(inForm)}.${plan.resources ? "" : " The job file below decides."}`);
    const other = resourceFields(applied).filter((field) => applied[field] !== (inForm[field] ?? null));
    if (plan.resources) {
      fact("The job file asks for", `${values(applied)}.`);
      if (other.length > 0) {
        const shownValue = (value: Resources[string] | undefined): string => (value === null || value === undefined ? "not set" : String(value));
        const list = other.map((field) => `${resourceName(field)}: ${shownValue(applied[field])} instead of ${shownValue(inForm[field])}`);
        fact("Not as in the form", `${list.join(", ")}. The cluster program sets this for the job.`);
      }
    }
    if (packed) {
      const { backend, processes } = packed.options;
      fact("Case", `${packed.title} (${packed.application} ${packed.version})`);
      fact("Frozen as", packed.lock);
      fact("Digest of the case", packed.digest);
      fact("Runs on", `${backend}, ${processes ?? 1} ${(processes ?? 1) === 1 ? "process" : "processes"}`);
    }
    fact("Runs", shown.command.map(quoted).join(" "));
    fact("Sends", `${filesText(plan)}, from ${shown.folder}`);
    if (held.largest.length > 0) {
      fact("Largest files", held.largest.map((file) => `${file.path} (${formatBytes(file.bytes)})`).join(", "));
    }
    fact("To", plan.run_folder);
    fact("Results to fetch", plan.fetch.join(", ") || "none: nothing can be fetched later");
    const notes: string[] = [];
    const left = held.files - plan.files;
    if (left > 0) {
      const named = plan.left_out?.files === left && plan.left_out.names.length > 0 ? plan.left_out : null;
      const which = named ? `: ${namesText(named.names, named.entries)}. It leaves out` : ", because the cluster program leaves out";
      notes.push(
        `${left.toLocaleString("en")} of ${held.files.toLocaleString("en")} files in the folder are not sent${which} ${plan.exclude.join(", ") || "some files"}. Make sure that the job does not need them.`
      );
    }
    if (held.links > 0) {
      notes.push(`The folder has ${held.links} ${held.links === 1 ? "link" : "links"}. What a link points to outside of the folder is not on the cluster.`);
    }
    if (packed) {
      const gpus = applied["gpus"];
      const hasGpu = typeof gpus === "number" ? gpus > 0 : gpus !== null && gpus !== undefined;
      if (packed.options.backend === "cuda" && gpus !== undefined && !hasGpu) notes.push("The case runs on cuda, but the job asks for no GPU.");
      if (packed.options.backend === "cpu" && hasGpu) notes.push("The case runs on cpu, so the GPUs of the job stay idle.");
      notes.push(
        `Your click also writes the approval of this one run, the file approval.json, which is sent with the case. Without it NumerixWeave starts nothing, and it is good for one start.`,
        `The lock file in the packed case shows names of folders of this computer, such as that of ${packed.lock}.`,
        ...(startsAgain(plan.script)
          ? ["The job file does not forbid the scheduler to start the job again, for example after a node has failed. The second start is refused, because an approval is good for one, and the state of the job then hides how the first one ended."]
          : []),
        ...packed.warnings.map((text) => `The check of the case says: ${text}`),
        ...packed.differences.map((text) => `Not as it was when the case was frozen: ${text}`)
      );
    }
    const script = document.createElement("pre");
    script.className = "nw-runs__log";
    script.tabIndex = 0;
    script.setAttribute("aria-label", "Job file");
    script.setAttribute("data-cluster-script", "");
    script.textContent = plan.script;
    const submit = createButton(`Submit this job to ${plan.target}`, {
      variant: "primary",
      onClick: () => void send(shown, submit),
    });
    submit.setAttribute("data-cluster-action", "submit");
    planPlace.replaceChildren(
      heading,
      facts,
      ...notes.map((text) => {
        const note = hint(text);
        note.setAttribute("data-cluster-note", "");
        return note;
      }),
      hint("The job file as it will be submitted. Names between @ signs are filled in on the cluster."),
      script,
      submit
    );
    showPlan.hidden = true;
    submit.scrollIntoView?.({ block: "nearest" });
  }

  async function send(shown: ShownPlan, submit: HTMLButtonElement): Promise<void> {
    if (isBusy) return;
    submit.disabled = true;
    message.textContent = "";
    setBusy("Sending the files and submitting. You can close this window: the page \"Runs\" shows what becomes of it.", true);
    options.onStart?.();
    let outcome: Outcome;
    try {
      outcome = await shell.submit(shown.plan.digest);
    } catch (error) {
      forgetPlan();
      message.textContent = messageOf(error);
      options.onEnd?.();
      return;
    } finally {
      setBusy("", false);
    }
    forgetPlan();
    if (outcome.end === "submitted") {
      progress.textContent = `Submitted to ${outcome.job.target} as job ${outcome.job.job_id || "(number not known)"}. Follow it on the page "Runs".`;
    } else if (outcome.end === "refused") {
      message.textContent = `Nothing was submitted. ${outcome.message}`;
    } else {
      message.textContent = `There may be a job or not: ${outcome.message} The page "Runs" lists this submission. Ask again there; that never makes a second job.`;
    }
    options.onEnd?.();
  }

  function leave(): void {
    if (isGone) return;
    isGone = true;
    dialog.remove();
    // A plan can be left; a submission goes on.
    if (returnFocus instanceof HTMLElement && returnFocus.isConnected) returnFocus.focus();
  }

  stop.addEventListener("click", () => {
    stop.disabled = true;
    progress.textContent = "Stopping…";
    shell.stopSending().catch((error: unknown) => {
      message.textContent = messageOf(error);
    });
  });
  form.addEventListener("input", forgetPlan);
  where.addEventListener("change", () => {
    forgetPlan();
    reach.textContent = "";
    proposeProgram();
    paintResources();
  });
  what.addEventListener("change", () => {
    forgetPlan();
    paintSource();
  });
  dialog.addEventListener("cancel", (event) => {
    event.preventDefault();
    leave();
  });

  if (typeof dialog.showModal === "function") dialog.showModal();
  else dialog.setAttribute("open", "");
  setBusy("Reading the clusters…", false);
  Promise.all([shell.caseProblem().catch(messageOf), shell.targets()])
    .then(([problem, found]) => {
      targets = found;
      caseProblem = problem;
      where.replaceChildren(...found.map(({ name }) => new Option(name, name)));
      where.value = (found.find((item) => item.name === options.target) ?? found.find((item) => item.is_default) ?? found[0])?.name ?? "";
      if (caseProblem === null && options.casePath !== null) what.add(new Option("The open case, as it is saved", "case"));
      what.add(new Option("A folder that you have prepared", "folder"));
      paintForm();
      proposeProgram();
      paintResources();
      if (found.length === 0) message.textContent = "The cluster program knows no cluster.";
    })
    .catch((error: unknown) => {
      message.textContent = messageOf(error);
    })
    .finally(() => setBusy("", false));
}

function lines(id: string, rows: number): HTMLTextAreaElement {
  const area = document.createElement("textarea");
  area.id = id;
  area.rows = rows;
  area.spellcheck = false;
  decorateControl(area);
  return area;
}

/** The schedulers that start a job again by themselves have an order against it. */
function startsAgain(script: string): boolean {
  if (/^#SBATCH\s/m.test(script)) return !/^#SBATCH\s(?:.*\s)?--no-requeue(?:\s|$)/m.test(script);
  if (/^#PBS\s/m.test(script)) return !/^#PBS\s(?:.*\s)?-r\s*n(?:\s|$)/m.test(script);
  return false;
}

/** Spaces at the ends of a word are more often a slip than meant. */
function wordsOf(area: HTMLTextAreaElement): string[] {
  return area.value.split("\n").map((line) => line.trim()).filter((line) => line !== "");
}

/** Shows where a word begins and ends. */
function quoted(word: string): string {
  return /^[\w./:@%+=,-]+$/.test(word) ? word : `'${word}'`;
}

function hint(text: string): HTMLParagraphElement {
  const node = document.createElement("p");
  node.className = "nw-field__hint";
  node.textContent = text;
  return node;
}

function row(...items: HTMLElement[]): HTMLElement {
  const node = document.createElement("div");
  node.className = "nw-settings-dialog__actions";
  node.append(...items);
  return node;
}
