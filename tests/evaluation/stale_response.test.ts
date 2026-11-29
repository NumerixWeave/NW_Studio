import { afterEach, describe, expect, it, vi } from "vitest";
import { createDocumentStore } from "../../src/platform/document_store.ts";
import {
  createEvaluationController,
  type EvaluationTransport,
} from "../../src/platform/evaluation_controller.ts";
import { evaluationResult, sampleDocument } from "./helpers.ts";

afterEach(() => {
  vi.useRealTimers();
});

function deferred<T>(): {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
} {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("evaluation stale-response race", () => {
  it("ignores an out-of-order response for an older document revision", async () => {
    const store = createDocumentStore(sampleDocument({ name: "rev-a" }));
    const first = deferred<ReturnType<typeof evaluationResult>>();
    const second = deferred<ReturnType<typeof evaluationResult>>();
    let calls = 0;
    const transport: EvaluationTransport = {
      async request<T>(): Promise<T> {
        calls += 1;
        const pending = calls === 1 ? first : second;
        return (await pending.promise) as T;
      },
    };
    const stale: number[] = [];
    const applied: string[] = [];
    const controller = createEvaluationController({
      store,
      transport,
      debounceMs: 0,
      observeStore: false,
      onStale: (revision) => stale.push(revision),
      onEvaluated: (snapshot) => applied.push(String(snapshot.document.diagnostics[0]?.message ?? snapshot.valid)),
    });

    const revision1 = store.getState().revision;
    const pending1 = controller.evaluateNow();
    store.dispatch({
      type: "patch",
      ops: [{ op: "replace", path: "/name", value: "rev-b" }],
    });
    const revision2 = store.getState().revision;
    expect(revision2).toBeGreaterThan(revision1);
    const pending2 = controller.evaluateNow();

    first.resolve(
      evaluationResult({
        valid: false,
        diagnostics: [
          {
            code: "stale",
            message: "from-revision-1",
            pointer: "/name",
            normalized_pointer: null,
            severity: "error",
            source: "provider",
            span: null,
            fixes: [],
          },
        ],
      })
    );
    second.resolve(
      evaluationResult({
        valid: false,
        diagnostics: [
          {
            code: "fresh",
            message: "from-revision-2",
            pointer: "/name",
            normalized_pointer: null,
            severity: "error",
            source: "provider",
            span: null,
            fixes: [],
          },
        ],
      })
    );

    const [result1, result2] = await Promise.all([pending1, pending2]);
    expect(result1).toBeNull();
    expect(result2).not.toBeNull();
    expect(stale).toContain(revision1);
    expect(store.getState().diagnostics[0]?.message).toBe("from-revision-2");
    expect(store.getState().authored).toEqual({ name: "rev-b" });
    expect(applied).toEqual(["from-revision-2"]);
    controller.dispose();
  });

  it("debounces by document revision so only the latest scheduled revision is sent", async () => {
    vi.useFakeTimers();
    const store = createDocumentStore(sampleDocument({ count: 0 }));
    const bodies: unknown[] = [];
    const transport: EvaluationTransport = {
      async request<T>(_path: string, body?: unknown): Promise<T> {
        bodies.push(body);
        return evaluationResult({
          valid: true,
          ui_state: [
            {
              pointer: "/count",
              visible: true,
              enabled: true,
              reason: "",
              state: "supported",
            },
          ],
        }) as T;
      },
    };
    const controller = createEvaluationController({
      store,
      transport,
      debounceMs: 40,
      observeStore: true,
    });

    store.dispatch({ type: "patch", ops: [{ op: "replace", path: "/count", value: 1 }] });
    store.dispatch({ type: "patch", ops: [{ op: "replace", path: "/count", value: 2 }] });
    expect(bodies).toEqual([]);
    await vi.advanceTimersByTimeAsync(40);
    expect(bodies).toHaveLength(1);
    const sent = bodies[0] as { document: { authored: { count: number } } };
    expect(sent.document.authored.count).toBe(2);
    expect(store.getState().uiState[0]?.pointer).toBe("/count");
    expect(store.getState().authored).toEqual({ count: 2 });
    controller.dispose();
  });
});
