/**
 * Provider workflow list and selection. Studio does not own workflow ids,
 * default values, or recognition — those are provider data.
 */

import type { AuthoringProfile } from "./authoring_types.ts";
import type { EvidenceRef, Workflow } from "../platform/api.generated.ts";
import type { DocumentStore, JsonPatchOp, SimulationDocument } from "../platform/document_store.ts";
import {
  applyPreviewedPatch,
  previewDocumentPatch,
  seedBodyToPatch,
  type PatchPreview,
} from "../platform/patch_preview.ts";

export interface OwnedField {
  pointer: string;
  exposure: string;
  locked: boolean;
  source: "authoring" | "workflow";
  note: string;
  fixedValue?: unknown;
}

export interface WorkflowCardView {
  id: string;
  title: string;
  description: string;
  evidence: EvidenceRef[];
  maturity: string | null;
  gate: string | null;
  gateSatisfied: boolean | null;
  notes: string[];
  selectable: boolean;
}

export interface WorkflowStateStore {
  list(): Workflow[];
  get(id: string): Workflow | null;
  replace(workflows: readonly Workflow[]): void;
  selectedId(): string | null;
  selected(): Workflow | null;
  recognizedId(): string | null;
  select(id: string | null): Workflow | null;
  setRecognizedFromProvider(payload: unknown): string | null;
  card(id: string): WorkflowCardView | null;
  cards(): WorkflowCardView[];
  ownedFields(profile?: AuthoringProfile | null): OwnedField[];
  seedPatch(id: string): JsonPatchOp[];
  previewSeed(id: string, store: DocumentStore): PatchPreview;
  applySeed(id: string, store: DocumentStore, preview: PatchPreview): SimulationDocument;
}

const PROVIDER_WORKFLOW_ID_KEYS = [
  "matched_workflow_id",
  "workflow_id",
  "recognized_workflow_id",
] as const;

export function createWorkflowState(initial: readonly Workflow[] = []): WorkflowStateStore {
  let workflows = [...initial];
  let selectedId: string | null = null;
  let recognizedId: string | null = null;

  const store: WorkflowStateStore = {
    list() {
      return [...workflows];
    },
    get(id) {
      return workflows.find((workflow) => workflow.id === id) ?? null;
    },
    replace(next) {
      workflows = [...next];
      if (selectedId && !workflows.some((workflow) => workflow.id === selectedId)) {
        selectedId = null;
      }
      if (recognizedId && !workflows.some((workflow) => workflow.id === recognizedId)) {
        recognizedId = null;
      }
    },
    selectedId: () => selectedId,
    selected: () => workflows.find((workflow) => workflow.id === selectedId) ?? null,
    recognizedId: () => recognizedId,
    select(id) {
      if (id === null) {
        selectedId = null;
        return null;
      }
      const workflow = workflows.find((item) => item.id === id) ?? null;
      selectedId = workflow ? id : null;
      return workflow;
    },
    setRecognizedFromProvider(payload) {
      recognizedId = workflowIdFromProvider(payload);
      return recognizedId;
    },
    card(id) {
      const workflow = workflows.find((item) => item.id === id);
      return workflow ? projectWorkflowCard(workflow) : null;
    },
    cards() {
      return workflows.map(projectWorkflowCard);
    },
    ownedFields(profile = null) {
      return collectOwnedFields(store.selected(), profile);
    },
    seedPatch(id) {
      const workflow = workflows.find((item) => item.id === id);
      return workflow ? seedBodyToPatch(workflow.seed) : [];
    },
    previewSeed(id, documentStore) {
      const workflow = workflows.find((item) => item.id === id);
      const ops = workflow ? seedBodyToPatch(workflow.seed) : [];
      return previewDocumentPatch(documentStore.getState(), ops, { kind: "workflow", id });
    },
    applySeed(id, documentStore, preview) {
      if (preview.source?.kind !== "workflow" || preview.source.id !== id) {
        throw new Error(`preview was not produced for workflow ${id}`);
      }
      return applyPreviewedPatch(documentStore, preview);
    },
  };
  return store;
}

