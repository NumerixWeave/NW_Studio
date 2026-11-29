/**
 * Opt-in GUI telemetry. DOM interactions, state diffs, NumerixWeave events,
 * fetch lifecycles, console output and uncaught errors share one ordered JSONL
 * session, which the Tauri sink mirrors to the launch terminal.
 */

import { invoke } from "@tauri-apps/api/core";
import { isAbsoluteFilesystemPath, redactPathString } from "./platform/path_privacy.ts";

interface TelemetryStatus {
  enabled: boolean;
  path: string | null;
}

interface TelemetryEvent {
  schemaVersion: 1;
  sessionId: string;
  seq: number;
  timestamp: string;
  elapsedMs: number;
  category: string;
  name: string;
  data?: unknown;
}

export interface TelemetryTarget {
  tag: string;
  id?: string;
  role?: string;
  ariaLabel?: string;
  text?: string;
  fieldPath?: string;
  data?: Record<string, string>;
  value?: unknown;
  checked?: boolean;
  disabled?: boolean;
}

export interface TelemetryStateChange {
  path: string;
  kind: "added" | "removed" | "changed";
  before?: unknown;
  after?: unknown;
}

export interface GuiTelemetryController {
  readonly sessionId: string;
  readonly path: string | null;
  mark: (name: string, data?: unknown) => void;
  captureState: (trigger: string) => void;
  stop: () => void;
}

const REDACTED = "[REDACTED]";
const MAX_STRING = 2_000;
const MAX_ARRAY = 200;
const MAX_KEYS = 300;
const MAX_DEPTH = 14;
const MAX_CHANGES = 300;
const INTERACTIVE_SELECTOR =
  "button,input,select,textarea,summary,a,[role='button'],[role='tab'],[role='option'],[data-knob-input],[data-path]";
const IMPORTANT_KEYS = new Set([
  "Enter",
  "Escape",
  " ",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  "Home",
  "End",
  "PageUp",
  "PageDown",
]);
const SENSITIVE = /(?:password|passwd|secret|token|api[-_]?key|credential|authorization)/i;
const MISSING = Symbol("missing");

let activeRuntime: TelemetryRuntime | null = null;

