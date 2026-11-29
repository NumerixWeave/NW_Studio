/**
 * Generic field/face policy editor.  The provider supplies the field, face,
 * policy, and value-property vocabularies as catalogs/profile data; Studio
 * only preserves and patches the JSON object it receives.
 */

import { decorateControl } from "../../ui/components.ts";
import type { CatalogChoice } from "../../authoring/authoring_types.ts";
import type { WidgetFactory, WidgetInstance, WidgetMountContext } from "../widget_contract.ts";
import { extraString } from "../widget_contract.ts";
import { controlId, setEnabled } from "../widget_host.ts";

type JsonRecord = Record<string, unknown>;

export const facePolicyFactory: WidgetFactory = {
  name: "face-policy",
  major: 1,
  minor: 0,
  acceptedOptions: [
    "fieldCatalogId",
    "faceCatalogId",
    "faceCatalogsByDimension",
    "dimensionPointer",
    "policyCatalogId",
    "policyKindProperty",
    "componentValueProperty",
    "preserveUnknownFields",
    "preserveInactiveFaces",
    "evaluateOnChange",
  ],
  mount(host, context) {
    return mountFacePolicy(host, context);
  },
};

export function mountFacePolicy(host: HTMLElement, context: WidgetMountContext): WidgetInstance {
  const wrap = document.createElement("fieldset");
  wrap.className = "nw-widget-face-policy";
  wrap.setAttribute("data-face-policy", "");
  const legend = document.createElement("legend");
  legend.textContent = context.profile.label || "Face policies";
  wrap.appendChild(legend);
  if (context.profile.description) {
    const hint = document.createElement("p");
    hint.className = "nw-field__hint";
    hint.textContent = context.profile.description;
    wrap.appendChild(hint);
  }
  const table = document.createElement("table");
  table.className = "nw-widget-face-policy__table";
  wrap.appendChild(table);
  host.appendChild(wrap);

  let value = asRecord(context.value);
  const kindProperty = extraString(context.profile.extras, "policyKindProperty") ?? "kind";
  const valueProperty = extraString(context.profile.extras, "componentValueProperty") ?? "value";

  const catalog = (id: string): CatalogChoice | undefined => context.catalogs?.find((item) => item.id === id);
  const policyCatalog = (): CatalogChoice | undefined => catalog(extraString(context.profile.extras, "policyCatalogId") ?? "");
  const faceCatalog = (): CatalogChoice | undefined => {
    const fixed = extraString(context.profile.extras, "faceCatalogId");
    if (fixed) return catalog(fixed);
    const mappings = context.profile.extras.faceCatalogsByDimension;
    const pointer = extraString(context.profile.extras, "dimensionPointer");
    const dimension = pointer ? resolveDocumentPointer(context.document, pointer) : undefined;
    if (mappings && typeof mappings === "object" && !Array.isArray(mappings) && dimension != null) {
      const id = (mappings as JsonRecord)[String(dimension)];
      if (typeof id === "string") return catalog(id);
    }
    return undefined;
  };

  function commit(next: JsonRecord): void {
    value = next;
    context.onPatch([{ op: "replace", path: "", value: next }]);
    paint();
  }

  function updatePolicy(field: string, face: string, patch: JsonRecord): void {
    const next = asRecord(value);
    const fieldPolicies = asRecord(next[field]);
    const current = asRecord(fieldPolicies[face]);
    next[field] = { ...fieldPolicies, [face]: { ...current, ...patch } };
    commit(next);
  }

  function paint(): void {
    table.replaceChildren();
    const caption = document.createElement("caption");
    caption.className = "visually-hidden";
    caption.textContent = context.profile.label || "Face policies";
    table.appendChild(caption);
    const fields = Object.keys(value);
    const configuredFaces = (faceCatalog()?.entries ?? []).map((entry) => String(entry.value));
    for (const field of fields) {
      const policies = asRecord(value[field]);
      const faces = unique([...configuredFaces, ...Object.keys(policies)]);
      const group = document.createElement("tbody");
      group.setAttribute("data-face-policy-field", field);
      const header = document.createElement("tr");
      const heading = document.createElement("th");
      heading.colSpan = 3;
      heading.scope = "colgroup";
      heading.textContent = field;
      header.appendChild(heading);
      group.appendChild(header);
      for (const [index, face] of faces.entries()) {
        const policy = asRecord(policies[face]);
        const row = document.createElement("tr");
        row.setAttribute("data-face-policy-face", face);
        const faceCell = document.createElement("th");
        faceCell.scope = "row";
        faceCell.textContent = faceLabel(faceCatalog(), face);
        row.appendChild(faceCell);
        const kindCell = document.createElement("td");
        const kind = document.createElement("select");
        kind.id = controlId(context.field.pointer, `${field}-${index}-kind`);
        kind.setAttribute("aria-label", `${field} ${face} policy`);
        for (const entry of policyCatalog()?.entries ?? []) {
          const option = document.createElement("option");
          option.value = String(entry.value);
          option.textContent = entry.label;
          kind.appendChild(option);
        }
        const currentKind = policy[kindProperty];
        if (currentKind != null && ![...kind.options].some((option) => option.value === String(currentKind))) {
          const stale = document.createElement("option");
          stale.value = String(currentKind);
          stale.textContent = `${String(currentKind)} (provider value)`;
          kind.appendChild(stale);
        }
        kind.value = currentKind == null ? "" : String(currentKind);
        decorateControl(kind);
        context.lifecycle.addListener(kind, "change", () => updatePolicy(field, face, { [kindProperty]: kind.value }));
        kindCell.appendChild(kind);
        row.appendChild(kindCell);
        const valueCell = document.createElement("td");
        if (Array.isArray(policy[valueProperty])) {
          const input = document.createElement("input");
          input.type = "text";
          input.id = controlId(context.field.pointer, `${field}-${index}-value`);
          input.setAttribute("aria-label", `${field} ${face} value`);
          input.value = (policy[valueProperty] as unknown[]).join(", ");
          decorateControl(input);
          context.lifecycle.addListener(input, "change", () => {
            const numbers = input.value.split(",").map((item) => Number(item.trim()));
            if (numbers.some((item) => Number.isNaN(item))) return;
            updatePolicy(field, face, { [valueProperty]: numbers });
          });
          valueCell.appendChild(input);
        } else {
          valueCell.textContent = "—";
        }
        row.appendChild(valueCell);
        group.appendChild(row);
      }
      table.appendChild(group);
    }
    setEnabled(wrap, context.field.enabled, context.field.readOnly);
  }

  paint();
  return {
    update(next) {
      if (next.value !== undefined) {
        value = asRecord(next.value);
        paint();
      }
    },
    destroy() {
      wrap.replaceChildren();
      wrap.remove();
    },
  };
}

function asRecord(value: unknown): JsonRecord {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? { ...(value as JsonRecord) }
    : {};
}

function unique(values: string[]): string[] {
  return [...new Set(values)];
}

function faceLabel(catalog: CatalogChoice | undefined, face: string): string {
  return catalog?.entries.find((entry) => String(entry.value) === face)?.label ?? face;
}

function resolveDocumentPointer(document: unknown, pointer: string): unknown {
  if (!pointer.startsWith("/")) return undefined;
  let current = document;
  for (const raw of pointer.slice(1).split("/")) {
    const key = raw.replace(/~1/g, "/").replace(/~0/g, "~");
    if (current === null || typeof current !== "object" || Array.isArray(current)) return undefined;
    current = (current as JsonRecord)[key];
  }
  return current;
}
