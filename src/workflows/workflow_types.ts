/**
 * Client-local types for the workflow shell. The catalogue and constraint types
 * back self-contained fallback fixtures; generated protocol types remain
 * authoritative for HTTP payloads.
 */

import type {
  FormSpec,
  FormState,
  MeshFacts,
  ValidateResponse,
} from "../types.ts";
import type { AppId } from "../platform/app_catalog.ts";
import type { UiStateRef } from "../platform/api.generated.ts";

export type { FormSpec, FormState, MeshFacts, ValidateResponse };
export type { AppId };
export type { UiStateRef };

export type EngineStatus = "live" | "planned";

/** One protocol-inventory row for the shell; `app` is an opaque string id. */
export interface EngineInfo {
  app: AppId;
  status: EngineStatus;
  label: string;
}

/** A navigation page id: an opaque string from the authoring profile, never a closed union. */
export type WorkflowStepId = string;

/** A clause predicate: scalar equality or a numeric/presence predicate (`constraint_manifest.ClauseSpec`). */
export type ClauseValue =
  | string
  | number
  | boolean
  | { present: boolean }
  | { gt: number }
  | { gte: number }
  | { lt: number }
  | { lte: number };

export type ClauseMap = Record<string, ClauseValue>;

/** One constraint rule (`constraint_manifest.Rule.to_dict()`). */
export interface ConstraintRule {
  id: string;
  severity: string;
  scope: string;
  when: ClauseMap;
  requires: ClauseMap;
  message: string;
  field_path: string;
  source_validator: string;
  kind: string;
  suggested_patch?: ClauseMap;
}

/** An option disabled outright (`constraint_manifest.DisabledOption.to_dict()`). */
export interface DisabledOption {
  path: string;
  value: string;
  reason: string;
  policy: string;
  source: string;
  revisit_when?: string;
  suggested_patch?: ClauseMap;
}

/** An option a stale lesson blocked but current source allows (`constraint_manifest.AllowedOption.to_dict()`). */
export interface AllowedOption {
  path: string;
  value: string;
  status: string;
  corrects_claim: string;
  evidence: string[];
}

/** The exposure level for one option value (`constraint_manifest.ExposureRule.to_dict()`). */
export interface ExposureRule {
  path: string;
  value: string;
  exposure: string;
  note?: string;
}

/** One validator-currency check (`constraint_manifest.CurrencyCheck.to_dict()`). */
export interface CurrencyCheck {
  validator: string;
  model: string;
  present: boolean;
  tokens_ok: boolean;
  tokens: string[];
  ok: boolean;
  note?: string;
}

/** The validator-currency verdict (`constraint_manifest.ValidatorCurrencyAudit.to_dict()`). */
export interface ValidatorCurrencyAudit {
  ok: boolean;
  checks: CurrencyCheck[];
}

/** A fallback constraint manifest; production semantics come from provider evaluation. */
export interface ConstraintManifest {
  version: number;
  app: AppId;
  app_status: EngineStatus;
  repo_sha: string;
  generated_at: string;
  validator_currency: ValidatorCurrencyAudit;
  rules: ConstraintRule[];
  disabled_options: DisabledOption[];
  allowed_options: AllowedOption[];
  exposure_levels: ExposureRule[];
}

/** One seed for a workflow card (`workflow_synthesizer.SeedConfig.to_dict()`). */
export interface SeedConfig {
  kind: string;
  path: string;
  evidence: string;
  note?: string;
}

/** One field's exposure within a workflow (`workflow_synthesizer.KnobExposure.to_dict()`). */
export interface KnobExposure {
  path: string;
  exposure: string;
  note?: string;
  fixed_value?: string | null;
}

/** One workflow catalogue card (`workflow_synthesizer.WorkflowCard.to_dict()`). */
export interface WorkflowCard {
  id: string;
  title: string;
  description: string;
  ui_status: string;
  confidence: string;
  strongest_evidence: string | null;
  gate: string;
  gate_satisfied: boolean;
  seed_configs: SeedConfig[];
  default_patch: Record<string, string>;
  knobs: KnobExposure[];
  exposure: Record<string, string[]>;
  notes: string[];
}

export interface WorkflowCatalog {
  version: number;
  app: AppId;
  app_status: EngineStatus;
  repo_sha: string;
  generated_at: string;
  workflows: WorkflowCard[];
}

/** Workflow status; `"unknown"` only for a planned engine. */
export type WorkflowStatus = "valid" | "blocked" | "invalid" | "unknown";

/** Agreement between the manifest's verdict and the `SimConfig` ground truth. */
export type WorkflowConfidence = "high" | "low" | "n/a";

export interface RuleViolation {
  rule_id: string;
  field_path: string;
  message: string;
  severity: string;
}

/** One suggested auto-fix patch, from a fired rule or a disabled-option hit. */
export interface SuggestedFix {
  rule_id: string | null;
  field_path: string;
  patch: Record<string, string>;
}

export interface WorkflowValidationResult {
  app: AppId;
  app_status: EngineStatus;
  status: WorkflowStatus;
  confidence: WorkflowConfidence;
  disabled_options: DisabledOption[];
  disabled_option_hits: DisabledOption[];
  violations: RuleViolation[];
  suggested_fixes: SuggestedFix[];
}

/** Workflow GUI state; navigation goes through `workflow_store.reduce()`, which replaces the object. */
export interface WorkflowAppState {
  engines: EngineInfo[];
  appId: AppId | null;

  spec: FormSpec | null;
  workflows: WorkflowCatalog | null;
  constraints: ConstraintManifest | null;
  uiState: UiStateRef[];

  workflowId: string | null;
  currentStep: WorkflowStepId;

  formState: FormState;
  mesh: MeshFacts | null;

  schemaValidation: ValidateResponse | null;
  workflowValidation: WorkflowValidationResult | null;

  dirty: boolean;
  expertMode: boolean;
}
