/**
 * Debounced provider evaluation keyed by document revision.
 *
 * Out-of-order responses are ignored. Evaluation never rewrites authored
 * JSON — DocumentStore.apply evaluate is the only write path.
 */

import type { EvaluationResult } from "./api.generated.ts";
import type { ProtocolTransport } from "./document_controller.ts";
import {
  type DocumentAction,
  type DocumentStore,
  type SimulationDocument,
} from "./document_store.ts";
import { envelopeForService } from "./document_controller.ts";
import { unifyDiagnostics, type UnifiedDiagnostic } from "./field_state.ts";

export const EVALUATED_EVENT = "nw:evaluated";
export const DEFAULT_EVALUATION_DEBOUNCE_MS = 50;

export type EvaluationTransport = ProtocolTransport;

export interface EvaluationSnapshot {
  requestRevision: number;
  evaluationRevision: number;
  valid: boolean;
  diagnostics: UnifiedDiagnostic[];
  suggestedFixes: EvaluationResult["suggested_fixes"];
  uiState: EvaluationResult["ui_state"];
  result: EvaluationResult;
  document: SimulationDocument;
}

export type EvaluationStatus = "idle" | "scheduled" | "in-flight" | "error";

export interface EvaluationControllerOptions {
  store: DocumentStore;
  transport: EvaluationTransport;
  debounceMs?: number;
  /** When true (default), patch/replace dispatches schedule an evaluation. */
  observeStore?: boolean;
  eventTarget?: EventTarget | null;
  onEvaluated?: (snapshot: EvaluationSnapshot) => void;
  onStale?: (requestRevision: number) => void;
  onError?: (error: unknown, requestRevision: number) => void;
}

export interface EvaluationController {
  schedule(): void;
  evaluateNow(): Promise<EvaluationSnapshot | null>;
  cancel(): void;
  dispose(): void;
  status(): EvaluationStatus;
  snapshot(): EvaluationSnapshot | null;
  subscribe(listener: (snapshot: EvaluationSnapshot) => void): () => void;
  /** Called at once when an edit makes the last evaluation out of date. */
  onOutdated(listener: () => void): () => void;
}

export function createEvaluationController(
  options: EvaluationControllerOptions
): EvaluationController {
  const debounceMs = options.debounceMs ?? DEFAULT_EVALUATION_DEBOUNCE_MS;
  const observeStore = options.observeStore ?? true;
  const listeners = new Set<(snapshot: EvaluationSnapshot) => void>();
  const outdatedListeners = new Set<() => void>();
  let generation = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let status: EvaluationStatus = "idle";
  let lastSnapshot: EvaluationSnapshot | null = null;
  let disposed = false;

  const originalDispatch = options.store.dispatch.bind(options.store);
  if (observeStore) {
    options.store.dispatch = (action: DocumentAction): SimulationDocument => {
      const next = originalDispatch(action);
      if (action.type === "patch" || action.type === "replace") {
        controller.schedule();
        if (next.valid === null) for (const listener of outdatedListeners) listener();
      }
      return next;
    };
  }

  const controller: EvaluationController = {
    schedule() {
      if (disposed) return;
      const revision = options.store.getState().revision;
      if (timer !== null) clearTimeout(timer);
      if (debounceMs <= 0) {
        timer = null;
        void run(revision);
        return;
      }
      status = "scheduled";
      timer = setTimeout(() => {
        timer = null;
        void run(revision);
      }, debounceMs);
    },
    async evaluateNow() {
      if (disposed) return null;
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      return run(options.store.getState().revision);
    },
    cancel() {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      generation += 1;
      if (status === "scheduled" || status === "in-flight") status = "idle";
    },
    dispose() {
      disposed = true;
      controller.cancel();
      listeners.clear();
      outdatedListeners.clear();
      if (observeStore) options.store.dispatch = originalDispatch;
    },
    status: () => status,
    snapshot: () => lastSnapshot,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    onOutdated(listener) {
      outdatedListeners.add(listener);
      return () => {
        outdatedListeners.delete(listener);
      };
    },
  };
  return controller;

  async function run(requestRevision: number): Promise<EvaluationSnapshot | null> {
    if (disposed) return null;
    const live = options.store.getState();
    if (live.revision !== requestRevision) {
      options.onStale?.(requestRevision);
      if (live.revision > requestRevision) controller.schedule();
      return null;
    }
    if (!live.appId) {
      status = "idle";
      return null;
    }

    const token = ++generation;
    status = "in-flight";
    try {
      const result = await options.transport.request<EvaluationResult>(
        `/api/apps/${encodeURIComponent(live.appId)}/documents/evaluate`,
        { document: envelopeForService(live) }
      );
      if (disposed || token !== generation) {
        options.onStale?.(requestRevision);
        return null;
      }
      const current = options.store.getState();
      if (current.revision !== requestRevision) {
        options.onStale?.(requestRevision);
        return null;
      }
      const document = originalDispatch({ type: "evaluate", result });
      const snapshot: EvaluationSnapshot = {
        requestRevision,
        evaluationRevision: document.evaluationRevision,
        valid: result.valid,
        diagnostics: unifyDiagnostics(result.diagnostics ?? []),
        suggestedFixes: result.suggested_fixes ?? [],
        uiState: result.ui_state ?? [],
        result,
        document,
      };
      lastSnapshot = snapshot;
      status = "idle";
      publish(snapshot);
      return snapshot;
    } catch (error) {
      if (disposed || token !== generation) {
        options.onStale?.(requestRevision);
        return null;
      }
      status = "error";
      options.onError?.(error, requestRevision);
      return null;
    }
  }

  function publish(snapshot: EvaluationSnapshot): void {
    options.onEvaluated?.(snapshot);
    const target = options.eventTarget === undefined ? defaultEventTarget() : options.eventTarget;
    target?.dispatchEvent(new CustomEvent<EvaluationSnapshot>(EVALUATED_EVENT, { detail: snapshot }));
    for (const listener of listeners) listener(snapshot);
  }
}

function defaultEventTarget(): EventTarget | null {
  return typeof document !== "undefined" ? document : null;
}
