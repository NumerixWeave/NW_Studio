import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

export interface GenericClientArtifact {
  interpretAuthoringProfile: (...args: any[]) => any;
  patchPointer: (...args: any[]) => any;
  catalogFromAppsPayload: (...args: any[]) => any;
  createAppSession: (...args: any[]) => any;
  openDocument: (...args: any[]) => Promise<any>;
  saveDocument: (...args: any[]) => Promise<any>;
  createDocumentStore: (...args: any[]) => any;
  toDocumentEnvelopeInput: (...args: any[]) => any;
  createResourceController: (...args: any[]) => any;
  createRunController: (...args: any[]) => any;
  _resetRunControllerForTest: () => void;
}

export async function loadGenericClientArtifact(): Promise<GenericClientArtifact> {
  const configured = process.env["STUDIO_GATE_ARTIFACT"] ?? "dist-gate/generic-client.js";
  const artifact = resolve(process.cwd(), configured);
  if (!existsSync(artifact)) {
    throw new Error(`generic-client gate artifact is missing: ${artifact}`);
  }
  return await import(/* @vite-ignore */ pathToFileURL(artifact).href) as GenericClientArtifact;
}
