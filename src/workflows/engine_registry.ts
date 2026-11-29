/** Protocol `GET /api/apps` projected to string app ids. */

import {
  fetchAppCatalog,
  isSelectableStatus,
  type AppId,
} from "../platform/app_catalog.ts";
import type { EngineInfo, EngineStatus } from "./workflow_types.ts";

export const COMING_SOON_REASON = "coming soon";

/** Fetch the capability inventory and project it into workflow rows. */
export async function fetchEngines(): Promise<EngineInfo[]> {
  const catalog = await fetchAppCatalog();
  return catalog.apps.map(toEngineInfo);
}

function toEngineInfo(app: { appId: AppId; label: string; status: string }): EngineInfo {
  return {
    app: app.appId,
    label: app.label,
    status: isSelectableStatus(app.status) ? "live" : "planned",
  };
}

export function isEngineLive(engine: EngineInfo): boolean {
  return engine.status === "live" || isSelectableStatus(engine.status);
}

/** One engine-switch entry: selectable or not, with the tooltip reason for a disabled engine. */
export interface EngineSwitchEntry {
  app: AppId;
  label: string;
  status: EngineStatus;
  enabled: boolean;
  reason: string | null;
}

/** Project `engines` into switch entries in catalog order; only `live` engines are enabled. */
export function describeEngineSwitch(
  engines: readonly EngineInfo[]
): EngineSwitchEntry[] {
  return engines.map((engine) => {
    const enabled = isEngineLive(engine);
    return {
      app: engine.app,
      label: engine.label,
      status: engine.status,
      enabled,
      reason: enabled ? null : COMING_SOON_REASON,
    };
  });
}
