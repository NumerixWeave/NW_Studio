import type {
  Diagnostic,
  EvaluationResult,
  SuggestedFix,
  UiStateRef,
} from "../../src/platform/api.generated.ts";
import {
  createEmptyDocument,
  type SimulationDocument,
} from "../../src/platform/document_store.ts";

export function envelope(authored: unknown, extras: Record<string, unknown> = {}) {
  return {
    app_id: "mockapp",
    schema_id: "mock.schema",
    schema_version: { major: 1, minor: 0, patch: 0 },
    authored,
    normalized: authored,
    provider_revision: "rev-1",
    source: null,
    ...extras,
  };
}

export function sampleDocument(authored: unknown = { name: "case" }): SimulationDocument {
  return {
    ...createEmptyDocument(),
    appId: "mockapp",
    schemaId: "mock.schema",
    schemaVersion: { major: 1, minor: 0, patch: 0 },
    authored,
    providerRevision: "rev-1",
  };
}

export function evaluationResult(
  extras: Partial<EvaluationResult> & { authored?: unknown } = {}
): EvaluationResult {
  const authored = extras.authored ?? { name: "rewritten" };
  return {
    valid: extras.valid ?? true,
    diagnostics: extras.diagnostics ?? [],
    suggested_fixes: extras.suggested_fixes ?? [],
    ui_state: extras.ui_state ?? [],
    document: extras.document ?? envelope(authored),
  };
}

export function diagnostic(partial: Partial<Diagnostic> & { message: string; code?: string }): Diagnostic {
  return {
    code: partial.code ?? "provider.rule",
    message: partial.message,
    pointer: partial.pointer ?? "",
    normalized_pointer: partial.normalized_pointer ?? null,
    severity: partial.severity ?? "error",
    source: partial.source ?? "provider",
    span: partial.span ?? null,
    fixes: partial.fixes ?? [],
    details: partial.details ?? {},
  };
}

export function uiField(
  pointer: string,
  extras: Partial<UiStateRef> & Record<string, unknown> = {}
): UiStateRef {
  return {
    pointer,
    visible: extras.visible ?? true,
    enabled: extras.enabled ?? true,
    reason: extras.reason ?? "",
    state: extras.state ?? "supported",
    ...extras,
  };
}

export function suggestedFix(
  title: string,
  patch: SuggestedFix["patch"],
  extras: Partial<SuggestedFix> = {}
): SuggestedFix {
  return {
    title,
    patch,
    description: extras.description ?? "",
    safe: extras.safe ?? true,
  };
}
