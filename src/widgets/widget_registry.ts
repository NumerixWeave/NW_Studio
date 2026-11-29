/**
 * Closed built-in widget registry. Providers cannot register factories.
 * Capability query is name@major; unknown optional widgets fall back to the
 * complete schema editor, unknown mandatory widgets fail before mutation.
 */

import type { FallbackPolicy } from "../authoring/authoring_types.ts";
import { BUILTIN_WIDGET_FACTORIES, BUILTIN_WIDGET_IDS } from "./builtin/index.ts";
import { fallbackDiagnostic, fallbackWidgetFactory } from "./fallback_widget.ts";
import type {
  WidgetCapability,
  WidgetFactory,
  WidgetHandle,
  WidgetMountContext,
  WidgetNegotiation,
  WidgetRefLike,
} from "./widget_contract.ts";

export type { WidgetHandle, WidgetNegotiation };
import { extraKeys, widgetIdOf } from "./widget_contract.ts";
import { mountWidgetFactory } from "./widget_host.ts";

export interface WidgetRegistry {
  has(id: string): boolean;
  ids(): ReadonlySet<string>;
  capabilities(): readonly WidgetCapability[];
  negotiate(ref: WidgetRefLike): WidgetNegotiation;
  mount(
    host: HTMLElement,
    args: Omit<WidgetMountContext, "lifecycle"> & { ref: WidgetRefLike }
  ): WidgetHandle;
}

export interface WidgetRegistryOptions {
  extraKnownIds?: Iterable<string>;
  includeBuiltins?: boolean;
}

const ALIAS_OF: ReadonlyMap<string, string> = new Map([
  ["file-picker", "resource-picker"],
]);

export function createWidgetRegistry(
  knownIdsOrOptions: Iterable<string> | WidgetRegistryOptions = []
): WidgetRegistry {
  const options = isRegistryOptions(knownIdsOrOptions)
    ? knownIdsOrOptions
    : { extraKnownIds: knownIdsOrOptions, includeBuiltins: true };
  return buildRegistry(options);
}

export const BUILTIN_WIDGET_REGISTRY: WidgetRegistry = createWidgetRegistry();
export const EMPTY_WIDGET_REGISTRY: WidgetRegistry = createWidgetRegistry({ includeBuiltins: false });

export { BUILTIN_WIDGET_IDS };

function buildRegistry(options: WidgetRegistryOptions): WidgetRegistry {
  const includeBuiltins = options.includeBuiltins !== false;
  const factories = new Map<string, WidgetFactory>();
  const majors = new Map<string, number[]>();
  if (includeBuiltins) {
    for (const factory of BUILTIN_WIDGET_FACTORIES) {
      const id = widgetIdOf(factory.name, factory.major);
      factories.set(id, factory);
      const list = majors.get(factory.name) ?? [];
      if (!list.includes(factory.major)) list.push(factory.major);
      majors.set(factory.name, list);
    }
  }
  const extra = new Set<string>();
  for (const id of options.extraKnownIds ?? []) extra.add(id);

  const idSet = (): Set<string> => {
    const ids = new Set<string>();
    for (const id of factories.keys()) ids.add(id);
    for (const id of extra) ids.add(id);
    return ids;
  };

  const registry: WidgetRegistry = {
    has(id: string): boolean {
      return factories.has(id) || extra.has(id);
    },
    ids(): ReadonlySet<string> {
      return idSet();
    },
    capabilities(): WidgetCapability[] {
      const out: WidgetCapability[] = [];
      for (const factory of factories.values()) {
        out.push({
          id: widgetIdOf(factory.name, factory.major),
          name: factory.name,
          major: factory.major,
          minor: factory.minor,
          aliasOf: ALIAS_OF.get(factory.name),
        });
      }
      return out;
    },
    negotiate(ref: WidgetRefLike): WidgetNegotiation {
      const id = widgetIdOf(ref.name, ref.major);
      const factory = factories.get(id);
      if (factory) {
        const accepted = new Set(factory.acceptedOptions ?? []);
        const unknownMinorFields = extraKeys(ref.extras).filter((key) => accepted.size > 0 && !accepted.has(key));
        return { status: "match", id, factory, unknownMinorFields };
      }
      const availableMajors = majors.get(ref.name) ?? [];
      if (availableMajors.length > 0) {
        return {
          status: "incompatible-major",
          id,
          requestedMajor: ref.major,
          availableMajors,
        };
      }
      return { status: "unknown", id, reason: "missing" };
    },
    mount(host, args) {
      return mountFromNegotiation(registry, host, args);
    },
  };
  return registry;
}

function mountFromNegotiation(
  registry: WidgetRegistry,
  host: HTMLElement,
  args: Omit<WidgetMountContext, "lifecycle"> & { ref: WidgetRefLike }
): WidgetHandle {
  const negotiation = registry.negotiate(args.ref);
  const fallback = (args.ref.fallback ?? "optional") as FallbackPolicy;

  if (negotiation.status === "match") {
    return mountWidgetFactory({
      factory: negotiation.factory,
      ref: args.ref,
      negotiation,
      host,
      context: args,
    });
  }

  if (fallback === "mandatory") {
    const required = `${args.ref.name} major ${args.ref.major}`;
    const root = document.createElement("div");
    root.className = "nw-widget nw-widget--failed";
    root.setAttribute("data-widget-id", negotiation.id);
    root.setAttribute("data-widget-fatal", "");
    root.setAttribute("role", "alert");
    root.textContent =
      `Widget ${JSON.stringify(negotiation.id)} is required by this profile and is not implemented ` +
      `(${required}).`;
    host.appendChild(root);
    return {
      root,
      negotiation,
      update() {},
      destroy() {
        root.replaceChildren();
        root.remove();
      },
    };
  }

  const diagnostic =
    negotiation.status === "incompatible-major"
      ? `Widget ${negotiation.id} is not implemented (available majors: ${negotiation.availableMajors.join(", ")}); using the complete schema editor.`
      : fallbackDiagnostic(args.ref.name, args.ref.major);

  return mountWidgetFactory({
    factory: fallbackWidgetFactory,
    ref: args.ref,
    negotiation: { status: "fallback", id: negotiation.id },
    host,
    context: args,
    diagnostic,
  });
}

function isRegistryOptions(
  value: Iterable<string> | WidgetRegistryOptions
): value is WidgetRegistryOptions {
  return typeof value === "object" && value !== null && !Array.isArray(value) && !(Symbol.iterator in value);
}
