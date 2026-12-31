/** Warning about the results folder: too large, or not used in this session. */

import { resultsWarning, type ResultsController } from "../platform/results_folder.ts";

/** Returns the function that stops the notice from following the controller. */
export function mountResultsNotice(host: HTMLElement, controller: ResultsController): () => void {
  const notice = document.createElement("p");
  notice.className = "nw-results-notice";
  notice.setAttribute("data-results-notice", "");
  notice.setAttribute("role", "status");
  host.appendChild(notice);
  const paint = (): void => {
    const warning = resultsWarning(controller.getState());
    notice.hidden = warning === null;
    notice.textContent = warning?.text ?? "";
  };
  const stop = controller.subscribe(paint);
  paint();
  return () => {
    stop();
    notice.remove();
  };
}
