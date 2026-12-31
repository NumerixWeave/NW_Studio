/**
 * Jobs of the clusters on the page "Runs": the list, the chosen job, its log, and fetching its results.
 *
 * Clusters are asked for news only while the page is in sight, one job after the other, and less often
 * when one does not answer. What is shown always has the time of the last answer.
 */

import {
  filesText,
  isOver,
  jobState,
  onClusterSettings,
  lookText,
  namesText,
  timeText,
  type ClusterShell,
  type Elsewhere,
  type Ended,
  type FetchOffer,
  type Job,
  type Jobs,
  type OpenSubmission,
  type Sending,
  type Take,
} from "../platform/cluster_client.ts";
import { startedText } from "../platform/run_history.ts";
import { formatBytes, messageOf } from "../platform/results_folder.ts";
import { createButton, createField, decorateControl } from "../ui/components.ts";
import { askConfirmation } from "../ui/confirm_dialog.ts";
import { openClusterDialog } from "./cluster_submit.ts";

const PACE = 60_000;
const SLOWEST = 600_000;
/** How often the progress of a fetch is read, on this computer only. */
const PROGRESS = 1000;
/** Older jobs without a known end are asked for only when they are chosen. */
const RECENT = 30 * 24 * 3600 * 1000;
const PAGE = 30;
/** Jobs that a note names. */
const NAMED = 10;
const GB = 1e9;
/** A first limit for a fetch whose size nobody knows. */
const USUAL_GB = 20;

export interface ClusterJobsOptions {
  shell: ClusterShell;
  /** Where the chosen job is shown. The page empties it for a run. */
  detail: HTMLElement;
  currentCase: () => { name: string; path: string | null };
  /** A job was chosen, so no run is. */
  onSelect: () => void;
  /** Show a run in the results folder. */
  openRun: (runId: string) => void;
}

export interface ClusterJobs {
  element: HTMLElement;
  refresh(): Promise<void>;
  isSelected(): boolean;
  /** A run was chosen instead. */
  deselect(): void;
  destroy(): void;
}

/** The parts of the shown job that outlive news about it. */
interface Panel {
  id: string;
  facts: HTMLElement;
  message: HTMLElement;
  /** Asks again about a job without a number. */
  again: HTMLElement;
  look: HTMLButtonElement;
  cancel: HTMLButtonElement;
}

