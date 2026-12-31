/** Validate an authoring profile before mount. */

import { parseQuestions } from "./guided_questions.ts";
import {
  AuthoringValidationError,
  BUILTIN_BLOCK_KINDS,
  CONDITION_OPS,
  ErrorCode,
  EXPOSURE_LEVELS,
  type ActionRef,
  type AuthoringBlock,
  type AuthoringCompatibilityError,
  type AuthoringField,
  type AuthoringNotice,
  type AuthoringPage,
  type AuthoringProfile,
  type AuthoringView,
  type Comparison,
  type CompletionHint,
  type Condition,
  type ConditionGroup,
  type ConditionNot,
  type ExposureLevel,
  type FallbackPolicy,
  type ManifestIdentity,
  type ReferenceViolation,
  type SchemaRef,
  type SemanticVersion,
  type WidgetRef,
  failsBeforeDocumentMutation,
  formatVersion,
  isIncompatibleMajor,
  widgetId,
} from "./authoring_types.ts";
import { MAX_CONDITION_DEPTH, MAX_CONDITION_TERMS, conditionDepth } from "./conditions.ts";
import { rejectExecutablePayloads } from "./payloads.ts";
import { validateJsonPointer } from "./pointers.ts";

export const WIDGET_REF = /^[a-z][a-z0-9]*(-[a-z0-9]+)*@\d+$/;

const SCALAR = new Set(["string", "number", "boolean"]);

export function parseWidgetRef(
  raw: unknown,
  fallback: FallbackPolicy = "optional"
): WidgetRef {
  if (typeof raw === "string") {
    if (!WIDGET_REF.test(raw)) {
      throw new AuthoringValidationError(`widget id ${JSON.stringify(raw)} must look like 'mesh-picker@1'`);
    }
    const at = raw.lastIndexOf("@");
    return { name: raw.slice(0, at), major: Number(raw.slice(at + 1)), fallback };
  }
  const obj = asObject(raw, "widget");
  const name = asNonEmptyString(obj["name"], "widget.name");
  const major = asNonNegativeInt(obj["major"], "widget.major");
  const policy = parseFallback(obj["fallback"], fallback);
  const minor = obj["minor"] == null ? undefined : asNonNegativeInt(obj["minor"], "widget.minor");
  const extras: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(obj)) {
    if (key === "name" || key === "major" || key === "fallback" || key === "minor") continue;
    extras[key] = value;
  }
  const ref: WidgetRef = { name, major, fallback: policy };
  if (minor !== undefined) ref.minor = minor;
  if (Object.keys(extras).length > 0) ref.extras = extras;
  if (!WIDGET_REF.test(widgetId(ref))) {
    throw new AuthoringValidationError(
      `widget id ${JSON.stringify(widgetId(ref))} must look like 'mesh-picker@1'`
    );
  }
  return ref;
}

export function parseAuthoringProfile(raw: unknown): AuthoringProfile {
  rejectExecutablePayloads(raw, "authoring profile");
  const obj = asObject(raw, "authoring profile");
  const appId = asNonEmptyString(obj["app_id"], "app_id");
  const profile: AuthoringProfile = {
    app_id: appId,
    profile_version: parseVersion(obj["profile_version"], "profile_version"),
    widget_vocabulary_version: parseVersion(
      obj["widget_vocabulary_version"],
      "widget_vocabulary_version"
    ),
    document_schema: parseSchemaRef(obj["document_schema"], "document_schema"),
    views: asArray(obj["views"], "views").map((view, i) => parseView(view, `/views/${i}`)),
  };
  if (profile.views.length === 0) {
    throw new AuthoringValidationError("an authoring profile must declare at least one view");
  }
  assertUniqueIds(profile);
  rejectExecutablePayloads(profile, `authoring profile ${JSON.stringify(profile.app_id)}`);
  return profile;
}

export function validateAuthoringProfile(raw: unknown): AuthoringProfile {
  return parseAuthoringProfile(raw);
}

export function checkWidgetSupport(
  ref: WidgetRef,
  knownWidgetIds: ReadonlySet<string>,
  producerVersion: SemanticVersion
): AuthoringCompatibilityError | null {
  if (knownWidgetIds.has(widgetId(ref))) return null;
  if (ref.fallback === "optional") return null;
  return {
    code: ErrorCode.INCOMPATIBLE_WIDGET_MAJOR,
    message: `widget ${JSON.stringify(widgetId(ref))} is required by this profile and is not implemented by this client`,
    pointer: "",
    details: {
      widget: widgetId(ref),
      fallback: ref.fallback,
      producer_version: producerVersion,
    },
    widgetId: widgetId(ref),
  };
}

