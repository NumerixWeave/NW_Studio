/**
 * Bounded authoring-profile interpreter. Validates before mount, binds field
 * groups to DocumentStore, and never executes provider payloads.
 */

import {
  applyJsonPatch,
  type DocumentStore,
  type JsonPatchOp,
  type SimulationDocument,
} from "../platform/document_store.ts";
import { classifySchema } from "../schema/schema_features.ts";
import {
  formatPointer,
  getAtPointer,
  parsePointer,
  patchesToRemove,
  patchesToSet,
} from "../schema/schema_pointer.ts";
import { schemaAtPointer } from "../widgets/schema_at_pointer.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import {
  type AuthoringCompatibilityError,
  type AuthoringNotice,
  type AuthoringPage,
  type AuthoringProfile,
  type AuthoringView,
  type CatalogChoice,
  type ManifestIdentity,
  type UiStateRef,
  failsBeforeDocumentMutation,
} from "./authoring_types.ts";
import { renderAuthoringPage } from "./block_renderer.ts";
import { anyPosition, essentialPointers, hasOwnWidget } from "./page_fields.ts";
import { assignPointer } from "./pointers.ts";
import { createCompactView, type CompactView } from "../schema/compact_view.ts";
import {
  completePageId,
  firstReachableProviderPage,
  pagesFromProfile,
  selectView,
  type NavPage,
} from "./page_nav.ts";
import {
  checkProfileMatchesManifest,
  collectUnknownSupport,
  parseAuthoringProfile,
} from "./validate.ts";
import { BUILTIN_WIDGET_REGISTRY, type WidgetRegistry } from "./widget_registry.ts";

export interface InterpretOptions {
  knownWidgets?: WidgetRegistry;
  manifest?: ManifestIdentity | null;
  document?: unknown;
  uiState?: readonly UiStateRef[];
  viewId?: string;
}

export type InterpretResult =
  | {
      ok: true;
      profile: AuthoringProfile;
      view: AuthoringView;
      pages: NavPage[];
      notices: AuthoringNotice[];
      completePageId: string;
      fatal: null;
    }
  | {
      ok: false;
      profile: AuthoringProfile | null;
      pages: NavPage[];
      notices: AuthoringNotice[];
      completePageId: string;
      fatal: AuthoringCompatibilityError;
    };

export interface AuthoringRuntimeOptions {
  store: DocumentStore;
  profile: unknown;
  knownWidgets?: WidgetRegistry;
  manifest?: ManifestIdentity | null;
  catalogs?: readonly CatalogChoice[];
  schema?: JsonSchema;
  viewId?: string;
  onAction?: (actionId: string) => void;
  onOpenComplete?: () => void;
  /** Union variants the user picked; the caller keeps them across documents and pages. */
  variantChoices?: Map<string, number>;
  /** Show the short form of each page. */
  compact?: boolean;
}

export interface AuthoringRuntime {
  result: InterpretResult;
  pages: NavPage[];
  currentPageId: string;
  selectPage(id: string): boolean;
  render(host: HTMLElement): void;
  document(): SimulationDocument;
  /** Decide again which fields are in view; for another document or a new visit to the page. */
  resetCompactView(): void;
  destroy(): void;
}

export function interpretAuthoringProfile(
  raw: unknown,
  options: InterpretOptions = {}
): InterpretResult {
  const completeId = completePageId([]);
  const completeOnly: NavPage[] = [
    { id: completeId, title: "Complete configuration", reachable: true, kind: "complete" },
  ];
  try {
    const profile = parseAuthoringProfile(raw);
    if (options.manifest) {
      const mismatches = checkProfileMatchesManifest(profile, options.manifest);
      const blocking = mismatches.find((error) => failsBeforeDocumentMutation(error.code));
      if (blocking) {
        return {
          ok: false,
          profile,
          pages: completeOnly,
          notices: [],
          completePageId: completeId,
          fatal: blocking,
        };
      }
    }
    const known = options.knownWidgets ?? BUILTIN_WIDGET_REGISTRY;
    const support = collectUnknownSupport(profile, known.ids());
    const view = selectView(profile, options.viewId);
    const nav = pagesFromProfile(profile, {
      viewId: view.id,
      document: options.document ?? {},
      uiState: options.uiState,
    });
    const resolvedComplete = nav.find((page) => page.kind === "complete")?.id ?? completeId;
    if (support.fatal) {
      return {
        ok: false,
        profile,
        pages: [{ id: resolvedComplete, title: "Complete configuration", reachable: true, kind: "complete" }],
        notices: support.notices,
        completePageId: resolvedComplete,
        fatal: support.fatal,
      };
    }
    return {
      ok: true,
      profile,
      view,
      pages: nav,
      notices: support.notices,
      completePageId: resolvedComplete,
      fatal: null,
    };
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    return {
      ok: false,
      profile: null,
      pages: completeOnly,
      notices: [],
      completePageId: completeId,
      fatal: {
        code: "authoring_profile_invalid",
        message,
        pointer: "",
        details: {},
      },
    };
  }
}