export function mountClusterJobs(options: ClusterJobsOptions): ClusterJobs {
  const { shell, detail } = options;
  const root = document.createElement("section");
  root.setAttribute("data-cluster-jobs", "");
  root.hidden = true;
  const title = document.createElement("h2");
  title.textContent = "Jobs on clusters";
  const send = createButton("Send a job to a cluster…", { size: "small", onClick: openDialog });
  send.setAttribute("data-cluster-send", "");
  const lookNow = createButton("Look now", { size: "small", variant: "quiet", onClick: () => void look(true) });
  lookNow.setAttribute("data-cluster-look", "");
  const pace = document.createElement("p");
  pace.className = "nw-field__hint";
  pace.textContent = "While this page is open, Studio asks the clusters once a minute about jobs that have not ended.";
  const status = document.createElement("p");
  status.className = "nw-runs__status";
  status.setAttribute("role", "status");
  status.setAttribute("data-cluster-news", "");
  const waiting = document.createElement("ul");
  const list = document.createElement("ul");
  const more = createButton("Show more jobs", {
    size: "small",
    variant: "quiet",
    onClick: () => {
      shown += PAGE;
      paintList();
    },
  });
  const elsewhere = document.createElement("div");
  elsewhere.setAttribute("data-jobs-elsewhere", "");
  root.append(title, send, waiting, list, more, elsewhere, lookNow, pace, status);

  let found: Jobs = { jobs: [], open: [], left_out: 0, problem: null, sending: null, fetching: null, ended: [], elsewhere: [] };
  /** Why the last look at a job gave nothing. */
  const problems = new Map<string, string>();
  let selected: string | null = null;
  let panel: Panel | null = null;
  let shown = PAGE;
  let generation = 0;
  let isGone = false;
  let isLooking = false;
  let wait = PACE;
  let lookedAt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let progressTimer: ReturnType<typeof setTimeout> | undefined;

  function openDialog(): void {
    const { name, path } = options.currentCase();
    openClusterDialog({ shell, casePath: path, caseName: name, onEnd: () => void refresh(), onStart: () => setTimeout(() => void refresh(), PROGRESS) });
  }

  function isInSight(): boolean {
    return !isGone && root.isConnected && root.closest("[hidden]") === null && document.visibilityState !== "hidden";
  }

  async function refresh(): Promise<void> {
    const token = ++generation;
    try {
      const [settings, next] = await Promise.all([shell.settings(), shell.jobs()]);
      if (token !== generation || isGone) return;
      const isEmpty = next.open.length + next.ended.length + next.elsewhere.length === 0 && next.sending === null;
      root.hidden = isEmpty && settings.program === null;
      found = next;
    } catch (error) {
      if (token !== generation || isGone) return;
      root.hidden = false;
      found = { ...found, problem: messageOf(error) };
    }
    if (root.hidden) return;
    paint();
    if (found.fetching || found.sending) followProgress();
    // A new job does not wait for the next round.
    const isNew = found.jobs.some((job) => isDue(job) && job.last === null && !problems.has(job.id));
    if (isNew || Date.now() - lookedAt >= wait) void look(false);
    else schedule();
  }

  function isDue(job: Job): boolean {
    // The program answers nothing about a job that it does not list.
    if (job.is_missing || job.is_unsure || (job.last && isOver(job.last.state))) return false;
    return job.id === selected || (job.is_own && !(Date.now() - Date.parse(job.submitted_at) > RECENT));
  }

  function schedule(): void {
    clearTimeout(timer);
    if (isGone) return;
    timer = setTimeout(() => {
      // Out of sight nothing is asked, and the next opening of the page begins again.
      if (isInSight()) void look(false);
      else schedule();
    }, Math.max(1000, wait - (Date.now() - lookedAt)));
  }

  /** One round. After one job of a cluster gave no answer, its others wait for the next round. */
  async function look(isAsked: boolean): Promise<void> {
    if (isLooking || isGone || (!isAsked && !isInSight())) return;
    isLooking = true;
    lookNow.disabled = true;
    const silent = new Set<string>();
    const due = found.jobs.filter(isDue);
    try {
      for (const { id, target } of due) {
        if (silent.has(target)) {
          problems.set(id, problems.get(id) ?? `${target} did not answer about another job.`);
          continue;
        }
        if (!isInSight()) break;
        if (!(await lookAt(id))) silent.add(target);
      }
    } finally {
      isLooking = false;
      lookNow.disabled = false;
      lookedAt = Date.now();
      wait = silent.size > 0 ? Math.min(wait * 2, SLOWEST) : PACE;
      if (isAsked) wait = Math.min(wait, 2 * PACE);
      if (!isGone) paint();
      schedule();
    }
  }

  /** False when the cluster did not answer at all. */
  async function lookAt(id: string): Promise<boolean> {
    let isAnswered = true;
    try {
      const { seen, problem, is_silent } = await shell.look(id);
      isAnswered = !is_silent;
      if (problem !== null) problems.set(id, problem);
      else problems.delete(id);
      if (seen) found = { ...found, jobs: found.jobs.map((job) => (job.id === id ? { ...job, ...seen } : job)) };
    } catch (error) {
      problems.set(id, messageOf(error));
    }
    if (!isGone) paint();
    return isAnswered;
  }

  function paint(): void {
    const notes = [
      found.problem ?? "",
      found.left_out > 0 ? `${found.left_out} entries of the cluster program were not usable and are left out.` : "",
      found.jobs.length === 0 && !found.problem ? "No job yet." : "",
    ];
    status.textContent = notes.filter((note) => note !== "").join(" ");
    const { sending } = found;
    const open = found.open.filter((item) => item.key !== sending?.key);
    waiting.replaceChildren(...(sending ? [sendingItem(sending)] : []), ...open.map(openItem), ...found.ended.map(endedItem));
    waiting.hidden = waiting.childElementCount === 0;
    elsewhere.replaceChildren(...found.elsewhere.map(elsewhereNote));
    paintList();
    if (selected !== null) paintSelected();
  }

  function paintList(): void {
    const focused = document.activeElement?.getAttribute("data-job-id");
    list.replaceChildren(
      ...found.jobs.slice(0, shown).map((job) => {
        const item = document.createElement("li");
        const button = document.createElement("button");
        button.type = "button";
        button.setAttribute("data-job-id", job.id);
        button.setAttribute("aria-pressed", String(job.id === selected));
        const name = document.createElement("strong");
        name.textContent = job.name || job.id;
        const place = document.createElement("span");
        place.textContent = `${job.target} · ${timeText(job.submitted_at)}`;
        const { text, tone } = jobState(job, problems.get(job.id));
        const mark = document.createElement("span");
        mark.className = "nw-runs__state";
        mark.dataset["tone"] = tone;
        mark.textContent = text;
        const when = document.createElement("span");
        when.textContent = job.last ? `Last look: ${lookText(job, problems.get(job.id))}` : "";
        button.append(name, place, mark, when);
        button.addEventListener("click", () => select(job.id));
        item.appendChild(button);
        return item;
      })
    );
    more.hidden = found.jobs.length <= shown;
    if (focused) [...list.querySelectorAll<HTMLElement>("[data-job-id]")].find((item) => item.getAttribute("data-job-id") === focused)?.focus({ preventScroll: true });
  }

  function offerItem(heading: string, text: string): HTMLElement {
    const item = document.createElement("li");
    item.className = "nw-runs__offer";
    const name = document.createElement("strong");
    name.textContent = heading;
    item.append(name, line(text));
    return item;
  }

  function sendingItem(sending: Sending): HTMLElement {
    const item = offerItem(
      `${sending.name} to ${sending.target}, ${startedText(sending.since_ms)}`,
      "Studio is sending the files and submitting…"
    );
    item.setAttribute("data-sending", "");
    const stop = createButton("Stop", { size: "small", onClick: () => void act(() => shell.stopSending(), stop) });
    item.append(stop);
    return item;
  }

  /** A click that made no job. */
  function endedItem(ended: Ended): HTMLElement {
    const item = offerItem(`${ended.name} to ${ended.target}, ${startedText(ended.ended_ms)}`, ended.message);
    item.setAttribute("data-ended", ended.key);
    const dismiss = createButton("Dismiss", { size: "small", onClick: () => void act(() => shell.dismiss(ended.key), dismiss) });
    dismiss.setAttribute("data-dismiss", "");
    item.append(dismiss);
    return item;
  }

  function elsewhereNote({ program, words, folder, jobs }: Elsewhere): HTMLElement {
    const names = jobs.slice(0, NAMED).join(", ") + (jobs.length > NAMED ? " and others" : "");
    const count = jobs.length === 1 ? "One job is" : `${jobs.length} jobs are`;
    return line(
      `${count} not listed, because only another cluster program or start folder knows of it: ${names}. To follow them, set in "Settings": ${[program, ...words].join(" ")}, started in ${folder ?? 'a folder of Studio, with the button "Start in a folder of Studio"'}.`
    );
  }

  /** A submission that may have made a job. */
  function openItem(open: OpenSubmission): HTMLElement {
    const item = offerItem(
      `${open.name} to ${open.target}, ${startedText(open.clicked_ms)}`,
      `Not settled: there may be a job or not. ${open.message} "Ask again" looks for the job. If there surely is none, it submits what you agreed to then. It never makes a second job.`
    );
    item.setAttribute("data-open-submission", open.key);
    const aside = createButton("Set aside", {
      size: "small",
      onClick: () => {
        const question = "A job of this submission may be running on the cluster. When you set it aside, Studio forgets it: you cannot follow, cancel or fetch it here, and submitting again can make a second job. Use \"Ask again\" first, and look on the cluster yourself. Set it aside?";
        void askConfirmation(question, "Set aside").then((yes) => {
          if (yes) void act(() => shell.setAside(open.key), aside);
        });
      },
    });
    aside.setAttribute("data-set-aside", "");
    aside.disabled = found.sending !== null;
    item.append(askAgainButton(open), aside);
    return item;
  }

  function askAgainButton({ key }: OpenSubmission): HTMLButtonElement {
    const again = createButton("Ask again", {
      size: "small",
      variant: "primary",
      onClick: () => {
        void act(() => shell.askAgain(key), again);
        // The files may have to be sent, so there is something to follow and to stop.
        setTimeout(() => void refresh(), PROGRESS);
      },
    });
    again.setAttribute("data-ask-again", "");
    again.disabled = found.sending !== null;
    return again;
  }

  /** The click that a job without a number comes from. The program does not name it, so it is the one that is not settled and fits. */
  function submissionOf(job: Job): OpenSubmission | undefined {
    if (!job.is_unsure) return undefined;
    // The time of a job may have whole seconds only.
    const isLater = ({ clicked_ms }: OpenSubmission): boolean => Date.parse(job.submitted_at) + 1000 > clicked_ms;
    return found.open.find((open) => open.target === job.target && open.name === job.name && isLater(open));
  }

  async function act(work: () => Promise<unknown>, button: HTMLButtonElement): Promise<void> {
    button.disabled = true;
    let problem = "";
    try {
      await work();
    } catch (error) {
      problem = messageOf(error);
    }
    if (isGone) return;
    await refresh();
    if (problem !== "") status.textContent = problem;
  }

  function select(id: string): void {
    options.onSelect();
    selected = id;
    panel = null;
    paintList();
    paintSelected();
    const job = found.jobs.find((item) => item.id === id);
    if (job && !job.is_unsure && !(job.last && isOver(job.last.state)) && !isLooking) void lookAt(id);
  }

  function paintSelected(): void {
    const job = found.jobs.find((item) => item.id === selected);
    if (!job) {
      detail.replaceChildren();
      selected = null;
      panel = null;
      return;
    }
    if (panel?.id !== job.id) panel = buildPanel(job);
    const facts: [string, string][] = [
      ["State", jobState(job, problems.get(job.id)).text],
      ["Last look", lookText(job, problems.get(job.id))],
      ["Cluster", job.target],
      ["Job number", job.job_id || "not known"],
      ["Submitted", `${timeText(job.submitted_at)}${job.is_own ? "" : ", not from this Studio"}`],
      ["Started", timeText(job.last?.started_at ?? null)],
      ["Ended", timeText(job.last?.ended_at ?? null)],
      ["Folder there", job.run_folder || "not known"],
    ];
    const items = facts.flatMap(([name, value]) => {
      const term = document.createElement("dt");
      term.textContent = name;
      const text = document.createElement("dd");
      text.textContent = value;
      return [term, text];
    });
    if (job.fetched.length > 0) {
      const term = document.createElement("dt");
      term.textContent = "Fetched";
      const text = document.createElement("dd");
      text.append(
        ...job.fetched.map((run) => {
          const button = createButton(`Show the run ${run}`, { size: "small", onClick: () => options.openRun(run) });
          button.setAttribute("data-open-fetched", run);
          return button;
        })
      );
      items.push(term, text);
    }
    panel.facts.replaceChildren(...items);
    const problem = problems.get(job.id);
    const submission = submissionOf(job);
    panel.again.replaceChildren(...(submission ? [askAgainButton(submission)] : []));
    panel.message.textContent = [
      problem ?? "",
      job.about_exit ?? "",
      job.is_unsure
        ? submission
          ? "The scheduler was asked, but no number of the job is known, so there may be a job or not. \"Ask again\" looks for it. It never makes a second job."
          : "The scheduler was asked, but no number of the job is known, so there may be a job or not. Studio has no open submission for it and cannot ask again. Look on the cluster yourself."
        : "",
      job.is_missing ? "The cluster program no longer lists this job, though Studio submitted it." : "",
    ].filter((text) => text !== "").join(" ");
    // Without a number there is nothing to look at or to cancel by.
    panel.look.hidden = job.is_unsure;
    panel.cancel.hidden = job.is_unsure || (job.last !== null && isOver(job.last.state));
  }

  function buildPanel(job: Job): Panel {
    const { id } = job;
    const heading = document.createElement("h1");
    heading.textContent = job.name || job.id;
    const facts = document.createElement("dl");
    facts.setAttribute("data-job-facts", "");
    const message = document.createElement("p");
    message.className = "nw-runs__message";
    message.setAttribute("role", "status");
    /** The answer to a click. News about the job do not take it away. */
    const reply = document.createElement("p");
    reply.className = "nw-runs__message";
    reply.setAttribute("role", "status");
    reply.setAttribute("data-job-reply", "");
    const actions = document.createElement("div");
    actions.className = "nw-runs__actions";
    const fetchPlace = document.createElement("div");
    fetchPlace.className = "nw-runs__offer";
    fetchPlace.setAttribute("data-fetch-offer", "");
    const log = document.createElement("pre");
    log.className = "nw-runs__log";
    log.setAttribute("data-job-log", "");
    log.setAttribute("aria-label", "Log of the job");
    log.tabIndex = 0;
    log.hidden = true;
    const button = (label: string, action: string, work: () => Promise<void>, variant: "primary" | "secondary" | "danger" = "secondary"): HTMLButtonElement => {
      const control = createButton(label, {
        variant,
        onClick: () => {
          control.disabled = true;
          reply.textContent = "";
          work()
            .catch((error: unknown) => {
              reply.textContent = messageOf(error);
            })
            .finally(() => (control.disabled = false));
        },
      });
      control.setAttribute("data-job-action", action);
      actions.appendChild(control);
      return control;
    };
    if (job.can_fetch) button("Fetch results…", "fetch", () => offerFetch(id, fetchPlace, reply), "primary");
    const readLog = async (errors: boolean): Promise<void> => {
      const text = await shell.log(id, errors);
      log.textContent = text === null ? "There is no log yet." : text || "The log is empty.";
      log.hidden = false;
      log.scrollTop = log.scrollHeight;
    };
    const lookButton = button("Look now", "look", async () => void (await lookAt(id)));
    button("Read the log", "log", () => readLog(false));
    button("Read the errors", "errors", () => readLog(true));
    const cancel = button(
      "Cancel the job…",
      "cancel",
      async () => {
        const question = `Cancel the job "${job.name}" (${job.job_id}) on ${job.target}? It cannot go on afterwards.`;
        if (!(await askConfirmation(question, "Cancel the job"))) return;
        await shell.cancel(id);
        await lookAt(id);
        reply.textContent = "The cluster was asked to cancel the job. The state above says when it has ended.";
      },
      "danger"
    );
    const again = document.createElement("div");
    again.className = "nw-runs__actions";
    const parts: HTMLElement[] = [heading, facts, actions, message, again, reply, fetchPlace, log];
    if (!job.can_fetch) {
      const note = document.createElement("p");
      note.className = "nw-field__hint";
      note.textContent = "No results were named for this job when it was submitted, so there is nothing to fetch.";
      parts.splice(3, 0, note);
    }
    detail.removeAttribute("inert");
    detail.replaceChildren(...parts);
    if (found.fetching?.id === id) paintFetching(fetchPlace, null);
    return { id, facts, message, again, look: lookButton, cancel };
  }

  /** Say how much would come, and wait for the click. */
  async function offerFetch(id: string, place: HTMLElement, reply: HTMLElement): Promise<void> {
    if (found.fetching) throw new Error("Studio is fetching results already. Wait for the end, or stop it.");
    place.replaceChildren(line("Asking how much there is…"));
    let offer: FetchOffer;
    try {
      offer = await shell.fetchOffer(id);
    } catch (error) {
      place.replaceChildren();
      throw error;
    }
    const job = found.jobs.find((item) => item.id === id);
    const { size, free, unfinished } = offer;
    const texts = [
      job?.about_exit ?? "",
      size
        ? `There are ${filesText(size)}.`
        : `How much there is, is not known: ${offer.problem ?? "the cluster program cannot say it."}`,
      free === null ? "" : `The disk of the results folder has ${formatBytes(free)} free.`,
      size && free !== null && size.bytes > free ? "That is not enough." : "",
      size && size.incomplete.length > 0
        ? `Not complete on the cluster: ${namesText(size.incomplete)}. These results are missing or cannot be read whole. "Take what is there" makes a run of the others, which says what it lacks. "${unfinished ? "Go on with the fetch" : "Fetch now"}" makes a run only when all are there.`
        : "",
      unfinished ? `An earlier fetch did not end. ${filesText(unfinished)} are here already.` : "",
      job?.last && isOver(job.last.state) ? "" : "The job is not known to have ended, so its results may be incomplete.",
      job && job.fetched.length > 0 ? "They were fetched before. That run stays, and a new one is made." : "",
    ].filter((text) => text !== "");
    const limit = document.createElement("input");
    limit.type = "number";
    limit.id = "nw-fetch-limit";
    limit.min = "0";
    limit.step = "any";
    // A little more than was said, because a running job goes on writing.
    const proposed = size ? Math.max(0.1, (size.bytes * 1.1) / GB) : free === null ? USUAL_GB : Math.min(USUAL_GB, free / 2 / GB);
    limit.value = String(Number(proposed.toPrecision(2)));
    limit.setAttribute("data-fetch-limit", "");
    decorateControl(limit);
    const start = (anew: boolean, take: Take): void => {
      const bytes = Math.round(Number(limit.value) * GB);
      if (!Number.isFinite(bytes) || bytes <= 0) {
        reply.textContent = "Enter a size in GB.";
        return;
      }
      reply.textContent = "";
      void runFetch(id, bytes, anew, take, place, reply, size?.bytes ?? null);
    };
    const go = createButton(unfinished ? "Go on with the fetch" : "Fetch now", { size: "small", variant: "primary", onClick: () => start(false, "all") });
    go.setAttribute("data-fetch-start", "");
    const buttons = document.createElement("div");
    buttons.className = "nw-runs__actions";
    buttons.append(go);
    if (unfinished) {
      const anew = createButton("Start again in a new folder", { size: "small", onClick: () => start(true, "all") });
      anew.setAttribute("data-fetch-anew", "");
      buttons.append(anew);
    }
    // After a fetch that failed too: not every program can say before what is missing.
    if (unfinished || (size && size.incomplete.length > 0)) {
      const takeIt = async (): Promise<void> => {
        const state = found.jobs.find((item) => item.id === id)?.last?.state;
        if (state && isOver(state)) return start(false, "what_is_there");
        const question = "The job is not known to have ended. What is there now can be unfinished, and its last step cut off. Make a run of it, only as a look at an unfinished run?";
        if (await askConfirmation(question, "Take what is there")) start(false, "while_it_runs");
      };
      const some = createButton("Take what is there", { size: "small", onClick: () => void takeIt() });
      some.setAttribute("data-fetch-some", "");
      buttons.append(some);
    }
    place.replaceChildren(
      line(texts.join(" ")),
      createField(limit, { label: "Stop when more than this has arrived (GB)" }),
      buttons
    );
  }

  async function runFetch(id: string, mostBytes: number, anew: boolean, take: Take, place: HTMLElement, reply: HTMLElement, size: number | null): Promise<void> {
    found = { ...found, fetching: { id, files: 0, bytes: 0 } };
    paintFetching(place, size);
    followProgress();
    let run: string | null = null;
    let problem = "";
    try {
      run = await shell.fetch(id, mostBytes, anew, take);
    } catch (error) {
      problem = messageOf(error);
    }
    if (isGone) return;
    found = { ...found, fetching: null };
    place.replaceChildren();
    const isStillShown = selected === id;
    await refresh();
    if (run !== null && isStillShown) options.openRun(run);
    else if (problem !== "") {
      reply.textContent = problem;
      if (!isStillShown) status.textContent = `The fetch did not end: ${problem}`;
    }
  }

  function paintFetching(place: HTMLElement, size: number | null): void {
    const text = line("Fetching…");
    text.setAttribute("data-fetch-progress", size === null ? "" : String(size));
    text.setAttribute("role", "status");
    const stop = createButton("Stop the fetch", {
      size: "small",
      variant: "danger",
      onClick: () => {
        stop.disabled = true;
        void shell.stopFetching().catch(() => undefined);
      },
    });
    stop.setAttribute("data-fetch-stop", "");
    place.replaceChildren(text, stop, line("The fetch goes on when you leave this page. It ends with Studio, and can go on later."));
  }

  /** Follow a fetch or a submission that goes on, also one from before the page was opened. */
  function followProgress(): void {
    clearTimeout(progressTimer);
    // A look at a submission starts the cluster program, so it comes less often.
    progressTimer = setTimeout(() => void readProgress(), found.sending ? 5 * PROGRESS : PROGRESS);
  }

  async function readProgress(): Promise<void> {
    if (isGone) return;
    if (found.sending) return refresh();
    const news = await shell.fetching().catch(() => null);
    if (isGone || !found.fetching) return;
    if (news === null) {
      // Ended. A fetch of this page says so itself, just now; for another one the list is read again.
      detail.querySelector("[data-fetch-progress]")?.parentElement?.replaceChildren();
      return refresh();
    }
    found = { ...found, fetching: news };
    const text = detail.querySelector<HTMLElement>("[data-fetch-progress]");
    if (text && selected === news.id) {
      const size = Number(text.getAttribute("data-fetch-progress") || NaN);
      const share = size > 0 ? ` of about ${formatBytes(size)}` : "";
      text.textContent = `Arrived: ${filesText(news)}${share}.`;
    }
    followProgress();
  }

  const onVisible = (): void => {
    if (!root.hidden && isInSight() && Date.now() - lookedAt >= wait) void look(false);
  };
  document.addEventListener("visibilitychange", onVisible);
  const stopListening = onClusterSettings(() => void refresh());

  return {
    element: root,
    refresh,
    isSelected: () => selected !== null,
    deselect() {
      if (selected === null) return;
      selected = null;
      panel = null;
      paintList();
    },
    destroy() {
      isGone = true;
      clearTimeout(timer);
      clearTimeout(progressTimer);
      document.removeEventListener("visibilitychange", onVisible);
      stopListening();
      root.remove();
    },
  };
}

function line(text: string): HTMLParagraphElement {
  const node = document.createElement("p");
  node.className = "nw-field__hint";
  node.textContent = text;
  return node;
}
