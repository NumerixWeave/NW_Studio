/**
 * Versioned WidgetFactory contract.
 *
 * Factories receive schema, profile options, current value, resolved field
 * state, and a JSON Patch callback. Provider JS/HTML/CSS is not part of the
 * contract and cannot be registered.
 */

import type { CompactView } from "../schema/compact_view.ts";
import type { CatalogChoice, ExposureLevel, FallbackPolicy } from "../authoring/authoring_types.ts";
import type { Diagnostic } from "../platform/api.generated.ts";
import type { JsonPatchOp } from "../platform/document_store.ts";
import type { JsonSchema } from "../schema/schema_types.ts";
import type { WidgetRegistry } from "./widget_registry.ts";

export const WIDGET_VOCABULARY_MAJOR = 1;
export const WIDGET_VOCABULARY_MINOR = 0;

export interface WidgetRefLike {
  name: string;
  major: number;
  fallback: FallbackPolicy;
  minor?: number;
  extras?: Record<string, unknown>;
}

export interface ResolvedFieldState {
  pointer: string;
  visible: boolean;
  enabled: boolean;
  required: boolean;
  readOnly: boolean;
  reason: string;
}

export interface WidgetProfileOptions {
  label: string;
  description: string;
  exposure: ExposureLevel | "";
  catalogId: string;
  extras: Record<string, unknown>;
}

export interface WidgetLifecycle {
  addListener(
    target: EventTarget,
    type: string,
    handler: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions
  ): void;
  onDestroy(fn: () => void): void;
}

export interface WidgetFactoryInput {
  schema: JsonSchema;
  profile: WidgetProfileOptions;
  value: unknown;
  field: ResolvedFieldState;
  onPatch: (ops: JsonPatchOp[]) => void;
}

export interface WidgetMountContext extends WidgetFactoryInput {
  /** Current authored document for generic profile pointers such as dimension selectors. */
  document?: unknown;
  /** Provider findings for the whole document; an editor shows those below its own pointer. */
  diagnostics?: readonly Diagnostic[];
  /** Pointer of `value` in the document, when it differs from the field's own pointer. */
  basePointer?: string;
  /** Prefix that keeps element ids unique when a page shows the same field twice. */
  idScope?: string;
  /** Union variants the user picked, kept by the page across renders. */
  variantChoices?: Map<string, number>;
  /** Short form of the page, shared by its editors. */
  compact?: CompactView;
  /** Provider document schema that owns local `$ref` targets used by this subschema. */
  schemaRoot?: JsonSchema;
  catalogs?: readonly CatalogChoice[];
  /** Closed registry supplied by the authoring renderer for nested generic widgets. */
  widgets?: WidgetRegistry;
  onAction?: (actionId: string) => void;
  lifecycle: WidgetLifecycle;
  /** Provider-resolved field/option state. Widgets project it; they do not evaluate rules. */
  uiState?: ReadonlyArray<{
    pointer: string;
    visible?: boolean;
    enabled?: boolean;
    reason?: string;
    state?: string;
  }>;
}

export interface WidgetInstance {
  update?(next: { value?: unknown; field?: ResolvedFieldState }): void;
  destroy(): void;
}

export interface WidgetFactory {
  readonly name: string;
  readonly major: number;
  readonly minor: number;
  readonly acceptedOptions?: readonly string[];
  mount(host: HTMLElement, context: WidgetMountContext): WidgetInstance;
}

export interface WidgetCapability {
  id: string;
  name: string;
  major: number;
  minor: number;
  aliasOf?: string;
}

export type WidgetNegotiation =
  | {
      status: "match";
      id: string;
      factory: WidgetFactory;
      unknownMinorFields: string[];
    }
  | {
      status: "unknown";
      id: string;
      reason: "missing";
    }
  | {
      status: "incompatible-major";
      id: string;
      requestedMajor: number;
      availableMajors: number[];
    };

export interface WidgetHandle {
  root: HTMLElement;
  negotiation: WidgetNegotiation | { status: "fallback"; id: string };
  destroy(): void;
  update(next: { value?: unknown; field?: ResolvedFieldState }): void;
}

export function widgetIdOf(name: string, major: number): string {
  return `${name}@${major}`;
}

export function extraKeys(value: Record<string, unknown> | undefined): string[] {
  return value ? Object.keys(value) : [];
}

export function extraArray(extras: Record<string, unknown>, key: string): string[] | undefined {
  const raw = extras[key];
  if (!Array.isArray(raw)) return undefined;
  return raw.map((item) => String(item));
}

export function extraNumber(extras: Record<string, unknown>, key: string): number | undefined {
  const raw = extras[key];
  return typeof raw === "number" && Number.isFinite(raw) ? raw : undefined;
}

export function extraString(extras: Record<string, unknown>, key: string): string | undefined {
  const raw = extras[key];
  return typeof raw === "string" && raw.trim() ? raw : undefined;
}

export function extraBoolean(extras: Record<string, unknown>, key: string): boolean | undefined {
  const raw = extras[key];
  return typeof raw === "boolean" ? raw : undefined;
}

export function extraList(extras: Record<string, unknown>, key: string): unknown[] | undefined {
  const raw = extras[key];
  return Array.isArray(raw) ? raw : undefined;
}
