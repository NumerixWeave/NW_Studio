/**
 * Widget mount wrapper: JSON Patch remapping, exception containment, and
 * listener lifecycle. One widget failure must not mutate the document or leak
 * listeners onto window/document.
 */

import type { JsonPatchOp } from "../platform/document_store.ts";
import type {
  WidgetFactory,
  WidgetHandle,
  WidgetInstance,
  WidgetLifecycle,
  WidgetMountContext,
  WidgetNegotiation,
  WidgetRefLike,
} from "./widget_contract.ts";
import { widgetIdOf } from "./widget_contract.ts";

interface TrackedListener {
  target: EventTarget;
  type: string;
  handler: EventListenerOrEventListenerObject;
  options?: boolean | AddEventListenerOptions;
}

export interface MountWidgetOptions {
  factory: WidgetFactory | null;
  ref: WidgetRefLike;
  negotiation: WidgetNegotiation | { status: "fallback"; id: string };
  host: HTMLElement;
  context: Omit<WidgetMountContext, "lifecycle" | "onPatch"> & {
    onPatch: (ops: JsonPatchOp[]) => void;
  };
  diagnostic?: string;
}

export function remapPatchPath(fieldPointer: string, innerPath: string): string {
  const base = fieldPointer === "/" ? "" : fieldPointer;
  const inner = innerPath === "/" ? "" : innerPath;
  if (!inner) return base;
  if (!base) return inner.startsWith("/") ? inner : `/${inner}`;
  return inner.startsWith("/") ? `${base}${inner}` : `${base}/${inner}`;
}

export function remapPatchOps(ops: JsonPatchOp[], fieldPointer: string): JsonPatchOp[] {
  return ops.map((op) => {
    const path = remapPatchPath(fieldPointer, op.path);
    if (op.op === "remove") return { op: "remove", path };
    if (op.op === "test") return { op: "test", path, value: (op as { value: unknown }).value };
    return { ...op, path, value: (op as { value: unknown }).value };
  });
}

export function widgetErrorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function mountWidgetFactory(options: MountWidgetOptions): WidgetHandle {
  const tracked: TrackedListener[] = [];
  const destroyers: Array<() => void> = [];
  const queued: JsonPatchOp[][] = [];
  let closed = false;
  let mountComplete = false;
  let currentBatch: JsonPatchOp[] | null = null;
  let instance: WidgetInstance | null = null;

  const root = document.createElement("div");
  root.className = "nw-widget";
  const id = widgetIdOf(options.ref.name, options.ref.major);
  root.setAttribute("data-widget", options.factory?.name ?? options.ref.name);
  root.setAttribute("data-widget-id", id);
  root.setAttribute("data-widget-major", String(options.ref.major));
  root.setAttribute("data-widget-pointer", options.context.field.pointer);
  if (options.negotiation.status === "fallback") {
    root.setAttribute("data-widget-fallback", "schema-editor");
  }
  options.host.appendChild(root);

  const lifecycle: WidgetLifecycle = {
    addListener(target, type, handler, listenerOptions) {
      const wrapped: EventListenerOrEventListenerObject =
        typeof handler === "function" ? wrapHandler(handler) : handler;
      target.addEventListener(type, wrapped, listenerOptions);
      tracked.push({ target, type, handler: wrapped, options: listenerOptions });
    },
    onDestroy(fn) {
      destroyers.push(fn);
    },
  };

  const onPatch = (ops: JsonPatchOp[]): void => {
    if (closed || ops.length === 0) return;
    const remapped = remapPatchOps(ops, options.context.field.pointer);
    if (!mountComplete) {
      queued.push(remapped);
      return;
    }
    if (currentBatch) {
      currentBatch.push(...remapped);
      return;
    }
    options.context.onPatch(remapped);
  };

  function wrapHandler(handler: EventListener): EventListener {
    return (event: Event) => {
      if (closed) return;
      const batch: JsonPatchOp[] = [];
      const previous = currentBatch;
      currentBatch = batch;
      try {
        handler(event);
        if (batch.length > 0) options.context.onPatch(batch);
      } catch (err) {
        paintError(root, options.ref, err);
      } finally {
        currentBatch = previous;
      }
    };
  }

  const ctx: WidgetMountContext = {
    ...options.context,
    lifecycle,
    onPatch,
  };

  try {
    if (!options.factory) {
      throw new Error(`widget ${id} has no factory`);
    }
    instance = options.factory.mount(root, ctx);
    mountComplete = true;
    queued.length = 0;
    if (options.diagnostic) paintDiagnostic(root, options.diagnostic);
  } catch (err) {
    queued.length = 0;
    mountComplete = true;
    paintError(root, options.ref, err);
    instance = { destroy() {} };
  }

  return {
    root,
    negotiation: options.negotiation,
    update(next) {
      if (closed) return;
      try {
        instance?.update?.(next);
      } catch (err) {
        paintError(root, options.ref, err);
      }
    },
    destroy() {
      if (closed) return;
      closed = true;
      try {
        instance?.destroy();
      } catch {
        // Destroy must not throw to the page.
      }
      for (const fn of destroyers) {
        try {
          fn();
        } catch {
          // Ignore teardown failures so remaining listeners still drop.
        }
      }
      destroyers.length = 0;
      for (const listener of tracked) {
        listener.target.removeEventListener(listener.type, listener.handler, listener.options);
      }
      tracked.length = 0;
      root.replaceChildren();
      root.remove();
    },
  };
}

export function paintError(host: HTMLElement, ref: WidgetRefLike, err: unknown): void {
  const id = widgetIdOf(ref.name, ref.major);
  let banner = host.querySelector<HTMLElement>("[data-widget-error]");
  if (!banner) {
    banner = document.createElement("div");
    banner.className = "nw-widget__error";
    banner.setAttribute("data-widget-error", "");
    banner.setAttribute("role", "alert");
    host.prepend(banner);
  }
  banner.textContent = `Widget ${id} failed: ${widgetErrorMessage(err)}`;
}

export function paintDiagnostic(host: HTMLElement, message: string): void {
  let note = host.querySelector<HTMLElement>("[data-widget-diagnostic]");
  if (!note) {
    note = document.createElement("aside");
    note.className = "nw-widget__diagnostic";
    note.setAttribute("data-widget-diagnostic", "");
    note.setAttribute("role", "status");
    host.prepend(note);
  }
  note.textContent = message;
}

export function controlId(pointer: string, suffix = ""): string {
  const base = pointer === "" || pointer === "/" ? "root" : pointer.replace(/[^\w]+/g, "-");
  return `nw-widget-${base}${suffix ? `-${suffix}` : ""}`.replace(/-+/g, "-");
}

/** Id of a widget's control, unique when a page shows the same field twice. */
export function widgetControlId(context: Pick<WidgetMountContext, "field" | "idScope">, suffix = ""): string {
  return `${context.idScope ?? ""}${controlId(context.field.pointer, suffix)}`;
}

export function setEnabled(root: HTMLElement, enabled: boolean, readOnly: boolean): void {
  root.querySelectorAll<HTMLElement>("input, select, textarea, button").forEach((node) => {
    if (node.matches("[data-widget-keep-enabled]")) return;
    if (node instanceof HTMLButtonElement || node instanceof HTMLSelectElement) {
      node.disabled = !enabled;
      return;
    }
    if (node instanceof HTMLInputElement || node instanceof HTMLTextAreaElement) {
      node.disabled = !enabled;
      if (readOnly) node.readOnly = true;
    }
  });
}
