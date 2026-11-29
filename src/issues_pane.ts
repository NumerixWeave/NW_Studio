/**
 * Validation errors and lesson hints panel, re-rendered on `nw:validated`.
 * Clicking an entry focuses the form input at its data-path
 * (`loc.join('/')`), queried from the live DOM because the form re-renders.
 */

import type { ErrorEntry, Lesson, ValidateResponse } from "./types.ts";

export interface RenderIssuesOptions {
  /** Root searched for `[data-path]` on focus; defaults to `#mount-form-sections` or `document.body`. */
  formRoot?: HTMLElement | null;
}

/** Render errors and lesson hints into `container`, replacing previous content. */
export function renderIssues(
  errors: ErrorEntry[],
  lessons: Lesson[],
  container: HTMLElement,
  opts: RenderIssuesOptions = {}
): void {
  container.replaceChildren();

  const formRoot = opts.formRoot ?? document.getElementById("mount-form-sections") ?? document.body;

  if ((errors?.length ?? 0) === 0 && (lessons?.length ?? 0) === 0) {
    const empty = document.createElement("p");
    empty.className = "issues-empty";
    empty.setAttribute("data-issues-empty", "");
    empty.textContent = "No issues. ✓";
    container.appendChild(empty);
    return;
  }

  if (errors?.length > 0) {
    const section = document.createElement("section");
    section.className = "issues-section issues-errors";
    section.setAttribute("data-issues-section", "errors");

    const heading = document.createElement("h3");
    heading.textContent = "Errors";
    heading.className = "issues-heading";
    section.appendChild(heading);

    const list = document.createElement("ul");
    list.className = "issues-list";

    for (const err of errors) {
      const li = buildErrorEntry(err, formRoot);
      list.appendChild(li);
    }
    section.appendChild(list);
    container.appendChild(section);
  }

  if (lessons?.length > 0) {
    const section = document.createElement("section");
    section.className = "issues-section issues-hints";
    section.setAttribute("data-issues-section", "hints");

    const heading = document.createElement("h3");
    heading.textContent = "Hints";
    heading.className = "issues-heading";
    section.appendChild(heading);

    const list = document.createElement("ul");
    list.className = "issues-list";

    for (const lesson of lessons) {
      const li = buildLessonEntry(lesson, formRoot);
      list.appendChild(li);
    }
    section.appendChild(list);
    container.appendChild(section);
  }
}

function buildErrorEntry(err: ErrorEntry, formRoot: HTMLElement): HTMLLIElement {
  const li = document.createElement("li");
  li.className = "issues-entry issues-entry--error";
  li.setAttribute("data-issues-entry", "error");

  const badge = document.createElement("span");
  badge.className = "issues-badge issues-badge--error";
  badge.textContent = "error";
  li.appendChild(badge);

  const path = err.loc.join("/");
  const pathEl = document.createElement("span");
  pathEl.className = "issues-path";
  pathEl.textContent = path;
  li.appendChild(pathEl);

  const msg = document.createElement("span");
  msg.className = "issues-msg";
  msg.textContent = err.msg;
  li.appendChild(msg);

  li.setAttribute("data-focus-path", path);
  li.setAttribute("tabindex", "0");
  li.setAttribute("role", "button");
  li.setAttribute("aria-label", `Go to ${path}: ${err.msg}`);

  const focusTarget = (): void => focusFieldByPath(path, formRoot);
  li.addEventListener("click", focusTarget);
  li.addEventListener("keydown", (ev: KeyboardEvent) => {
    if (ev.key === "Enter" || ev.key === " ") {
      // Space must activate the control, not scroll the page.
      ev.preventDefault();
      focusTarget();
    }
  });

  return li;
}

function buildLessonEntry(lesson: Lesson, formRoot: HTMLElement): HTMLLIElement {
  const li = document.createElement("li");
  li.className = `issues-entry issues-entry--${lesson.severity}`;
  li.setAttribute("data-issues-entry", "hint");
  li.setAttribute("data-lesson-id", String(lesson.id));

  const badge = document.createElement("span");
  badge.className = `issues-badge issues-badge--${lesson.severity}`;
  badge.textContent = lesson.severity;
  li.appendChild(badge);

  const titleEl = document.createElement("span");
  titleEl.className = "issues-title";
  titleEl.textContent = lesson.title;
  li.appendChild(titleEl);

  const msg = document.createElement("span");
  msg.className = "issues-msg";
  msg.textContent = lesson.message;
  li.appendChild(msg);

  // Lesson field paths are dotted ("physics.damage.pf_type"); data-paths use slashes.
  const rawFieldPath =
    lesson.trigger &&
    typeof lesson.trigger === "object" &&
    "field_path" in lesson.trigger &&
    typeof (lesson.trigger as Record<string, unknown>)["field_path"] === "string"
      ? (lesson.trigger as Record<string, unknown>)["field_path"] as string
      : null;

  const fieldPath = rawFieldPath !== null ? rawFieldPath.replace(/\./g, "/") : null;

  if (fieldPath) {
    li.setAttribute("data-focus-path", fieldPath);
    li.setAttribute("tabindex", "0");
    li.setAttribute("role", "button");
    li.setAttribute("aria-label", `Go to ${fieldPath}: ${lesson.title}`);

    const focusTarget = (): void => focusFieldByPath(fieldPath, formRoot);
    li.addEventListener("click", focusTarget);
    li.addEventListener("keydown", (ev: KeyboardEvent) => {
      if (ev.key === "Enter" || ev.key === " ") {
        // Space must not scroll the page.
        ev.preventDefault();
        focusTarget();
      }
    });
  }

  return li;
}

/** Scroll to and focus the form input whose `data-path` is `path`. */
export function focusFieldByPath(path: string, formRoot: HTMLElement): void {
  const escaped = cssEscape(path);
  const el = formRoot.querySelector<HTMLElement>(`[data-path="${escaped}"]`);
  if (!el) return;
  if (typeof el.scrollIntoView === "function") {
    el.scrollIntoView({ behavior: "smooth", block: "nearest" });
  }
  el.focus();
}

/** Minimal CSS attribute-value escape (mirrors form_renderer.ts). */
function cssEscape(value: string): string {
  if (typeof CSS !== "undefined" && typeof CSS.escape === "function") {
    return CSS.escape(value);
  }
  return value.replace(/["\\]/g, "\\$&");
}

/** Re-render the issues pane on every `nw:validated`. Call once at boot. */
export function initIssuesPane(container: HTMLElement, opts: RenderIssuesOptions = {}): void {
  document.addEventListener("nw:validated", (ev: Event) => {
    const response = (ev as CustomEvent<ValidateResponse>).detail;
    renderIssues(response.errors ?? [], response.lessons_hits ?? [], container, opts);
  });
}
