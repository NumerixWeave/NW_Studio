/**
 * Yes/no question inside the page.
 *
 * `window.confirm` cannot be used: in the desktop app it returns a promise at once, which counts
 * as "yes", and no question appears.
 */

export function askConfirmation(question: string, confirmLabel = "Continue"): Promise<boolean> {
  document.querySelector<HTMLDialogElement>("[data-confirm-dialog]")?.dispatchEvent(new Event("cancel"));
  const returnFocus = document.activeElement;
  const dialog = document.createElement("dialog");
  dialog.className = "nw-confirm-dialog";
  dialog.setAttribute("data-confirm-dialog", "");
  dialog.setAttribute("role", "alertdialog");
  const text = document.createElement("p");
  text.id = "nw-confirm-dialog-text";
  text.textContent = question;
  dialog.setAttribute("aria-labelledby", text.id);
  const cancel = button("Cancel", "nw-button nw-button--secondary", "cancel");
  const confirm = button(confirmLabel, "nw-button nw-button--primary", "confirm");
  const actions = document.createElement("div");
  actions.className = "nw-confirm-dialog__actions";
  actions.append(cancel, confirm);
  dialog.append(text, actions);
  document.body.appendChild(dialog);
  if (typeof dialog.showModal === "function") dialog.showModal();
  else dialog.setAttribute("open", "");
  cancel.focus();

  return new Promise((resolve) => {
    const answer = (value: boolean): void => {
      dialog.remove();
      if (returnFocus instanceof HTMLElement && returnFocus.isConnected) returnFocus.focus();
      resolve(value);
    };
    cancel.addEventListener("click", () => answer(false));
    confirm.addEventListener("click", () => answer(true));
    // The Escape key.
    dialog.addEventListener("cancel", () => answer(false));
  });
}

function button(label: string, className: string, answer: string): HTMLButtonElement {
  const element = document.createElement("button");
  element.type = "button";
  element.className = className;
  element.textContent = label;
  element.setAttribute("data-confirm-answer", answer);
  return element;
}