/** Provider-supplied workflow id only. Never infers from authored document content. */
export function workflowIdFromProvider(payload: unknown): string | null {
  if (payload == null || typeof payload !== "object") return null;
  const record = payload as Record<string, unknown>;
  for (const key of PROVIDER_WORKFLOW_ID_KEYS) {
    const value = record[key];
    if (typeof value === "string" && value.trim()) return value;
  }
  const nested = record.workflow;
  if (nested && typeof nested === "object") {
    const id = (nested as Record<string, unknown>).id;
    if (typeof id === "string" && id.trim()) return id;
  }
  return null;
}

export function projectWorkflowCard(workflow: Workflow): WorkflowCardView {
  const extra = workflow as Workflow & Record<string, unknown>;
  const gateSatisfied = extraBool(extra, "gate_satisfied");
  const notes = [
    ...extraStringList(extra, "notes"),
    ...extraStringList(extra, "reasons"),
  ];
  return {
    id: workflow.id,
    title: workflow.title,
    description: workflow.description ?? "",
    evidence: Array.isArray(workflow.evidence) ? workflow.evidence : [],
    maturity: extraString(extra, "maturity"),
    gate: extraString(extra, "gate"),
    gateSatisfied,
    notes,
    selectable: gateSatisfied !== false,
  };
}

export function collectOwnedFields(
  workflow: Workflow | null,
  profile: AuthoringProfile | null = null
): OwnedField[] {
  const byPointer = new Map<string, OwnedField>();
  if (profile) {
    for (const view of profile.views) {
      for (const page of view.pages) {
        for (const block of page.blocks) {
          for (const field of block.fields) {
            byPointer.set(field.pointer, {
              pointer: field.pointer,
              exposure: field.exposure,
              locked: false,
              source: "authoring",
              note: "",
            });
          }
        }
      }
    }
  }
  if (workflow) {
    for (const field of ownedFromWorkflow(workflow)) {
      const existing = byPointer.get(field.pointer);
      if (existing) {
        byPointer.set(field.pointer, {
          ...existing,
          exposure: field.exposure || existing.exposure,
          locked: existing.locked || field.locked,
          note: field.note || existing.note,
          fixedValue: field.fixedValue ?? existing.fixedValue,
        });
      } else {
        byPointer.set(field.pointer, field);
      }
    }
  }
  return [...byPointer.values()];
}

export function isFieldLocked(fields: readonly OwnedField[], pointer: string): boolean {
  return fields.some((field) => field.pointer === pointer && field.locked);
}

function ownedFromWorkflow(workflow: Workflow): OwnedField[] {
  const extra = workflow as Workflow & Record<string, unknown>;
  const fields: OwnedField[] = [];
  const owned = extra.owned_fields;
  if (Array.isArray(owned)) {
    for (const item of owned) {
      if (!item || typeof item !== "object") continue;
      const rec = item as Record<string, unknown>;
      const pointer = typeof rec.pointer === "string" ? rec.pointer : "";
      if (!pointer.startsWith("/")) continue;
      fields.push({
        pointer,
        exposure: typeof rec.exposure === "string" ? rec.exposure : "essential",
        locked: rec.locked === true || rec.owned === true,
        source: "workflow",
        note: typeof rec.note === "string" ? rec.note : "",
        fixedValue: "fixed_value" in rec ? rec.fixed_value : undefined,
      });
    }
  }
  const exposure = extra.field_exposure;
  if (exposure && typeof exposure === "object" && !Array.isArray(exposure)) {
    for (const [key, value] of Object.entries(exposure as Record<string, unknown>)) {
      if (key.startsWith("/") && typeof value === "string") {
        fields.push({
          pointer: key,
          exposure: value,
          locked: false,
          source: "workflow",
          note: "",
        });
      } else if (Array.isArray(value)) {
        for (const pointer of value) {
          if (typeof pointer === "string" && pointer.startsWith("/")) {
            fields.push({
              pointer,
              exposure: key,
              locked: false,
              source: "workflow",
              note: "",
            });
          }
        }
      }
    }
  }
  return fields;
}

function extraString(record: Record<string, unknown>, key: string): string | null {
  const value = record[key];
  return typeof value === "string" && value.trim() ? value : null;
}

function extraBool(record: Record<string, unknown>, key: string): boolean | null {
  const value = record[key];
  return typeof value === "boolean" ? value : null;
}

function extraStringList(record: Record<string, unknown>, key: string): string[] {
  const value = record[key];
  if (!Array.isArray(value)) return [];
  return value.filter((item): item is string => typeof item === "string" && item.trim().length > 0);
}
