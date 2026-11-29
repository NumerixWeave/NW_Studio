/**
 * Authoring-driven Studio shell: provider pages plus an always-reachable
 * Complete configuration view over the shared DocumentStore.
 */

import { mountExpertEditor } from "../workflows/expert_editor_bridge.ts";
import type { FormSpec, FormState } from "../types.ts";
import type { RenderFormOptions } from "../form_renderer.ts";
import {
  asFormState,
  createDocumentStore,
  toJsonPointer,
  type DocumentStore,
  type SimulationDocument,
} from "../platform/document_store.ts";
import {
  createAuthoringRuntime,
  interpretAuthoringProfile,
  type AuthoringRuntime,
  type InterpretResult,
} from "../authoring/authoring_runtime.ts";
import {
  COMPLETE_PAGE_TITLE,
  firstReachableProviderPage,
  renderPageNav,
  type NavPage,
} from "../authoring/page_nav.ts";
import type {
  AuthoringCompatibilityError,
  AuthoringNotice,
  CatalogChoice,
  ManifestIdentity,
} from "../authoring/authoring_types.ts";
import { createWidgetRegistry, type WidgetRegistry } from "../authoring/widget_registry.ts";

export interface StudioShellOptions {
  profile: unknown;
  documentStore?: DocumentStore;
  spec?: FormSpec | null;
  manifest?: ManifestIdentity | null;
  /** Extra widget ids merged onto the built-in registry. */
  knownWidgetIds?: Iterable<string>;
  catalogs?: readonly CatalogChoice[];
  validate?: RenderFormOptions["validate"];
  onAction?: (actionId: string) => void;
  viewId?: string;
}

export interface StudioShellController {
  root: HTMLElement;
  getDocument: () => SimulationDocument;
  selectPage: (id: string) => void;
  currentPageId: () => string;
  pages: () => NavPage[];
  notices: () => AuthoringNotice[];
  fatal: () => AuthoringCompatibilityError | null;
  result: () => InterpretResult;
  openComplete: () => void;
}

export function mountStudioShell(
  container: HTMLElement,
  options: StudioShellOptions
): StudioShellController {
  const store = options.documentStore ?? createDocumentStore();
  const knownWidgets: WidgetRegistry = createWidgetRegistry(options.knownWidgetIds ?? []);
  const interpreted = interpretAuthoringProfile(options.profile, {
    knownWidgets,
    manifest: options.manifest,
    document: store.getState().authored,
    uiState: store.getState().uiState,
    viewId: options.viewId,
  });
  const runtime: AuthoringRuntime = createAuthoringRuntime({
    store,
    profile: options.profile,
    knownWidgets,
    manifest: options.manifest,
    catalogs: options.catalogs,
    viewId: options.viewId,
    onAction: options.onAction,
    onOpenComplete: () => openComplete(),
  });

  container.replaceChildren();
  const root = document.createElement("div");
  root.className = "studio-shell";
  root.setAttribute("data-studio-shell", "");

  const navHost = document.createElement("nav");
  navHost.className = "studio-shell-nav";
  navHost.setAttribute("data-studio-nav", "");
  navHost.setAttribute("aria-label", "Authoring pages");
  root.appendChild(navHost);

  const main = document.createElement("main");
  main.className = "studio-shell-main";
  main.setAttribute("data-studio-main", "");
  main.setAttribute("aria-label", "Authoring");
  root.appendChild(main);
  container.appendChild(root);

  if (!interpreted.ok) {
    runtime.selectPage(interpreted.completePageId);
  } else {
    const first = firstReachableProviderPage(runtime.pages);
    if (first) runtime.selectPage(first.id);
  }

  render();

  return {
    root,
    getDocument: () => store.getState(),
    selectPage,
    currentPageId: () => runtime.currentPageId,
    pages: () => runtime.pages,
    notices: () => interpreted.notices,
    fatal: () => interpreted.fatal,
    result: () => interpreted,
    openComplete,
  };

  function selectPage(id: string): void {
    if (!runtime.selectPage(id)) return;
    render();
  }

  function openComplete(): void {
    runtime.selectPage(interpreted.completePageId);
    render();
  }

  function render(): void {
    const pages = runtime.pages;
    const current = runtime.currentPageId;
    renderPageNav(pages, current, navHost, selectPage, {
      eyebrow: "Authoring",
      title: interpreted.ok ? interpreted.view.title : "Complete configuration",
      detail: interpreted.ok ? interpreted.profile.app_id : interpreted.fatal.message,
    });
    main.replaceChildren();
    if (interpreted.fatal) {
      main.appendChild(renderFatal(interpreted.fatal));
    }
    const page = pages.find((item) => item.id === current);
    if (!page || page.kind === "complete" || !interpreted.ok) {
      renderComplete(main);
      return;
    }
    runtime.render(main);
    main.querySelectorAll<HTMLButtonElement>("[data-open-complete]").forEach((button) => {
      button.addEventListener("click", openComplete);
    });
  }

  function renderComplete(host: HTMLElement): void {
    const wrap = document.createElement("section");
    wrap.className = "workflow-shell-expert";
    wrap.setAttribute("data-expert-editor", "");
    wrap.setAttribute("data-complete-editor", "");
    const header = document.createElement("header");
    header.className = "expert-editor-header";
    const title = document.createElement("h2");
    title.textContent = COMPLETE_PAGE_TITLE;
    const description = document.createElement("p");
    description.textContent =
      "A complete schema-driven view over the same document used by guided pages.";
    header.append(title, description);
    wrap.appendChild(header);
    if (interpreted.notices.length > 0) {
      const list = document.createElement("ul");
      list.setAttribute("data-authoring-notices", "");
      for (const notice of interpreted.notices) {
        const item = document.createElement("li");
        item.textContent = notice.message;
        list.appendChild(item);
      }
      wrap.appendChild(list);
    }
    if (!options.spec) {
      const note = document.createElement("p");
      note.setAttribute("data-expert-empty", "");
      note.textContent = "No schema available for the complete editor on this application.";
      wrap.appendChild(note);
      host.appendChild(wrap);
      return;
    }
    const formHost = document.createElement("div");
    formHost.className = "expert-editor-form";
    formHost.setAttribute("data-expert-form", "");
    wrap.appendChild(formHost);
    host.appendChild(wrap);
    const formState = asFormState(store.getState().authored) as FormState;
    mountExpertEditor(options.spec, formState, formHost, {
      validate: options.validate,
      onStateChange: (path, value) => {
        const pointer = toJsonPointer(path);
        const current = store.getState();
        try {
          store.dispatch({
            type: "patch",
            ops: [{ op: "replace", path: pointer, value }],
          });
        } catch {
          store.dispatch({
            type: "replace",
            document: { ...current, authored: formState, dirty: true },
          });
        }
      },
    });
  }
}

function renderFatal(error: AuthoringCompatibilityError): HTMLElement {
  const banner = document.createElement("aside");
  banner.className = "authoring-fatal";
  banner.setAttribute("data-authoring-fatal", "");
  banner.setAttribute("role", "alert");
  if (error.widgetId) banner.setAttribute("data-widget-id", error.widgetId);
  banner.setAttribute("data-error-code", error.code);
  const title = document.createElement("strong");
  title.textContent = "Authoring profile cannot be mounted";
  const body = document.createElement("p");
  body.textContent = error.message;
  banner.append(title, body);
  return banner;
}