function newSessionId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `gui-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

function truncate(value: string): string {
  return value.length <= MAX_STRING ? value : `${value.slice(0, MAX_STRING)}…[truncated]`;
}

function isSensitive(path: string): boolean {
  return SENSITIVE.test(path);
}

/** Convert arbitrary application/console values to bounded, JSON-safe data. */
export function sanitizeTelemetryValue(
  value: unknown,
  path = "",
  depth = 0,
  seen: WeakSet<object> = new WeakSet<object>()
): unknown {
  if (isSensitive(path)) return REDACTED;
  if (value === null || typeof value === "boolean") return value;
  if (typeof value === "number") return Number.isFinite(value) ? value : String(value);
  if (typeof value === "string") {
    return truncate(isAbsoluteFilesystemPath(value) ? redactPathString(value) : value);
  }
  if (typeof value === "undefined") return "[undefined]";
  if (typeof value === "bigint") return value.toString();
  if (typeof value === "symbol" || typeof value === "function") return `[${typeof value}]`;
  if (depth >= MAX_DEPTH) return "[max-depth]";

  if (value instanceof Error) {
    return {
      name: value.name,
      message: truncate(value.message),
      stack: value.stack ? truncate(value.stack) : undefined,
    };
  }
  if (typeof Element !== "undefined" && value instanceof Element) {
    return describeTelemetryTarget(value);
  }
  if (value instanceof Date) return value.toISOString();
  if (typeof value !== "object") return String(value);
  if (seen.has(value)) return "[circular]";
  seen.add(value);

  if (Array.isArray(value)) {
    const result = value
      .slice(0, MAX_ARRAY)
      .map((item, index) => sanitizeTelemetryValue(item, `${path}/${index}`, depth + 1, seen));
    if (value.length > MAX_ARRAY) result.push(`[${value.length - MAX_ARRAY} more items]`);
    return result;
  }

  const result: Record<string, unknown> = {};
  const entries = Object.entries(value as Record<string, unknown>);
  for (const [key, item] of entries.slice(0, MAX_KEYS)) {
    result[key] = sanitizeTelemetryValue(item, `${path}/${key}`, depth + 1, seen);
  }
  if (entries.length > MAX_KEYS) result["__truncatedKeys"] = entries.length - MAX_KEYS;
  return result;
}

function elementForTarget(target: EventTarget | Element | null): HTMLElement | null {
  if (!(target instanceof Element)) return null;
  const candidate = target.closest<HTMLElement>(INTERACTIVE_SELECTOR);
  return candidate ?? (target instanceof HTMLElement ? target : null);
}

function privacyText(value: string): string {
  return truncate(isAbsoluteFilesystemPath(value) ? redactPathString(value) : value);
}

function controlValue(element: HTMLElement, identity: string): Pick<TelemetryTarget, "value" | "checked"> {
  if (element instanceof HTMLInputElement) {
    if (isSensitive(identity) || element.type === "password") return { value: REDACTED };
    if (element.type === "checkbox" || element.type === "radio") {
      return { value: privacyText(element.value), checked: element.checked };
    }
    if (element.type === "number" || element.type === "range") {
      return {
        value: {
          raw: privacyText(element.value),
          number:
            element.value === "" || !Number.isFinite(element.valueAsNumber)
              ? null
              : element.valueAsNumber,
        },
      };
    }
    return { value: privacyText(element.value) };
  }
  if (element instanceof HTMLSelectElement) {
    return {
      value: element.multiple
        ? Array.from(element.selectedOptions, (option) => privacyText(option.value))
        : privacyText(element.value),
    };
  }
  if (element instanceof HTMLTextAreaElement) {
    return { value: isSensitive(identity) ? REDACTED : privacyText(element.value) };
  }
  return {};
}

/** Stable, human-readable identity and current value for an interacted control. */
export function describeTelemetryTarget(target: EventTarget | Element | null): TelemetryTarget | null {
  const element = elementForTarget(target);
  if (element === null) return null;
  const fieldPath =
    element.getAttribute("data-knob-input") ??
    element.getAttribute("data-path") ??
    element.getAttribute("name") ??
    undefined;
  const identity = [fieldPath, element.id, element.getAttribute("aria-label")]
    .filter(Boolean)
    .join("/");
  const data = Object.fromEntries(
    Object.entries(element.dataset)
      .filter(([, value]) => value !== undefined)
      .slice(0, 20) as Array<[string, string]>
  );
  const shouldIncludeText =
    element instanceof HTMLButtonElement ||
    element instanceof HTMLAnchorElement ||
    element.tagName === "SUMMARY" ||
    element.getAttribute("role") === "tab" ||
    element.getAttribute("role") === "button";
  const text = shouldIncludeText ? element.textContent?.replace(/\s+/g, " ").trim() : undefined;
  return {
    tag: element.tagName.toLowerCase(),
    ...(element.id ? { id: element.id } : {}),
    ...(element.getAttribute("role") ? { role: element.getAttribute("role")! } : {}),
    ...(element.getAttribute("aria-label")
      ? { ariaLabel: element.getAttribute("aria-label")! }
      : {}),
    ...(text ? { text: truncate(text) } : {}),
    ...(fieldPath ? { fieldPath } : {}),
    ...(Object.keys(data).length > 0 ? { data } : {}),
    ...controlValue(element, identity),
    ...(element.matches(":disabled,[aria-disabled='true']") ? { disabled: true } : {}),
  };
}

function escapePointerPart(part: string): string {
  return part.replace(/~/g, "~0").replace(/\//g, "~1");
}

/** Produce a bounded JSON-pointer diff that explicitly distinguishes deletion. */
export function diffTelemetrySnapshots(before: unknown, after: unknown): TelemetryStateChange[] {
  const changes: TelemetryStateChange[] = [];

  function walk(left: unknown | typeof MISSING, right: unknown | typeof MISSING, path: string): void {
    if (changes.length >= MAX_CHANGES || Object.is(left, right)) return;
    if (left === MISSING) {
      changes.push({ path, kind: "added", after: right });
      return;
    }
    if (right === MISSING) {
      changes.push({ path, kind: "removed", before: left });
      return;
    }
    const leftObject = left !== null && typeof left === "object";
    const rightObject = right !== null && typeof right === "object";
    if (!leftObject || !rightObject || Array.isArray(left) !== Array.isArray(right)) {
      changes.push({ path, kind: "changed", before: left, after: right });
      return;
    }
    const leftRecord = left as Record<string, unknown>;
    const rightRecord = right as Record<string, unknown>;
    const keys = new Set([...Object.keys(leftRecord), ...Object.keys(rightRecord)]);
    for (const key of keys) {
      const childPath = `${path}/${escapePointerPart(key)}`;
      walk(
        Object.prototype.hasOwnProperty.call(leftRecord, key) ? leftRecord[key] : MISSING,
        Object.prototype.hasOwnProperty.call(rightRecord, key) ? rightRecord[key] : MISSING,
        childPath
      );
      if (changes.length >= MAX_CHANGES) break;
    }
  }

  walk(before, after, "");
  return changes;
}

function collectUiState(): unknown {
  const selected = Array.from(
    document.querySelectorAll<HTMLElement>("[aria-selected='true'],[aria-pressed='true'],input:checked")
  ).map((element) => describeTelemetryTarget(element));
  const expanded = Array.from(document.querySelectorAll<HTMLElement>("[aria-expanded]"))
    .map((element) => ({
      target: describeTelemetryTarget(element),
      expanded: element.getAttribute("aria-expanded"),
    }))
    .slice(0, 100);
  const openDetails = Array.from(document.querySelectorAll<HTMLDetailsElement>("details[open]"))
    .map((element) => describeTelemetryTarget(element.querySelector("summary") ?? element))
    .slice(0, 100);
  const disabled = Array.from(
    document.querySelectorAll<HTMLElement>(
      "button:disabled,input:disabled,select:disabled,[aria-disabled='true']"
    )
  )
    .map((element) => describeTelemetryTarget(element))
    .slice(0, 100);
  const workflowRoot = document.querySelector<HTMLElement>("[data-workflow-shell]");
  const materialHost = document.querySelector<HTMLElement>("[data-material-selection]");
  return {
    activeElement: describeTelemetryTarget(document.activeElement),
    selected,
    expanded,
    openDetails,
    disabled,
    shell: workflowRoot
      ? {
          inspectorCollapsed: workflowRoot.getAttribute("data-inspector-collapsed"),
          materialSelection: materialHost?.dataset["materialSelection"] ?? null,
        }
      : null,
  };
}

/** True only for HTTP calls to the local Python sidecar, never Tauri IPC. */
export function isSidecarApiRequest(input: RequestInfo | URL): boolean {
  const urlText = input instanceof Request ? input.url : String(input);
  try {
    const url = new URL(urlText, location.href);
    return url.hostname === "127.0.0.1" && url.pathname.startsWith("/api/");
  } catch {
    return false;
  }
}

class TelemetryRuntime implements GuiTelemetryController {
  readonly sessionId = newSessionId();
  readonly path: string | null;
  private readonly startedAt = performance.now();
  private readonly stateProvider: () => unknown;
  private seq = 0;
  private lastState: unknown = null;
  private pendingWrite: Promise<void> = Promise.resolve();
  private writeFailureReported = false;
  private mutationTimer: ReturnType<typeof setTimeout> | null = null;
  private observer: MutationObserver | null = null;
  private readonly cleanup: Array<() => void> = [];
  private readonly originalFetch = window.fetch.bind(window);
  private readonly originalConsole = {
    log: console.log.bind(console),
    info: console.info.bind(console),
    warn: console.warn.bind(console),
    error: console.error.bind(console),
  };

  constructor(status: TelemetryStatus, stateProvider: () => unknown) {
    this.path = status.path;
    this.stateProvider = stateProvider;
  }

  install(): void {
    this.installDomListeners();
    this.installCustomEventListeners();
    this.installErrorListeners();
    this.installConsoleCapture();
    this.installFetchCapture();
    this.installMutationCapture();
    this.lastState = this.snapshot();
    this.record("lifecycle", "session_started", {
      logPath: this.path,
      location: `${location.pathname}${location.search}`,
      userAgent: navigator.userAgent,
      initialState: this.lastState,
    });
  }

  mark(name: string, data?: unknown): void {
    this.record("marker", name, data);
  }

  captureState(trigger: string): void {
    this.captureStateInternal(trigger, undefined, true);
  }

  stop(): void {
    this.record("lifecycle", "session_stopped");
    this.observer?.disconnect();
    if (this.mutationTimer !== null) clearTimeout(this.mutationTimer);
    for (const remove of this.cleanup.splice(0)) remove();
    window.fetch = this.originalFetch;
    console.log = this.originalConsole.log;
    console.info = this.originalConsole.info;
    console.warn = this.originalConsole.warn;
    console.error = this.originalConsole.error;
    if (activeRuntime === this) activeRuntime = null;
  }

  private snapshot(): unknown {
    return sanitizeTelemetryValue({ application: this.stateProvider(), ui: collectUiState() });
  }

  private record(category: string, name: string, data?: unknown): number {
    const seq = ++this.seq;
    const event: TelemetryEvent = {
      schemaVersion: 1,
      sessionId: this.sessionId,
      seq,
      timestamp: new Date().toISOString(),
      elapsedMs: Math.round(performance.now() - this.startedAt),
      category,
      name,
      ...(data === undefined ? {} : { data: sanitizeTelemetryValue(data) }),
    };
    this.pendingWrite = this.pendingWrite
      .then(() => invoke<void>("record_gui_telemetry", { event }))
      .catch((error) => {
        if (!this.writeFailureReported) {
          this.writeFailureReported = true;
          this.originalConsole.error("[gui-telemetry] sink failed; further failures suppressed", error);
        }
      });
    return seq;
  }

  private captureStateInternal(trigger: string, interactionSeq?: number, force = false): void {
    let next: unknown;
    try {
      next = this.snapshot();
    } catch (error) {
      this.record("error", "state_snapshot_failed", { trigger, error });
      return;
    }
    const changes = diffTelemetrySnapshots(this.lastState, next);
    if (force || changes.length > 0) {
      this.record("state", changes.length === 0 ? "unchanged" : "changed", {
        trigger,
        interactionSeq,
        changeCount: changes.length,
        truncated: changes.length >= MAX_CHANGES,
        changes,
      });
    }
    this.lastState = next;
  }

  private installDomListeners(): void {
    const types = ["click", "input", "change", "submit", "focusin", "keydown"] as const;
    for (const type of types) {
      const listener = (event: Event): void => {
        const keyboard = event instanceof KeyboardEvent ? event : null;
        if (keyboard && !IMPORTANT_KEYS.has(keyboard.key)) return;
        const interactionSeq = this.record("interaction", type, {
          target: describeTelemetryTarget(event.target),
          ...(keyboard
            ? {
                key: keyboard.key,
                altKey: keyboard.altKey,
                ctrlKey: keyboard.ctrlKey,
                metaKey: keyboard.metaKey,
                shiftKey: keyboard.shiftKey,
              }
            : {}),
        });
        const force =
          type === "click" || type === "change" || type === "submit" || type === "keydown";
        setTimeout(() => this.captureStateInternal(`after:${type}`, interactionSeq, force), 0);
      };
      document.addEventListener(type, listener, true);
      this.cleanup.push(() => document.removeEventListener(type, listener, true));
    }
  }

  private installCustomEventListeners(): void {
    for (const type of ["nw:validated", "nw:mesh-loaded"]) {
      const listener = (event: Event): void => {
        const detail = event instanceof CustomEvent ? event.detail : undefined;
        const eventSeq = this.record("application_event", type, { detail });
        setTimeout(() => this.captureStateInternal(`after:${type}`, eventSeq, true), 0);
      };
      document.addEventListener(type, listener, true);
      this.cleanup.push(() => document.removeEventListener(type, listener, true));
    }
  }

  private installErrorListeners(): void {
    const onError = (event: ErrorEvent): void => {
      this.record("error", "uncaught", {
        message: event.message,
        filename: event.filename,
        line: event.lineno,
        column: event.colno,
        error: event.error,
      });
    };
    const onRejection = (event: PromiseRejectionEvent): void => {
      this.record("error", "unhandled_rejection", { reason: event.reason });
    };
    window.addEventListener("error", onError);
    window.addEventListener("unhandledrejection", onRejection);
    this.cleanup.push(() => window.removeEventListener("error", onError));
    this.cleanup.push(() => window.removeEventListener("unhandledrejection", onRejection));
  }

  private installConsoleCapture(): void {
    console.log = (...args: unknown[]) => {
      this.originalConsole.log(...args);
      this.record("console", "log", { args });
    };
    console.info = (...args: unknown[]) => {
      this.originalConsole.info(...args);
      this.record("console", "info", { args });
    };
    console.warn = (...args: unknown[]) => {
      this.originalConsole.warn(...args);
      this.record("console", "warn", { args });
    };
    console.error = (...args: unknown[]) => {
      this.originalConsole.error(...args);
      this.record("console", "error", { args });
    };
  }

  private installFetchCapture(): void {
    window.fetch = async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
      // Tauri commands travel through fetch(http://ipc.localhost/<command>).
      // Observing our own sink command recursively emits another event.
      if (!isSidecarApiRequest(input)) return this.originalFetch(input, init);

      const started = performance.now();
      const method = init?.method ?? (input instanceof Request ? input.method : "GET");
      const urlText = input instanceof Request ? input.url : String(input);
      let endpoint = urlText;
      try {
        const url = new URL(urlText, location.href);
        endpoint = `${url.pathname}${url.search}`;
      } catch {
        endpoint = truncate(urlText);
      }
      const requestSeq = this.record("request", "started", { method, endpoint });
      try {
        const response = await this.originalFetch(input, init);
        this.record("request", "completed", {
          requestSeq,
          method,
          endpoint,
          status: response.status,
          ok: response.ok,
          durationMs: Math.round(performance.now() - started),
        });
        return response;
      } catch (error) {
        this.record("request", "failed", {
          requestSeq,
          method,
          endpoint,
          durationMs: Math.round(performance.now() - started),
          error,
        });
        throw error;
      }
    };
  }

  private installMutationCapture(): void {
    this.observer = new MutationObserver(() => {
      if (this.mutationTimer !== null) clearTimeout(this.mutationTimer);
      this.mutationTimer = setTimeout(() => {
        this.mutationTimer = null;
        this.captureStateInternal("dom_mutation");
      }, 25);
    });
    this.observer.observe(document.documentElement, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: [
        "aria-expanded",
        "aria-pressed",
        "aria-selected",
        "data-inspector-collapsed",
        "data-material-selection",
        "data-status",
        "disabled",
        "hidden",
        "open",
      ],
    });
  }
}

/** Start the singleton telemetry session when the native opt-in flag is set. */
export async function startGuiTelemetry(
  stateProvider: () => unknown
): Promise<GuiTelemetryController | null> {
  if (activeRuntime !== null) return activeRuntime;
  let status: TelemetryStatus;
  try {
    status = await invoke<TelemetryStatus>("gui_telemetry_status");
  } catch {
    // Running under plain Vite/tests or against an older shell: telemetry is
    // optional and must never block application boot.
    return null;
  }
  if (!status?.enabled) return null;
  const runtime = new TelemetryRuntime(status, stateProvider);
  activeRuntime = runtime;
  runtime.install();
  return runtime;
}
