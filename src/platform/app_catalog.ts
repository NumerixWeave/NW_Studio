/**
 * Discovered application catalog. App ids are opaque strings supplied by the
 * capability service — Studio does not own a closed id union.
 */

import { capabilityRequest } from "./capability_client.ts";
import type { AppInventory, AppStatus, InstalledApp } from "./api.generated.ts";

/** Opaque application id from the capability service. */
export type AppId = string;

/** One catalog entry. `status` is whatever the source envelope supplied. */
export interface CatalogApp {
  appId: AppId;
  label: string;
  status: string;
}

export interface AppCatalog {
  apps: CatalogApp[];
}

/** Read the installed-app inventory through the versioned capability endpoint. */
export async function fetchAppCatalog(): Promise<AppCatalog> {
  return catalogFromAppsPayload(await capabilityRequest<AppInventory>("/api/apps"));
}

/** Interpret the protocol inventory without any application-specific fallback. */
export function catalogFromAppsPayload(payload: AppInventory): AppCatalog {
  return catalogFromProtocolInventory(payload);
}

/**
 * Build a catalog from protocol `AppInventory`. Tests for arbitrary ids
 * (`mockapp`) must use this path — not the overlay adapter.
 */
export function catalogFromProtocolInventory(inventory: AppInventory): AppCatalog {
  const rows = Array.isArray(inventory.apps) ? inventory.apps : [];
  return { apps: rows.map(installedAppToCatalog) };
}

export function firstReadyAppId(catalog: AppCatalog): AppId | null {
  const ready = catalog.apps.find((app) => isSelectableStatus(app.status));
  return ready?.appId ?? null;
}

export function isSelectableStatus(status: string): boolean {
  return status === "live" || status === "ready" || status === "authoring_only";
}

function installedAppToCatalog(row: InstalledApp): CatalogApp {
  const appId = row.app_id;
  // A service before protocol 1.4 has the title of the manifest only.
  const name = [row.label, row.manifest?.title].find((text) => typeof text === "string" && text.trim() !== "");
  return {
    appId,
    label: name ?? appId,
    status: (row.status ?? "") as AppStatus | string,
  };
}
