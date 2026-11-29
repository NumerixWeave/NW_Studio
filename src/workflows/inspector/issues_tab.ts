/**
 * Issues inspector tab. Mounts `issues_pane` immediately so its
 * `nw:validated` listener is registered with the other inspector tabs.
 */

import { initIssuesPane, type RenderIssuesOptions } from "../../issues_pane.ts";
import type { InspectorTab } from "../inspector_tabs.ts";

/** Build the "Issues" tab; `opts.formRoot` is passed through to `initIssuesPane`. */
export function createIssuesTab(opts: RenderIssuesOptions = {}): InspectorTab {
  return {
    id: "issues",
    label: "Issues",
    mount(container) {
      initIssuesPane(container, opts);
    },
  };
}