export function checkAuthoringReferences(
  profile: AuthoringProfile,
  ids: {
    schemaIds?: Iterable<string>;
    catalogIds?: Iterable<string>;
    operationIds?: Iterable<string>;
    widgetIds?: Iterable<string>;
    capabilityIds?: Iterable<string>;
  } = {}
): ReferenceViolation[] {
  const schemaIds = new Set(ids.schemaIds ?? []);
  const catalogIds = new Set(ids.catalogIds ?? []);
  const operationIds = new Set(ids.operationIds ?? []);
  const widgetIds = new Set(ids.widgetIds ?? []);
  const capabilityIds = new Set(ids.capabilityIds ?? []);
  const violations: ReferenceViolation[] = [];

  const add = (
    pointer: string,
    kind: string,
    missing: string,
    message: string,
    fatal = false
  ): void => {
    violations.push({ pointer, kind, missing_id: missing, message, fatal });
  };

  if (schemaIds.size > 0 && !schemaIds.has(profile.document_schema.schema_id)) {
    add(
      "/document_schema/schema_id",
      "schema",
      profile.document_schema.schema_id,
      "the profile edits a schema the manifest does not declare"
    );
  }

  profile.views.forEach((view, v) => {
    view.pages.forEach((page, p) => {
      const pageAt = `/views/${v}/pages/${p}`;
      page.actions.forEach((action, a) => {
        if (action.operation_id && operationIds.size > 0 && !operationIds.has(action.operation_id)) {
          add(
            `${pageAt}/actions/${a}/operation_id`,
            "operation",
            action.operation_id,
            "action targets an operation the app does not declare"
          );
        }
        if (
          action.requires_capability &&
          capabilityIds.size > 0 &&
          !capabilityIds.has(action.requires_capability)
        ) {
          add(
            `${pageAt}/actions/${a}/requires_capability`,
            "capability",
            action.requires_capability,
            "action requires a capability the app does not declare"
          );
        }
      });
      page.blocks.forEach((block, b) => {
        block.fields.forEach((field, f) => {
          const fieldAt = `${pageAt}/blocks/${b}/fields/${f}`;
          if (field.catalog_id && catalogIds.size > 0 && !catalogIds.has(field.catalog_id)) {
            add(
              `${fieldAt}/catalog_id`,
              "catalog",
              field.catalog_id,
              "field reads a catalog the app does not publish"
            );
          }
          if (field.widget && widgetIds.size > 0 && !widgetIds.has(widgetId(field.widget))) {
            add(
              `${fieldAt}/widget`,
              "widget",
              widgetId(field.widget),
              "widget is not in the client's vocabulary",
              field.widget.fallback === "mandatory"
            );
          }
        });
      });
    });
  });
  return violations;
}

export function checkProfileMatchesManifest(
  profile: AuthoringProfile,
  manifest: ManifestIdentity
): AuthoringCompatibilityError[] {
  const errors: AuthoringCompatibilityError[] = [];
  if (profile.app_id !== manifest.app_id) {
    errors.push({
      code: ErrorCode.PROVIDER_DEGRADED,
      message: `authoring profile for ${JSON.stringify(profile.app_id)} was served for app ${JSON.stringify(manifest.app_id)}`,
      pointer: "/app_id",
      details: { profile_app_id: profile.app_id, manifest_app_id: manifest.app_id },
    });
  }
  if (isIncompatibleMajor(profile.profile_version, manifest.versions.authoring_profile)) {
    errors.push({
      code: ErrorCode.INCOMPATIBLE_AUTHORING_PROFILE_MAJOR,
      message:
        `authoring-profile major ${profile.profile_version.major} does not match the ` +
        `manifest major ${manifest.versions.authoring_profile.major} ` +
        `(required ${formatVersion(manifest.versions.authoring_profile)})`,
      pointer: "/profile_version",
      details: {
        provided: profile.profile_version,
        required: manifest.versions.authoring_profile,
      },
    });
  }
  if (isIncompatibleMajor(profile.widget_vocabulary_version, manifest.versions.widget)) {
    errors.push({
      code: ErrorCode.INCOMPATIBLE_WIDGET_MAJOR,
      message:
        `widget vocabulary major ${profile.widget_vocabulary_version.major} does not ` +
        `match the manifest major ${manifest.versions.widget.major} ` +
        `(required ${formatVersion(manifest.versions.widget)})`,
      pointer: "/widget_vocabulary_version",
      details: {
        provided: profile.widget_vocabulary_version,
        required: manifest.versions.widget,
      },
    });
  }
  const schemaIds = new Set((manifest.document_schemas ?? []).map((schema) => schema.schema_id));
  if (schemaIds.size > 0 && !schemaIds.has(profile.document_schema.schema_id)) {
    errors.push({
      code: ErrorCode.PROVIDER_DEGRADED,
      message: `the profile edits schema ${JSON.stringify(profile.document_schema.schema_id)}, which the manifest does not declare`,
      pointer: "/document_schema/schema_id",
      details: { schema_id: profile.document_schema.schema_id },
    });
  }
  return errors;
}

