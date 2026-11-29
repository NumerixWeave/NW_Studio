/**
 * YAML / render inspector driven by the shared document + last evaluation.
 * Provider render text is shown when present; otherwise the authored tree.
 */

import { EVALUATED_EVENT, type EvaluationSnapshot } from "../platform/evaluation_controller.ts";
import type { SimulationDocument } from "../platform/document_store.ts";
import { renderYaml } from "../yaml_pane.ts";

export interface DocumentInspectorOptions {
  eventTarget?: EventTarget;
  getDocument?: () => SimulationDocument;
}

export interface DocumentInspector {
  render(document: SimulationDocument, snapshot?: EvaluationSnapshot | null): void;
  destroy(): void;
}

export function mountDocumentInspector(
  container: HTMLElement,
  options: DocumentInspectorOptions = {}
): DocumentInspector {
  const target = options.eventTarget ?? document;
  const inspector: DocumentInspector = {
    render(documentState, snapshot) {
      renderDocumentInspector(documentState, container, snapshot ?? null);
    },
    destroy() {
      target.removeEventListener(EVALUATED_EVENT, handle);
    },
  };
  const handle = (event: Event): void => {
    const snapshot = (event as CustomEvent<EvaluationSnapshot>).detail;
    inspector.render(snapshot.document, snapshot);
  };
  target.addEventListener(EVALUATED_EVENT, handle);
  const initial = options.getDocument?.();
  if (initial) inspector.render(initial);
  return inspector;
}

export function renderDocumentInspector(
  documentState: SimulationDocument,
  container: HTMLElement,
  snapshot: EvaluationSnapshot | null = null
): void {
  container.replaceChildren();
  const header = document.createElement("div");
  header.className = "document-inspector-status";
  header.setAttribute("data-document-eval", snapshot ? (snapshot.valid ? "valid" : "invalid") : "idle");
  header.textContent = snapshot
    ? snapshot.valid
      ? "Evaluation valid"
      : "Evaluation reported issues"
    : documentState.valid === true
      ? "Last evaluation valid"
      : documentState.valid === false
        ? "Last evaluation reported issues"
        : "Not yet evaluated";
  container.appendChild(header);

  const yaml = documentState.rendered ?? "";
  if (yaml) {
    const host = document.createElement("div");
    host.setAttribute("data-document-render", "yaml");
    container.appendChild(host);
    renderYaml(yaml, host);
    return;
  }

  const pre = document.createElement("pre");
  pre.className = "yaml-output";
  pre.setAttribute("data-document-render", "authored");
  pre.setAttribute("aria-label", "Authored document (read-only)");
  pre.tabIndex = 0;
  try {
    pre.textContent = JSON.stringify(documentState.authored, null, 2);
  } catch {
    pre.textContent = String(documentState.authored);
  }
  container.appendChild(pre);
}
