/**
 * Complete/expert editor mount and the state⇄YAML seam. JSON Schema documents
 * use `renderSchemaEditor`, FieldSpec documents `form_renderer`. `formState` is
 * the source of truth; YAML is a read-only projection, and the only YAML-to-state
 * path is whole-document File → Open.
 */

import { renderForm } from "../form_renderer.ts";
import type {
  FormBinding,
  RenderFormOptions,
  ValidatedCallback,
} from "../form_renderer.ts";
import type { Diagnostic, UiStateRef } from "../platform/api.generated.ts";
import { asFormState, type JsonPatchOp } from "../platform/document_store.ts";
import {
  isFormSpecLike,
  isJsonSchemaLike,
  renderSchemaEditor,
  type SchemaEditorBinding,
} from "../schema/schema_editor.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import { formatPointer } from "../schema/schema_pointer.ts";
import type { ErrorEntry, FormStateValue } from "../types.ts";
import type { FormSpec, FormState, ValidateResponse } from "./workflow_types.ts";

export const EXPERT_EDITOR_CONTRACT_DOC =
  "gui/docs/expert_editor_round_trip_contract.md";

/** The `document` event the validate round-trip is projected on (the YAML and issues panes listen). */
export const VALIDATED_EVENT = "nw:validated";

export type ConflictWinner = "workflow_state";

/** Who wins when state and YAML disagree: workflow state, always. */
export const CONFLICT_WINNER: ConflictWinner = "workflow_state";

/** Dispatch a validate response on `nw:validated` for the read-only YAML tab. */
export function projectValidatedYaml(
  response: ValidateResponse,
  target: EventTarget = document
): void {
  target.dispatchEvent(
    new CustomEvent<ValidateResponse>(VALIDATED_EVENT, { detail: response })
  );
}

export interface ExpertEditorOptions {
  /** Called after the YAML projection, so the shell can route errors and lessons. */
  onValidated?: ValidatedCallback;
  /** Override the validate transport; never requests `include_flowtrace:true`. */
  validate?: RenderFormOptions["validate"];
  debounceMs?: number;
  eventTarget?: EventTarget;
  /** Forwarded to `form_renderer`; the shell applies DocumentStore patches from it. */
  onStateChange?: (path: string, value: FormStateValue) => void;
  /** JSON Schema 2020-12 root; when set, mounts the schema editor instead of the FieldSpec form. */
  schema?: JsonSchema;
  diagnostics?: Diagnostic[];
  uiState?: readonly UiStateRef[];
  onPatch?: (ops: JsonPatchOp[]) => void;
  variantChoices?: Map<string, number>;
}

export interface ExpertEditorHandle {
  /** Path index keyed by RFC 6901 pointers for schema mounts, slash paths without a leading `/` otherwise. */
  binding: FormBinding;
  unboundIssues?: () => Diagnostic[];
  applyDiagnostics?: (diagnostics: Diagnostic[]) => Diagnostic[];
  schemaBinding?: SchemaEditorBinding;
}

/** Mount the schema editor when a schema is supplied, otherwise `form_renderer` (which writes `formState` in place). */
export function mountExpertEditor(
  spec: FormSpec | JsonSchema,
  formState: FormState | unknown,
  container: HTMLElement,
  opts: ExpertEditorOptions = {}
): ExpertEditorHandle {
  const target = opts.eventTarget ?? document;
  const schema = opts.schema ?? (isJsonSchemaLike(spec) ? spec : undefined);

  if (schema !== undefined) {
    const schemaBinding = renderSchemaEditor({
      schema,
      document: formState,
      container,
      diagnostics: opts.diagnostics,
      uiState: opts.uiState,
      variantChoices: opts.variantChoices,
      onPatch: opts.onPatch,
      // `onPatch` already reports the same edit; a second write would undo removals.
      onStateChange: opts.onStateChange && !opts.onPatch
        ? (pointer, value) => opts.onStateChange?.(pointer, value as FormStateValue)
        : undefined,
      debounceMs: opts.debounceMs,
      validate: opts.validate,
      onValidated: (response) => {
        projectValidatedYaml(response, target);
        opts.onValidated?.(response);
      },
    });
    const binding: FormBinding = {
      state: asFormState(schemaBinding.workingCopy()) as FormState,
      pathIndex: schemaBinding.pathIndex,
      applyReveals: () => undefined,
      applyErrors: (errors: ErrorEntry[]) => {
        schemaBinding.applyDiagnostics(errors.map(errorEntryToDiagnostic));
      },
      scheduleValidate: schemaBinding.scheduleValidate,
    };
    return {
      binding,
      unboundIssues: schemaBinding.unboundIssues,
      applyDiagnostics: schemaBinding.applyDiagnostics,
      schemaBinding,
    };
  }

  if (!isFormSpecLike(spec)) {
    throw new Error("mountExpertEditor requires a JSON Schema or a FieldSpec FormSpec");
  }

  const formSpec = spec as FormSpec;
  const binding = renderForm(formSpec, formState as FormState, container, {
    debounceMs: opts.debounceMs,
    validate: opts.validate,
    onStateChange: opts.onStateChange,
    onValidated: (response) => {
      projectValidatedYaml(response, target);
      opts.onValidated?.(response);
    },
  });

  return { binding };
}

function errorEntryToDiagnostic(error: ErrorEntry): Diagnostic {
  return {
    code: error.type,
    message: error.msg,
    pointer: formatPointer(error.loc.map(String)),
    normalized_pointer: null,
    severity: "error",
    source: "schema",
    span: null,
    fixes: [],
  };
}