export function collectUnknownSupport(
  profile: AuthoringProfile,
  knownWidgetIds: ReadonlySet<string>
): { notices: AuthoringNotice[]; fatal: AuthoringCompatibilityError | null } {
  const notices: AuthoringNotice[] = [];
  let fatal: AuthoringCompatibilityError | null = null;

  for (let v = 0; v < profile.views.length; v += 1) {
    const view = profile.views[v] as AuthoringView;
    for (let p = 0; p < view.pages.length; p += 1) {
      const page = view.pages[p] as AuthoringPage;
      for (let b = 0; b < page.blocks.length; b += 1) {
        const block = page.blocks[b] as AuthoringBlock;
        const blockAt = `/views/${v}/pages/${p}/blocks/${b}`;
        if (!BUILTIN_BLOCK_KINDS.has(block.kind)) {
          const widgetish = `${block.kind}@0`;
          if (block.fallback === "mandatory") {
            fatal ??= {
              code: ErrorCode.INCOMPATIBLE_WIDGET_MAJOR,
              message: `block ${JSON.stringify(block.id)} uses unknown mandatory kind ${JSON.stringify(block.kind)}`,
              pointer: `${blockAt}/kind`,
              details: { block: block.id, kind: block.kind, fallback: block.fallback },
              widgetId: widgetish,
            };
          } else {
            notices.push({
              kind: "unknown-optional-block",
              message: `Unknown optional block ${JSON.stringify(block.id)} (${block.kind}) was omitted.`,
              pointer: `${blockAt}/kind`,
              blockId: block.id,
            });
          }
        }
        for (let f = 0; f < block.fields.length; f += 1) {
          const field = block.fields[f] as AuthoringField;
          if (!field.widget) continue;
          const id = widgetId(field.widget);
          if (knownWidgetIds.has(id)) continue;
          const pointer = `${blockAt}/fields/${f}/widget`;
          if (field.widget.fallback === "mandatory") {
            fatal ??= {
              code: ErrorCode.INCOMPATIBLE_WIDGET_MAJOR,
              message:
                `widget ${JSON.stringify(id)} is required by this profile and is not implemented by this client ` +
                `(${field.widget.name} major ${field.widget.major})`,
              pointer,
              details: {
                widget: id,
                name: field.widget.name,
                major: field.widget.major,
                fallback: field.widget.fallback,
              },
              widgetId: id,
            };
          } else {
            notices.push({
              kind: "unknown-optional-widget",
              message: `Unknown optional widget ${id} fell back to the generic editor.`,
              pointer,
              widgetId: id,
            });
          }
        }
      }
    }
  }

  if (fatal && failsBeforeDocumentMutation(fatal.code)) {
    return { notices, fatal };
  }
  return { notices, fatal };
}

function parseView(raw: unknown, at: string): AuthoringView {
  const obj = asObject(raw, at);
  const pages = asArray(obj["pages"], `${at}/pages`).map((page, i) =>
    parsePage(page, `${at}/pages/${i}`)
  );
  if (pages.length === 0) {
    throw new AuthoringValidationError(`view ${JSON.stringify(asNonEmptyString(obj["id"], `${at}/id`))} has no pages`);
  }
  return {
    id: asNonEmptyString(obj["id"], `${at}/id`),
    title: asNonEmptyString(obj["title"], `${at}/title`),
    description: optionalString(obj["description"]),
    pages,
  };
}

function parsePage(raw: unknown, at: string): AuthoringPage {
  const obj = asObject(raw, at);
  const blocks = asArray(obj["blocks"], `${at}/blocks`).map((block, i) =>
    parseBlock(block, `${at}/blocks/${i}`)
  );
  if (blocks.length === 0) {
    throw new AuthoringValidationError(`page ${JSON.stringify(asNonEmptyString(obj["id"], `${at}/id`))} has no blocks`);
  }
  return {
    id: asNonEmptyString(obj["id"], `${at}/id`),
    title: asNonEmptyString(obj["title"], `${at}/title`),
    description: optionalString(obj["description"]),
    blocks,
    actions: asArray(obj["actions"] ?? [], `${at}/actions`).map((action, i) =>
      parseAction(action, `${at}/actions/${i}`)
    ),
    visible_when: obj["visible_when"] == null ? null : parseCondition(obj["visible_when"], `${at}/visible_when`),
    questions: parseQuestions(obj["questions"]),
    questions_unmatched: optionalString(obj["questions_unmatched"]),
  };
}

