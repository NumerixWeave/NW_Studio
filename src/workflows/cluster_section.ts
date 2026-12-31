/** Settings: the program that submits jobs to the clusters of the user. */

import { tellClusterSettings, type ClusterSettings, type ClusterShell } from "../platform/cluster_client.ts";
import { messageOf } from "../platform/results_folder.ts";
import { createButton, createField, decorateControl } from "../ui/components.ts";
import { askConfirmation } from "../ui/confirm_dialog.ts";

export function renderClusterSection(shell: ClusterShell): HTMLElement {
  const root = document.createElement("section");
  root.className = "nw-folders";
  root.setAttribute("data-cluster-section", "");
  const title = document.createElement("h3");
  title.textContent = "Clusters";
  const intro = hint(
    "Studio reaches clusters only through a program that you choose here, which knows them and signs in for you. Choose only a program that you trust. Without one, Studio uses no cluster."
  );
  const body = document.createElement("div");
  body.className = "nw-folders";
  const message = hint("");
  message.setAttribute("role", "status");
  message.setAttribute("data-cluster-status", "");
  const list = document.createElement("ul");
  root.append(title, intro, body, message, list);
  let generation = 0;
  let ownJobs = 0;

  /** Another program, other words and another folder know other jobs. */
  async function mayChange(): Promise<boolean> {
    if (ownJobs === 0) return true;
    const jobs = ownJobs === 1 ? "One job" : `${ownJobs} jobs`;
    return askConfirmation(
      `${jobs} of this Studio can be followed and fetched only with the cluster program, words and start folder that are set now. After the change "Runs" only names them, until you set these again. On the cluster they go on. Change it?`,
      "Change it"
    );
  }

  function action(label: string, id: string, act: () => Promise<void>): HTMLButtonElement {
    const button = createButton(label, {
      size: "small",
      onClick: () => {
        button.disabled = true;
        mayChange()
          .then((may) => (may ? act() : undefined))
          .then(() => {
            tellClusterSettings();
            return load();
          })
          .catch((error: unknown) => {
            message.textContent = messageOf(error);
          })
          .finally(() => (button.disabled = false));
      },
    });
    button.setAttribute("data-settings-action", id);
    return button;
  }

  function paint(settings: ClusterSettings): void {
    if (settings.program === null) {
      body.replaceChildren(action("Choose the cluster program…", "cluster-program", () => shell.chooseProgram()));
      return;
    }
    const words = document.createElement("input");
    words.type = "text";
    words.id = "nw-cluster-words";
    words.value = settings.words.join(" ");
    words.spellcheck = false;
    decorateControl(words);
    const program = hint(`Program: ${settings.program}`);
    const folder = hint(`Starts in: ${settings.folder ?? "a folder of Studio"}`);
    const use = action("Use these words", "cluster-words", () => shell.saveWords(words.value.split(/\s+/).filter((word) => word !== "")));
    body.replaceChildren(
      program,
      row(
        action("Choose another program…", "cluster-program", () => shell.chooseProgram()),
        action("Use no clusters", "cluster-remove", () => shell.removeProgram())
      ),
      createField(words, {
        label: "Words before each command",
        hint: "Only if the program needs them, for example \"api\" when its commands are \"program api jobs\".",
      }),
      row(use),
      folder,
      row(
        action("Choose the folder to start in…", "cluster-start", () => shell.chooseStart()),
        ...(settings.folder === null ? [] : [action("Start in a folder of Studio", "cluster-start-clear", () => shell.clearStart())])
      ),
      hint("Some programs find their settings and their list of jobs in this folder.")
    );
  }

  /** Reads the list of clusters too, which shows at once whether the program works. No cluster is asked. */
  async function load(): Promise<void> {
    const token = ++generation;
    message.textContent = "";
    list.replaceChildren();
    const settings = await shell.settings();
    if (token !== generation) return;
    ownJobs = settings.program === null ? 0 : settings.own_jobs;
    paint(settings);
    if (settings.program === null) return;
    message.textContent = "Asking the program for its clusters…";
    try {
      const targets = await shell.targets();
      if (token !== generation) return;
      message.textContent = targets.length > 0 ? "The program works. Its clusters:" : "The program works, but knows no cluster.";
      list.replaceChildren(...targets.map(({ name, kind }) => cluster(name, kind)));
    } catch (error) {
      if (token === generation) message.textContent = messageOf(error);
    }
  }

  function cluster(name: string, kind: string): HTMLElement {
    const item = document.createElement("li");
    const text = document.createElement("span");
    text.textContent = kind === "" ? name : `${name} (${kind})`;
    const check = createButton("Check the connection", {
      size: "small",
      onClick: () => {
        check.disabled = true;
        text.textContent = `${name}: asking…`;
        shell
          .check(name)
          .then(({ answers, message }) => (answers ? "answers" : `does not answer: ${message ?? "no reason given"}`), messageOf)
          .then((said) => {
            text.textContent = `${name}: ${said}`;
            check.disabled = false;
          });
      },
    });
    check.setAttribute("data-cluster-check", name);
    item.append(text, check);
    return item;
  }

  load().catch((error: unknown) => {
    message.textContent = messageOf(error);
  });
  return root;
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
