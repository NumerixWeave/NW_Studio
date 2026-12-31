/**
 * Lazy per-application session. Manifest, schemas, catalogs, templates,
 * operations, and authoring profile load by revision on demand and are
 * discarded on close so they cannot leak across an app switch. Do not use
 * this module to GET protocol `/api/apps`; nested `/api/apps/{id}/...` is safe.
 */

import { capabilityRequest, getNegotiatedProtocol, protocolRangeContains } from "./capability_client.ts";
import type {
  AppManifest,
  AuthoringProfile,
  Catalog,
  OperationSpec,
  SchemaBundle,
  Template,
} from "./api.generated.ts";
import type { AppId } from "./app_catalog.ts";

const WORKFLOWS_SINCE = { major: 1, minor: 2, patch: 0 };

export type SessionRequest = <T>(path: string) => Promise<T>;

export interface AppSession {
  readonly appId: AppId;
  revision: string;
  manifest: AppManifest | null;
  schemas: SchemaBundle[] | null;
  catalogs: Catalog[] | null;
  templates: Template[] | null;
  operations: OperationSpec[] | null;
  authoringProfile: AuthoringProfile | null;
  loadManifest(): Promise<AppManifest>;
  loadSchemas(): Promise<SchemaBundle[]>;
  loadCatalogs(): Promise<Catalog[]>;
  loadTemplates(): Promise<Template[]>;
  loadOperations(): Promise<OperationSpec[]>;
  loadAuthoringProfile(): Promise<AuthoringProfile>;
  /** Ready setups behind the questions of the guided pages; none before protocol 1.2. */
  loadWorkflows(): Promise<unknown[]>;
  close(): void;
}

export function createAppSession(
  appId: AppId,
  request: SessionRequest = defaultRequest
): AppSession {
  let closed = false;
  const session: AppSession = {
    appId,
    revision: "",
    manifest: null,
    schemas: null,
    catalogs: null,
    templates: null,
    operations: null,
    authoringProfile: null,
    async loadManifest() {
      assertOpen();
      if (session.manifest) return session.manifest;
      const manifest = await request<AppManifest>(appPath(appId, "manifest"));
      session.manifest = manifest;
      session.revision = manifest.provider?.revision ?? session.revision;
      return manifest;
    },
    async loadSchemas() {
      assertOpen();
      if (session.schemas) return session.schemas;
      const schemas = await request<SchemaBundle[]>(appPath(appId, "schemas"));
      session.schemas = schemas;
      return schemas;
    },
    async loadCatalogs() {
      assertOpen();
      if (session.catalogs) return session.catalogs;
      const catalogs = await request<Catalog[]>(appPath(appId, "catalogs"));
      session.catalogs = catalogs;
      return catalogs;
    },
    async loadTemplates() {
      assertOpen();
      if (session.templates) return session.templates;
      const templates = await request<Template[]>(appPath(appId, "templates"));
      session.templates = templates;
      return templates;
    },
    async loadOperations() {
      assertOpen();
      if (session.operations) return session.operations;
      const operations = await request<OperationSpec[]>(appPath(appId, "operations"));
      session.operations = operations;
      return operations;
    },
    async loadAuthoringProfile() {
      assertOpen();
      if (session.authoringProfile) return session.authoringProfile;
      const profile = await request<AuthoringProfile>(appPath(appId, "presentation"));
      session.authoringProfile = profile;
      return profile;
    },
    async loadWorkflows() {
      assertOpen();
      const protocol = getNegotiatedProtocol()?.protocol;
      if (!protocol || !protocolRangeContains(protocol, WORKFLOWS_SINCE)) return [];
      return request<unknown[]>(appPath(appId, "workflows"));
    },
    close() {
      closed = true;
      session.revision = "";
      session.manifest = null;
      session.schemas = null;
      session.catalogs = null;
      session.templates = null;
      session.operations = null;
      session.authoringProfile = null;
    },
  };
  return session;

  function assertOpen(): void {
    if (closed) {
      throw new Error(`app session ${appId} is closed`);
    }
  }
}

function defaultRequest<T>(path: string): Promise<T> {
  return capabilityRequest<T>(path);
}

function appPath(appId: AppId, leaf: string): string {
  return `/api/apps/${encodeURIComponent(appId)}/${leaf}`;
}