function parseBlock(raw: unknown, at: string): AuthoringBlock {
  const obj = asObject(raw, at);
  const fields = asArray(obj["fields"], `${at}/fields`).map((field, i) =>
    parseField(field, `${at}/fields/${i}`)
  );
  if (fields.length === 0) {
    throw new AuthoringValidationError(`block ${JSON.stringify(asNonEmptyString(obj["id"], `${at}/id`))} has no fields`);
  }
  const kind = optionalString(obj["kind"]) || "field-group";
  return {
    id: asNonEmptyString(obj["id"], `${at}/id`),
    title: asNonEmptyString(obj["title"], `${at}/title`),
    description: optionalString(obj["description"]),
    exposure: parseExposure(obj["exposure"]),
    fields,
    visible_when: obj["visible_when"] == null ? null : parseCondition(obj["visible_when"], `${at}/visible_when`),
    completion: asArray(obj["completion"] ?? [], `${at}/completion`).map((hint, i) =>
      parseCompletion(hint, `${at}/completion/${i}`)
    ),
    kind,
    fallback: parseFallback(obj["fallback"], "optional"),
  };
}

function parseField(raw: unknown, at: string): AuthoringField {
  const obj = asObject(raw, at);
  const label = asNonEmptyString(obj["label"], `${at}/label`);
  if (!label.trim()) {
    throw new AuthoringValidationError("an authoring field must carry a label", { pointer: `${at}/label` });
  }
  return {
    pointer: validateJsonPointer(asNonEmptyString(obj["pointer"], `${at}/pointer`)),
    label,
    description: optionalString(obj["description"]),
    exposure: parseExposure(obj["exposure"]),
    widget: obj["widget"] == null ? null : parseWidgetRef(obj["widget"]),
    catalog_id: optionalString(obj["catalog_id"]),
    visible_when: obj["visible_when"] == null ? null : parseCondition(obj["visible_when"], `${at}/visible_when`),
    enabled_when: obj["enabled_when"] == null ? null : parseCondition(obj["enabled_when"], `${at}/enabled_when`),
  };
}

function parseAction(raw: unknown, at: string): ActionRef {
  const obj = asObject(raw, at);
  const actionId = asNonEmptyString(obj["action_id"], `${at}/action_id`);
  const title = asNonEmptyString(obj["title"], `${at}/title`);
  if (!actionId.trim() || !title.trim()) {
    throw new AuthoringValidationError("an action must carry an id and a title", { pointer: at });
  }
  return {
    action_id: actionId,
    title,
    operation_id: optionalString(obj["operation_id"]),
    requires_capability: optionalString(obj["requires_capability"]),
    confirm: obj["confirm"] === true,
  };
}

function parseCompletion(raw: unknown, at: string): CompletionHint {
  const obj = asObject(raw, at);
  return {
    pointer: validateJsonPointer(asNonEmptyString(obj["pointer"], `${at}/pointer`)),
    message: asNonEmptyString(obj["message"], `${at}/message`),
    required: obj["required"] !== false,
  };
}

function parseCondition(raw: unknown, at: string): Condition {
  const obj = asObject(raw, at);
  const op = obj["op"];
  if (typeof op !== "string" || !CONDITION_OPS.includes(op as (typeof CONDITION_OPS)[number])) {
    throw new AuthoringValidationError(`unknown condition op ${JSON.stringify(op)}`, { pointer: `${at}/op` });
  }
  if (op === "all_of" || op === "any_of") {
    const conditions = asArray(obj["conditions"], `${at}/conditions`).map((child, i) =>
      parseCondition(child, `${at}/conditions/${i}`)
    );
    if (conditions.length === 0) {
      throw new AuthoringValidationError(`${JSON.stringify(op)} needs at least one condition`, { pointer: at });
    }
    if (conditions.length > MAX_CONDITION_TERMS) {
      throw new AuthoringValidationError(
        `${JSON.stringify(op)} holds ${conditions.length} terms; the limit is ${MAX_CONDITION_TERMS}`,
        { pointer: at }
      );
    }
    const group: ConditionGroup = { op, conditions };
    assertConditionDepth(group, at);
    return group;
  }
  if (op === "not") {
    const child: ConditionNot = {
      op: "not",
      condition: parseCondition(obj["condition"], `${at}/condition`),
    };
    assertConditionDepth(child, at);
    return child;
  }
  const comparison: Comparison = {
    op: op as Comparison["op"],
    pointer: validateJsonPointer(asNonEmptyString(obj["pointer"], `${at}/pointer`)),
    value: obj["value"] === undefined ? null : obj["value"],
  };
  assertComparisonOperands(comparison, at);
  return comparison;
}

