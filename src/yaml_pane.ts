/** Read-only YAML pane; `initYamlPane` re-renders it on `nw:validated`. */

import type { ValidateResponse } from "./types.ts";

const YAML_PRE_ATTR = "data-yaml-pre";

/** Write `yaml` into a read-only `<pre>` inside `container`, reusing an existing one. */
export function renderYaml(yaml: string, container: HTMLElement): void {
  let pre = container.querySelector<HTMLPreElement>(`[${YAML_PRE_ATTR}]`);
  if (!pre) {
    pre = document.createElement("pre");
    pre.setAttribute(YAML_PRE_ATTR, "");
    pre.className = "yaml-output";
    pre.setAttribute("aria-label", "Validated YAML output (read-only)");
    pre.setAttribute("tabindex", "0");
    container.appendChild(pre);
  }
  pre.textContent = yaml ?? "";
}

/** Re-render into `container` on `nw:validated`. Each call adds another listener. */
export function initYamlPane(container: HTMLElement): void {
  document.addEventListener("nw:validated", (ev: Event) => {
    const response = (ev as CustomEvent<ValidateResponse>).detail;
    renderYaml(response.yaml ?? "", container);
  });
}