export function createAuthoringRuntime(options: AuthoringRuntimeOptions): AuthoringRuntime {
  const store = options.store;
  const snapshot = store.getState();
  const result = interpretAuthoringProfile(options.profile, {
    knownWidgets: options.knownWidgets,
    manifest: options.manifest,
    document: snapshot.authored,
    uiState: snapshot.uiState,
    viewId: options.viewId,
  });
  let currentPageId =
    result.ok
      ? (firstReachableProviderPage(result.pages)?.id ?? result.completePageId)
      : result.completePageId;
  let pageBinding: { destroy(): void } | null = null;
  const compactViews = new Map<string, CompactView>();

  const runtime: AuthoringRuntime = {
    result,
    get pages() {
      return refreshPages();
    },
    get currentPageId() {
      return currentPageId;
    },
    selectPage(id: string): boolean {
      const page = refreshPages().find((item) => item.id === id);
      if (!page || !page.reachable) return false;
      currentPageId = id;
      return true;
    },
    render(host: HTMLElement): void {
      renderCurrent(host);
    },
    document: () => store.getState(),
    resetCompactView: () => compactViews.clear(),
    destroy(): void {
      pageBinding?.destroy();
      pageBinding = null;
    },
  };
  return runtime;

  function refreshPages(): NavPage[] {
    if (!result.ok || !result.profile) return result.pages;
    return pagesFromProfile(result.profile, {
      viewId: result.view.id,
      document: store.getState().authored,
      uiState: store.getState().uiState,
    });
  }

  function compactViewOf(page: AuthoringPage): CompactView {
    const known = compactViews.get(page.id);
    if (known) return known;
    const essential = essentialPointers(page);
    const labels = new Map<string, string>();
    const choices = new Map<string, CatalogChoice["entries"]>();
    for (const field of page.blocks.flatMap((block) => block.fields)) {
      const key = anyPosition(field.pointer);
      // A special widget such as an inspector is named after what it does, not after the value.
      if (!hasOwnWidget(field) && !labels.has(key)) labels.set(key, field.label);
      const entries = options.catalogs?.find((item) => item.id === field.catalog_id)?.entries ?? [];
      if (field.catalog_id && entries.length > 0) choices.set(key, entries);
    }
    const view = createCompactView({
      isEssential: (pointer) => essential.has(anyPosition(pointer)),
      labelOf: (pointer) => labels.get(anyPosition(pointer)),
      choicesOf: (pointer) => choices.get(anyPosition(pointer)),
    });
    compactViews.set(page.id, view);
    return view;
  }

  function renderCurrent(host: HTMLElement): void {
    const pages = refreshPages();
    const page = pages.find((item) => item.id === currentPageId);
    if (!result.ok || !page || page.kind === "complete") {
      pageBinding?.destroy();
      pageBinding = null;
      return;
    }
    const profilePage = result.view.pages.find((item) => item.id === page.id);
    if (!profilePage) {
      pageBinding?.destroy();
      pageBinding = null;
      return;
    }
    pageBinding?.destroy();
    pageBinding = renderAuthoringPage(profilePage, host, {
      document: store.getState().authored,
      uiState: store.getState().uiState,
      catalogs: options.catalogs,
      widgets: options.knownWidgets ?? BUILTIN_WIDGET_REGISTRY,
      knownWidgetIds: (options.knownWidgets ?? BUILTIN_WIDGET_REGISTRY).ids(),
      schema: options.schema,
      diagnostics: store.getState().diagnostics,
      notices: result.notices,
      onFieldChange: (pointer, value) => patchPointer(store, pointer, value),
      onPatch: (ops) => applyWidgetPatches(store, ops, options.schema),
      readDocument: () => store.getState().authored,
      variantChoices: options.variantChoices,
      compact: options.compact ? compactViewOf(profilePage) : undefined,
      onAction: options.onAction,
    });
    host.querySelectorAll<HTMLButtonElement>("[data-open-complete]").forEach((button) => {
      button.addEventListener("click", () => {
        currentPageId = result.completePageId;
        options.onOpenComplete?.();
      });
    });
  }
}

/** A list item can be edited before its list exists; the missing list must not become an object. */
function createMissingLists(document: unknown, pointer: string, schema: JsonSchema | undefined): JsonPatchOp[] {
  if (schema === undefined) return [];
  const tokens = parsePointer(pointer);
  const ops: JsonPatchOp[] = [];
  let cursor = document;
  for (let i = 1; i < tokens.length; i += 1) {
    if (tokens[i] !== "0") continue;
    const list = formatPointer(tokens.slice(0, i));
    const found = getAtPointer(cursor, list);
    if (found.value !== undefined && found.value !== null) continue;
    const resolved = schemaAtPointer(schema, list);
    if (!["array", "tuple"].includes(classifySchema(resolved, "").kind)) continue;
    const piece = patchesToSet(cursor, list, []);
    ops.push(...piece);
    cursor = applyJsonPatch(cursor, piece);
  }
  return ops;
}

export function patchPointer(store: DocumentStore, pointer: string, value: unknown): void {
  const current = store.getState();
  const nextAuthored = assignPointer(current.authored, pointer, value);
  store.dispatch({
    type: "replace",
    document: { ...current, authored: nextAuthored, dirty: true },
  });
}

export function applyWidgetPatches(store: DocumentStore, ops: JsonPatchOp[], schema?: JsonSchema): void {
  if (ops.length === 0) return;
  let cursor = store.getState().authored;
  const expanded: JsonPatchOp[] = [];
  for (const op of ops) {
    if (op.op === "remove") {
      const piece = patchesToRemove(cursor, op.path);
      expanded.push(...piece);
      cursor = applyJsonPatch(cursor, piece);
    } else if (op.op === "add" || op.op === "replace") {
      const lists = createMissingLists(cursor, op.path, schema);
      expanded.push(...lists);
      cursor = applyJsonPatch(cursor, lists);
      const piece = patchesToSet(cursor, op.path, (op as { value: unknown }).value);
      expanded.push(...piece);
      cursor = applyJsonPatch(cursor, piece);
    } else {
      expanded.push(op);
    }
  }
  if (expanded.length === 0) return;
  store.dispatch({ type: "patch", ops: expanded });
}
