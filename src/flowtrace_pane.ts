/**
 * Mermaid execution-trace diagram. Flowtrace is opt-in: only the
 * `#btn-show-flowtrace` button requests `include_flowtrace: true` (the
 * per-edit validate never does), and an `nw:validated` with a null flowtrace
 * does not clear a diagram on screen. Mermaid (~600 KB) is lazy-loaded.
 */

import { api } from "./tauri.ts";
import type { Flowtrace, ValidateResponse } from "./types.ts";
import type { FormState } from "./types.ts";

const MSG_NO_FLOWTRACE = "flowtrace will appear once your config validates — click Show execution path";
const MSG_VALIDATION_FAILED = "Validation must pass before a flowtrace can be computed.";
const MSG_COMPUTING = "Computing execution path… (typically 1–2 min)";
const ZOOM_MIN = 0.5;
const ZOOM_MAX = 3;
const ZOOM_STEP = 0.25;

// Unique counter for the Mermaid render target id.
let _mermaidIdCounter = 0;

type MermaidInstance = {
  initialize: (cfg: Record<string, unknown>) => void;
  render: (id: string, src: string) => Promise<{ svg: string }>;
};

let _mermaid: MermaidInstance | null = null;

async function getMermaid(): Promise<MermaidInstance> {
  if (_mermaid) return _mermaid;
  // Lazy import keeps Mermaid out of the main bundle; tests vi.mock('mermaid').
  const mod = await import("mermaid");
  const mermaidLib = (mod.default ?? mod) as MermaidInstance;
  mermaidLib.initialize({
    startOnLoad: false,
    theme: "neutral",
    securityLevel: "loose",
  });
  _mermaid = mermaidLib;
  return mermaidLib;
}

let _debounceTimer: ReturnType<typeof setTimeout> | null = null;
const RENDER_DEBOUNCE_MS = 300;

/** Render `preview` (or the placeholder when null), debounced 300 ms against Mermaid thrash. */
export function renderFlowtrace(
  preview: Flowtrace | null,
  container: HTMLElement,
  openWhenReady = false
): void {
  if (_debounceTimer !== null) clearTimeout(_debounceTimer);
  _debounceTimer = setTimeout(() => {
    _debounceTimer = null;
    void _doRender(preview, container, openWhenReady);
  }, RENDER_DEBOUNCE_MS);
}

/** Undebounced render for tests. @internal */
export async function _renderFlowtraceNow(
  preview: Flowtrace | null,
  container: HTMLElement
): Promise<void> {
  await _doRender(preview, container);
}

async function _doRender(
  preview: Flowtrace | null,
  container: HTMLElement,
  openWhenReady = false
): Promise<void> {
  container.replaceChildren();

  if (!preview) {
    const p = document.createElement("p");
    p.className = "flowtrace-placeholder";
    p.setAttribute("data-flowtrace-placeholder", "");
    p.textContent = MSG_NO_FLOWTRACE;
    container.appendChild(p);
    return;
  }

  const { mermaid_src, decisions } = preview;

  try {
    const mermaid = await getMermaid();
    const id = `mermaid-flowtrace-${++_mermaidIdCounter}`;

    const { svg } = await mermaid.render(id, mermaid_src);

    const launcher = document.createElement("section");
    launcher.className = "flowtrace-launcher";

    const launcherCopy = document.createElement("div");
    const launcherTitle = document.createElement("strong");
    launcherTitle.textContent = "Execution path ready";
    const launcherHint = document.createElement("span");
    launcherHint.textContent = "Open the full-size diagram to scroll and zoom.";
    launcherCopy.append(launcherTitle, launcherHint);

    const openButton = document.createElement("button");
    openButton.type = "button";
    openButton.className = "flowtrace-open-button";
    openButton.setAttribute("data-flowtrace-open", "");
    openButton.textContent = "Open flowchart";
    openButton.addEventListener("click", () => {
      openFlowtraceModal(svg, openButton);
    });

    launcher.append(launcherCopy, openButton);
    container.appendChild(launcher);
    if (openWhenReady) openFlowtraceModal(svg, openButton);
  } catch (err) {
    console.error("[flowtrace_pane] Mermaid render failed:", err);
    const errEl = document.createElement("pre");
    errEl.className = "flowtrace-mermaid-error";
    errEl.setAttribute("data-flowtrace-error", "");
    errEl.textContent = `Mermaid render error: ${String(err)}\n\nSource:\n${mermaid_src}`;
    container.appendChild(errEl);
  }

  if (Array.isArray(decisions) && decisions.length > 0) {
    const section = document.createElement("section");
    section.className = "flowtrace-decisions";
    section.setAttribute("data-flowtrace-decisions", "");

    const heading = document.createElement("h3");
    heading.textContent = "Decisions";
    section.appendChild(heading);

    const list = document.createElement("div");
    list.className = "flowtrace-decision-list";
    for (const decision of decisions) {
      list.appendChild(renderDecision(decision));
    }
    section.appendChild(list);
    container.appendChild(section);
  }
}

