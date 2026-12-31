/** Settings: the server that Studio asks for local models. */

import { messageOf } from "../platform/results_folder.ts";
import { createField, decorateControl } from "../ui/components.ts";

export interface LocalServer {
  address: string;
  /** Where LM Studio listens. */
  usual: string;
  /** Where the content of a case goes. */
  place: string;
  /** How far the server was tried; "" for LM Studio. */
  label: string;
}

/** Commands of the desktop shell. */
export interface LocalServerShell {
  info(): Promise<LocalServer>;
  /** Use this address from now on; "" for the usual one. */
  save(address: string): Promise<LocalServer>;
}

export function renderLocalModelsSection(shell: LocalServerShell): HTMLDetailsElement {
  const root = document.createElement("details");
  root.className = "nw-assistant";
  root.setAttribute("data-local-models-section", "");
  const summary = document.createElement("summary");
  summary.textContent = "Local models";
  const address = document.createElement("input");
  address.type = "text";
  address.id = "nw-settings-local-server";
  address.spellcheck = false;
  address.setAttribute("data-local-server", "");
  decorateControl(address);
  const place = document.createElement("p");
  place.setAttribute("data-local-server-place", "");
  place.setAttribute("role", "status");
  const message = document.createElement("p");
  message.setAttribute("role", "alert");
  const use = button("Use this address", "local-server-save", () => save(address.value));
  const usual = button("Use LM Studio", "local-server-usual", () => save(""));
  const row = document.createElement("div");
  row.className = "nw-settings-dialog__actions";
  row.append(use, usual);
  const body = document.createElement("div");
  body.append(
    createField(address, {
      label: "Address of the server",
      hint: "Studio finds LM Studio by itself. For another server that works like the one of OpenAI, such as llama.cpp or Ollama, give its address here. Studio sends no key.",
    }),
    row,
    place,
    message
  );
  root.append(summary, body);

  function show(server: LocalServer): void {
    address.value = server.address;
    address.placeholder = server.usual;
    place.textContent = `${server.place}.${server.label === "" ? "" : ` This server is ${server.label}.`}`;
    usual.hidden = server.address === server.usual;
  }

  async function save(text: string): Promise<void> {
    use.disabled = usual.disabled = true;
    message.textContent = "";
    address.removeAttribute("aria-invalid");
    try {
      show(await shell.save(text));
    } catch (error) {
      message.textContent = messageOf(error);
      address.setAttribute("aria-invalid", "true");
    } finally {
      use.disabled = usual.disabled = false;
    }
  }

  // Enter would press the first button of the dialog.
  address.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    if (!use.disabled) void save(address.value);
  });
  root.addEventListener("toggle", () => {
    if (!root.open || address.value !== "") return;
    shell.info().then(show, (error: unknown) => {
      message.textContent = messageOf(error);
    });
  });
  return root;
}

function button(label: string, action: string, act: () => Promise<void>): HTMLButtonElement {
  const control = document.createElement("button");
  control.type = "button";
  control.className = "nw-button nw-button--secondary nw-button--small";
  control.textContent = label;
  control.setAttribute("data-settings-action", action);
  control.addEventListener("click", () => void act());
  return control;
}
