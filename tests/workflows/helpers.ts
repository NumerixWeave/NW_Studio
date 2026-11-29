import type {
  Catalog,
  CatalogEntry,
  EvidenceRef,
  Template,
  Workflow,
  WorkflowStep,
} from "../../src/platform/api.generated.ts";
import {
  createDocumentStore,
  createEmptyDocument,
  type SimulationDocument,
} from "../../src/platform/document_store.ts";
import type { AuthoringProfile } from "../../src/authoring/authoring_types.ts";

export function evidence(
  kind: EvidenceRef["kind"],
  reference: string,
  note = ""
): EvidenceRef {
  return { kind, reference, note };
}

export function catalogEntry(
  value: unknown,
  label: string,
  extras: Partial<CatalogEntry> = {}
): CatalogEntry {
  return {
    value,
    label,
    description: extras.description ?? "",
    available: extras.available ?? true,
    unavailable_reason: extras.unavailable_reason ?? "",
    evidence: extras.evidence ?? [],
    ...extras,
  };
}

export function mockCatalog(
  id: string,
  entries: CatalogEntry[],
  extras: Partial<Catalog> = {}
): Catalog {
  return {
    id,
    title: extras.title ?? id,
    revision: extras.revision ?? "rev-1",
    description: extras.description ?? "",
    parameter_schema: extras.parameter_schema ?? null,
    entries,
    ...extras,
  };
}

export function mockTemplate(id: string, extras: Partial<Template> = {}): Template {
  return {
    id,
    title: extras.title ?? id,
    description: extras.description ?? "",
    evidence: extras.evidence ?? [],
    applies_to: extras.applies_to ?? {
      app_id: "mockapp",
      required_capabilities: [],
      schema_version: null,
    },
    body: extras.body ?? { kind: "document", document: { mode: "demo" } },
    ...extras,
  };
}

export function mockStep(id: string, extras: Partial<WorkflowStep> = {}): WorkflowStep {
  return {
    id,
    title: extras.title ?? id,
    description: extras.description ?? "",
    view_id: extras.view_id ?? "case",
    operation_id: extras.operation_id ?? "",
    action_id: extras.action_id ?? "",
    completion: extras.completion ?? [],
    ...extras,
  };
}

export function mockWorkflow(id: string, extras: Partial<Workflow> = {}): Workflow {
  return {
    id,
    title: extras.title ?? id,
    description: extras.description ?? "",
    evidence: extras.evidence ?? [],
    applies_to: extras.applies_to ?? {
      app_id: "mockapp",
      required_capabilities: [],
      schema_version: null,
    },
    seed: extras.seed ?? null,
    steps: extras.steps ?? [mockStep(`${id}-setup`)],
    ...extras,
  };
}

export function documentWith(
  authored: unknown,
  extras: Partial<SimulationDocument> = {}
): SimulationDocument {
  return {
    ...createEmptyDocument(),
    appId: "mockapp",
    schemaId: "mock.schema",
    authored,
    ...extras,
  };
}

export function storeWith(
  authored: unknown,
  extras: Partial<SimulationDocument> = {}
) {
  return createDocumentStore(documentWith(authored, extras));
}

export function tinyProfile(): AuthoringProfile {
  return {
    app_id: "mockapp",
    profile_version: { major: 1, minor: 0, patch: 0 },
    widget_vocabulary_version: { major: 1, minor: 0, patch: 0 },
    document_schema: {
      schema_id: "mock.schema",
      version: { major: 1, minor: 0, patch: 0 },
      revision: "r1",
    },
    views: [
      {
        id: "case",
        title: "Case",
        description: "",
        pages: [
          {
            id: "setup",
            title: "Setup",
            description: "",
            actions: [],
            visible_when: null,
            blocks: [
              {
                id: "main",
                title: "Main",
                description: "",
                kind: "field-group",
                fallback: "optional",
                exposure: "essential",
                visible_when: null,
                completion: [],
                fields: [
                  {
                    pointer: "/mode",
                    label: "Mode",
                    description: "",
                    exposure: "essential",
                    widget: null,
                    catalog_id: "modes",
                    visible_when: null,
                    enabled_when: null,
                  },
                ],
              },
            ],
          },
        ],
      },
    ],
  };
}