function decisionRecord(decision: unknown): Record<string, unknown> | null {
  if (decision !== null && typeof decision === "object" && !Array.isArray(decision)) {
    return decision as Record<string, unknown>;
  }
  if (typeof decision !== "string") return null;

  const candidate = decision.trim().replace(/^[-*]\s+/, "").replace(/\\_/g, "_");
  if (!candidate.startsWith("{")) return null;
  try {
    const parsed: unknown = JSON.parse(candidate);
    return parsed !== null && typeof parsed === "object" && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function renderDecision(decision: unknown): HTMLElement {
  const card = document.createElement("article");
  card.className = "flowtrace-decision";

  const record = decisionRecord(decision);
  if (!record) {
    const text = document.createElement("p");
    text.textContent = String(decision);
    card.appendChild(text);
    return card;
  }

  const title = document.createElement("h4");
  title.textContent = String(record.decision ?? "Decision");
  card.appendChild(title);

  const details = document.createElement("dl");
  const fields: Array<[string, unknown]> = [
    ["Selected", record.selected],
    ["Value", record.value],
    ["Source", record.source],
  ];
  for (const [label, value] of fields) {
    if (value === undefined || value === null || value === "") continue;
    const term = document.createElement("dt");
    term.textContent = label;
    const description = document.createElement("dd");
    description.textContent = String(value);
    details.append(term, description);
  }
  card.appendChild(details);
  return card;
}

function svgCanvasSize(svg: SVGSVGElement | null): { width: number; height: number } {
  const viewBox = svg?.getAttribute("viewBox")?.trim().split(/[ ,]+/).map(Number) ?? [];
  const viewWidth = viewBox.length === 4 && Number.isFinite(viewBox[2]) ? viewBox[2] : 0;
  const viewHeight = viewBox.length === 4 && Number.isFinite(viewBox[3]) ? viewBox[3] : 0;
  if (viewWidth > 0 && viewHeight > 0) {
    const width = Math.max(1200, viewWidth);
    return { width, height: Math.max(320, width * (viewHeight / viewWidth)) };
  }
  return { width: 1400, height: 700 };
}

function openFlowtraceModal(svgMarkup: string, restoreFocus?: HTMLElement): void {
  document.querySelector<HTMLElement>("[data-flowtrace-modal]")?.remove();

  const overlay = document.createElement("div");
  overlay.className = "flowtrace-modal";
  overlay.setAttribute("data-flowtrace-modal", "");
  overlay.setAttribute("role", "dialog");
  overlay.setAttribute("aria-modal", "true");
  overlay.setAttribute("aria-labelledby", "flowtrace-modal-title");

  const panel = document.createElement("section");
  panel.className = "flowtrace-modal-panel";

  const header = document.createElement("header");
  header.className = "flowtrace-modal-header";
  const title = document.createElement("h2");
  title.id = "flowtrace-modal-title";
  title.textContent = "Execution path";
  const panHint = document.createElement("p");
  panHint.className = "flowtrace-pan-hint";
  panHint.id = "flowtrace-pan-hint";
  panHint.textContent = "Scroll or drag to pan · Ctrl/Cmd + wheel to zoom";
  const heading = document.createElement("div");
  heading.className = "flowtrace-modal-heading";
  heading.append(title, panHint);

  const controls = document.createElement("div");
  controls.className = "flowtrace-zoom-controls";
  const zoomLabel = document.createElement("output");
  zoomLabel.className = "flowtrace-zoom-label";
  zoomLabel.setAttribute("data-flowtrace-zoom-label", "");
  zoomLabel.setAttribute("aria-live", "polite");

  const button = (label: string, action: string): HTMLButtonElement => {
    const element = document.createElement("button");
    element.type = "button";
    element.setAttribute(`data-flowtrace-${action}`, "");
    element.setAttribute("aria-label", label);
    element.title = label;
    return element;
  };
  const zoomOut = button("Zoom out", "zoom-out");
  zoomOut.textContent = "−";
  const zoomReset = button("Reset zoom", "zoom-reset");
  zoomReset.textContent = "Reset";
  const zoomIn = button("Zoom in", "zoom-in");
  zoomIn.textContent = "+";
  const close = button("Close execution path", "close");
  close.className = "flowtrace-modal-close";
  close.textContent = "×";
  controls.append(zoomOut, zoomLabel, zoomReset, zoomIn, close);
  header.append(heading, controls);

  const viewport = document.createElement("div");
  viewport.className = "flowtrace-modal-viewport";
  viewport.setAttribute("data-flowtrace-viewport", "");
  viewport.tabIndex = 0;
  viewport.setAttribute("aria-label", "Scrollable execution path diagram");
  viewport.setAttribute("aria-describedby", panHint.id);

  const stage = document.createElement("div");
  stage.className = "flowtrace-modal-stage";
  stage.setAttribute("data-flowtrace-stage", "");
  const canvas = document.createElement("div");
  canvas.className = "flowtrace-modal-canvas";
  canvas.setAttribute("data-flowtrace-diagram", "");
  canvas.innerHTML = svgMarkup;
  stage.appendChild(canvas);
  viewport.appendChild(stage);
  panel.append(header, viewport);
  overlay.appendChild(panel);
  document.body.appendChild(overlay);
  document.body.classList.add("flowtrace-modal-open");

  const base = svgCanvasSize(canvas.querySelector("svg"));
  let zoom = 1;
  const applyZoom = (): void => {
    zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, zoom));
    stage.style.width = `${base.width * zoom}px`;
    stage.style.height = `${base.height * zoom}px`;
    canvas.style.width = `${base.width}px`;
    canvas.style.height = `${base.height}px`;
    canvas.style.transform = `scale(${zoom})`;
    stage.dataset.zoom = String(zoom);
    zoomLabel.value = `${Math.round(zoom * 100)}%`;
    zoomOut.disabled = zoom <= ZOOM_MIN;
    zoomIn.disabled = zoom >= ZOOM_MAX;
  };

  const dismiss = (): void => {
    document.removeEventListener("keydown", onKeyDown);
    overlay.remove();
    document.body.classList.remove("flowtrace-modal-open");
    restoreFocus?.focus();
  };
  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key === "Escape") dismiss();
  };

  zoomOut.addEventListener("click", () => {
    zoom -= ZOOM_STEP;
    applyZoom();
  });
  zoomIn.addEventListener("click", () => {
    zoom += ZOOM_STEP;
    applyZoom();
  });
  zoomReset.addEventListener("click", () => {
    zoom = 1;
    applyZoom();
  });
  close.addEventListener("click", dismiss);
  overlay.addEventListener("click", (event) => {
    if (event.target === overlay) dismiss();
  });
  viewport.addEventListener(
    "wheel",
    (event) => {
      if (event.ctrlKey || event.metaKey) {
        event.preventDefault();
        zoom += event.deltaY < 0 ? ZOOM_STEP : -ZOOM_STEP;
        applyZoom();
        return;
      }

      const horizontalOverflow = viewport.scrollWidth > viewport.clientWidth;
      const verticalOverflow = viewport.scrollHeight > viewport.clientHeight;
      const verticalWheel = Math.abs(event.deltaY) > Math.abs(event.deltaX);
      if (horizontalOverflow && verticalWheel && (!verticalOverflow || event.shiftKey)) {
        event.preventDefault();
        viewport.scrollLeft += event.deltaY;
      }
    },
    { passive: false }
  );

  let isPanning = false;
  let panStartX = 0;
  let panStartY = 0;
  let panStartLeft = 0;
  let panStartTop = 0;
  viewport.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    isPanning = true;
    panStartX = event.clientX;
    panStartY = event.clientY;
    panStartLeft = viewport.scrollLeft;
    panStartTop = viewport.scrollTop;
    viewport.classList.add("flowtrace-modal-viewport--panning");
    if (typeof event.pointerId === "number") viewport.setPointerCapture?.(event.pointerId);
  });
  viewport.addEventListener("pointermove", (event) => {
    if (!isPanning) return;
    viewport.scrollLeft = panStartLeft - (event.clientX - panStartX);
    viewport.scrollTop = panStartTop - (event.clientY - panStartY);
  });
  const stopPanning = (event: PointerEvent): void => {
    if (!isPanning) return;
    isPanning = false;
    viewport.classList.remove("flowtrace-modal-viewport--panning");
    if (
      typeof event.pointerId === "number" &&
      viewport.hasPointerCapture?.(event.pointerId)
    ) {
      viewport.releasePointerCapture?.(event.pointerId);
    }
  };
  viewport.addEventListener("pointerup", stopPanning);
  viewport.addEventListener("pointercancel", stopPanning);
  document.addEventListener("keydown", onKeyDown);
  applyZoom();
  close.focus();
}

