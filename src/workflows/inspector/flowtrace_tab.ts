/**
 * Flowtrace inspector tab: builds the trigger button (the only
 * `include_flowtrace:true` request) and the content element in one panel.
 */

import { initFlowtracePane } from "../../flowtrace_pane.ts";
import type { FormState } from "../../types.ts";
import type { InspectorTab } from "../inspector_tabs.ts";

/** Build the "Flowtrace" tab; `getState` supplies the current FormState on request. */
export function createFlowtraceTab(getState: () => FormState): InspectorTab {
  return {
    id: "flowtrace",
    label: "Flowtrace",
    mount(container) {
      container.replaceChildren();

      const btn = document.createElement("button");
      btn.type = "button";
      btn.textContent = "Show execution path";
      btn.setAttribute("data-flowtrace-trigger", "");
      container.appendChild(btn);

      const content = document.createElement("div");
      content.setAttribute("data-flowtrace-content", "");
      container.appendChild(content);

      initFlowtracePane(content, btn, getState);
    },
  };
}
