/** Provider-neutral Studio API surface bundled for the post-build onboarding gate. */
export { interpretAuthoringProfile, patchPointer } from "./authoring/authoring_runtime.ts";
export { catalogFromAppsPayload } from "./platform/app_catalog.ts";
export { createAppSession } from "./platform/app_session.ts";
export { openDocument, saveDocument } from "./platform/document_controller.ts";
export { createDocumentStore, toDocumentEnvelopeInput } from "./platform/document_store.ts";
export { createResourceController } from "./platform/resource_controller.ts";
export { createRunController } from "./platform/run_client.ts";
export { _resetRunControllerForTest } from "./platform/run_store.ts";