/** Wire the "Show execution path" button, the only caller of `include_flowtrace: true`. */
export function initFlowtracePane(
  container: HTMLElement,
  btn: HTMLElement,
  getState: () => FormState
): void {
  void _doRender(null, container);

  btn.addEventListener("click", () => {
    void runFlowtrace(container, btn, getState);
  });
}

async function runFlowtrace(
  container: HTMLElement,
  btn: HTMLElement,
  getState: () => FormState
): Promise<void> {
  container.replaceChildren();
  const spinner = document.createElement("p");
  spinner.className = "flowtrace-computing";
  spinner.setAttribute("data-flowtrace-computing", "");
  spinner.textContent = MSG_COMPUTING;
  container.appendChild(spinner);
  btn.setAttribute("disabled", "");

  try {
    const response = await api<ValidateResponse>("/api/validate", {
      config: getState(),
      include_flowtrace: true,
    });

    if (response.errors && response.errors.length > 0) {
      container.replaceChildren();
      const p = document.createElement("p");
      p.className = "flowtrace-placeholder";
      p.setAttribute("data-flowtrace-placeholder", "");
      p.textContent = MSG_VALIDATION_FAILED;
      container.appendChild(p);
    } else {
      // Debounced entry: repeated clicks coalesce into one Mermaid render.
      renderFlowtrace(response.flowtrace, container, true);
    }
  } catch (err) {
    console.error("[flowtrace_pane] flowtrace request failed:", err);
    container.replaceChildren();
    const p = document.createElement("p");
    p.className = "flowtrace-placeholder flowtrace-placeholder--error";
    p.textContent = `Error computing flowtrace: ${String(err)}`;
    container.appendChild(p);
  } finally {
    btn.removeAttribute("disabled");
  }
}

/** Reset the memoised Mermaid instance. @internal */
export function _resetMermaidForTest(): void {
  _mermaid = null;
}
