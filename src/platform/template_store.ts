/**
 * Provider templates. Bodies become JSON Patch against DocumentStore only
 * after a user-visible preview.
 */

import type { Template } from "./api.generated.ts";
import type { DocumentStore, SimulationDocument } from "./document_store.ts";
import {
  applyPreviewedPatch,
  previewDocumentPatch,
  seedBodyToPatch,
  type PatchPreview,
} from "./patch_preview.ts";

export interface TemplateStore {
  list(): Template[];
  get(id: string): Template | null;
  replace(templates: readonly Template[]): void;
  seedPatch(id: string): ReturnType<typeof seedBodyToPatch>;
  preview(id: string, store: DocumentStore): PatchPreview;
  apply(id: string, store: DocumentStore, preview: PatchPreview): SimulationDocument;
}

export function createTemplateStore(initial: readonly Template[] = []): TemplateStore {
  let templates = [...initial];

  return {
    list() {
      return [...templates];
    },
    get(id: string) {
      return templates.find((template) => template.id === id) ?? null;
    },
    replace(next) {
      templates = [...next];
    },
    seedPatch(id: string) {
      const template = templates.find((item) => item.id === id);
      if (!template) return [];
      return seedBodyToPatch(template.body);
    },
    preview(id, store) {
      const template = templates.find((item) => item.id === id);
      if (!template) {
        return previewDocumentPatch(store.getState(), [], { kind: "template", id });
      }
      return previewDocumentPatch(store.getState(), seedBodyToPatch(template.body), {
        kind: "template",
        id,
      });
    },
    apply(id, store, preview) {
      if (preview.source?.kind !== "template" || preview.source.id !== id) {
        throw new Error(`preview was not produced for template ${id}`);
      }
      return applyPreviewedPatch(store, preview);
    },
  };
}
