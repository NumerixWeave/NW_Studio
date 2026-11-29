/**
 * YAML inspector tab. Mounts `yaml_pane` immediately so its `nw:validated`
 * listener is registered with the other inspector tabs.
 */

import { initYamlPane } from "../../yaml_pane.ts";
import type { InspectorTab } from "../inspector_tabs.ts";

export function createYamlTab(): InspectorTab {
  return {
    id: "yaml",
    label: "YAML",
    mount(container) {
      initYamlPane(container);
    },
  };
}