function assertComparisonOperands(comparison: Comparison, at: string): void {
  if (comparison.op === "exists" || comparison.op === "not_exists") {
    if (comparison.value !== null && comparison.value !== undefined) {
      throw new AuthoringValidationError(`${JSON.stringify(comparison.op)} takes no value`, { pointer: at });
    }
    return;
  }
  if (comparison.op === "in" || comparison.op === "not_in") {
    if (!Array.isArray(comparison.value) || !comparison.value.every(isJsonScalar)) {
      throw new AuthoringValidationError(`${JSON.stringify(comparison.op)} takes a list of JSON scalars`, {
        pointer: `${at}/value`,
      });
    }
    return;
  }
  if (!isJsonScalar(comparison.value)) {
    throw new AuthoringValidationError(
      `${JSON.stringify(comparison.op)} compares against a JSON scalar; an object or expression here would make the profile a language`,
      { pointer: `${at}/value` }
    );
  }
}

function assertConditionDepth(condition: Condition, at: string): void {
  const depth = conditionDepth(condition);
  if (depth > MAX_CONDITION_DEPTH) {
    throw new AuthoringValidationError(
      `condition nests ${depth} levels deep; the limit is ${MAX_CONDITION_DEPTH}. Deeper logic belongs in provider evaluation, not in the authoring profile`,
      { pointer: at }
    );
  }
}

function assertUniqueIds(profile: AuthoringProfile): void {
  const ids: string[] = [];
  for (const view of profile.views) {
    ids.push(view.id);
    for (const page of view.pages) {
      ids.push(page.id);
      for (const block of page.blocks) ids.push(block.id);
    }
  }
  if (new Set(ids).size !== ids.length) {
    throw new AuthoringValidationError("view, page, and block ids must be unique within a profile");
  }
}

function parseVersion(raw: unknown, at: string): SemanticVersion {
  const obj = asObject(raw, at);
  return {
    major: asNonNegativeInt(obj["major"], `${at}.major`),
    minor: asNonNegativeInt(obj["minor"], `${at}.minor`),
    patch: obj["patch"] === undefined ? 0 : asNonNegativeInt(obj["patch"], `${at}.patch`),
  };
}

function parseSchemaRef(raw: unknown, at: string): SchemaRef {
  const obj = asObject(raw, at);
  return {
    schema_id: asNonEmptyString(obj["schema_id"], `${at}.schema_id`),
    version: parseVersion(obj["version"], `${at}.version`),
    revision: optionalString(obj["revision"]),
  };
}

function parseExposure(raw: unknown): ExposureLevel {
  if (raw == null || raw === "") return "common";
  if (typeof raw === "string" && (EXPOSURE_LEVELS as readonly string[]).includes(raw)) {
    return raw as ExposureLevel;
  }
  throw new AuthoringValidationError(`unknown exposure ${JSON.stringify(raw)}`);
}

function parseFallback(raw: unknown, fallback: FallbackPolicy): FallbackPolicy {
  if (raw == null || raw === "") return fallback;
  if (raw === "optional" || raw === "mandatory") return raw;
  throw new AuthoringValidationError(`unknown fallback ${JSON.stringify(raw)}`);
}

function isJsonScalar(value: unknown): boolean {
  return value === null || SCALAR.has(typeof value);
}

function asObject(raw: unknown, at: string): Record<string, unknown> {
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    throw new AuthoringValidationError(`${at} must be an object`);
  }
  return raw as Record<string, unknown>;
}

function asArray(raw: unknown, at: string): unknown[] {
  if (raw == null) return [];
  if (!Array.isArray(raw)) throw new AuthoringValidationError(`${at} must be an array`);
  return raw;
}

function asNonEmptyString(raw: unknown, at: string): string {
  if (typeof raw !== "string" || !raw.trim()) {
    throw new AuthoringValidationError(`${at} must be a non-empty string`);
  }
  return raw;
}

function optionalString(raw: unknown): string {
  return typeof raw === "string" ? raw : "";
}

function asNonNegativeInt(raw: unknown, at: string): number {
  if (typeof raw !== "number" || !Number.isInteger(raw) || raw < 0) {
    throw new AuthoringValidationError(`${at} must be a non-negative integer`);
  }
  return raw;
}
