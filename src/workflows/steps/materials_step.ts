/**
 * Fallback Materials card when no authoring profile is mounted. Block
 * compatibility comes from the manifest's `material`-scope rules, projected onto
 * each material's present blocks: violated `rejected` rules mark `conflict` or
 * `incompatible`, unmet `requires` rules mark `required`. Full validation stays
 * with provider evaluation.
 */

import { activeWorkflowCard, createStepShell } from "./step_kit.ts";
import { renderForm } from "../../form_renderer.ts";
import type { ClauseMap, ClauseValue, ConstraintRule, FormState, WorkflowAppState } from "../workflow_types.ts";
import type { FieldSpec, FormStateValue } from "../../types.ts";

export interface MaterialsStepCallbacks {
  /** A block add/remove on material `index`; the caller mutates `formState` and re-renders. */
  onToggleBlock?: (index: number, block: string, add: boolean) => void;
  onAddMaterial?: () => void;
  onRemoveMaterial?: (index: number) => void;
  onMaterialChange?: (index: number) => void;
}

const EMPTY_MESSAGE = "Choose a workflow to configure its materials.";
const NO_MATERIALS_NOTE = "Add a material to assign constitutive blocks.";

type BlockState = "present" | "conflict" | "incompatible" | "required" | "available";

interface BlockVerdict {
  state: BlockState;
  ruleId?: string;
  message?: string;
}

function isPresentPredicate(v: ClauseValue, wantPresent: boolean): boolean {
  return (
    typeof v === "object" &&
    v !== null &&
    "present" in v &&
    (v as { present: boolean }).present === wantPresent
  );
}

function presentKeys(clause: ClauseMap, wantPresent: boolean): string[] {
  return Object.entries(clause)
    .filter(([, v]) => isPresentPredicate(v, wantPresent))
    .map(([k]) => k);
}

/** Material-scope rules written purely in block-presence predicates; others are left to validation. */
function blockCompatRules(rules: ConstraintRule[]): ConstraintRule[] {
  return rules.filter((r) => {
    if (r.scope !== "material") return false;
    const whenPresence = presentKeys(r.when, true);
    return whenPresence.length > 0 && whenPresence.length === Object.keys(r.when).length;
  });
}

/** Every block any compat rule mentions, plus the material's present blocks. */
function blockUniverse(rules: ConstraintRule[], present: Set<string>): string[] {
  const s = new Set<string>(present);
  for (const rule of rules) {
    for (const b of presentKeys(rule.when, true)) s.add(b);
    for (const b of presentKeys(rule.requires, true)) s.add(b);
    for (const b of presentKeys(rule.requires, false)) s.add(b);
  }
  return [...s].sort();
}

interface RejectedConflict {
  ruleId: string;
  message: string;
  blocks: Set<string>;
}

/** Rejected rules that are active (all `when` blocks present) and violated. */
function activeRejectedConflicts(rules: ConstraintRule[], blocks: Set<string>): RejectedConflict[] {
  const out: RejectedConflict[] = [];
  for (const rule of rules) {
    if (rule.kind !== "rejected") continue;
    const whenBlocks = presentKeys(rule.when, true);
    if (!whenBlocks.every((b) => blocks.has(b))) continue;
    const forbidden = presentKeys(rule.requires, false).filter((b) => blocks.has(b));
    if (forbidden.length === 0) continue;
    out.push({ ruleId: rule.id, message: rule.message, blocks: new Set([...whenBlocks, ...forbidden]) });
  }
  return out;
}

interface MissingRequirement {
  ruleId: string;
  message: string;
  block: string;
}

/** `requires` rules that are active but unmet. */
function missingRequirements(rules: ConstraintRule[], blocks: Set<string>): MissingRequirement[] {
  const out: MissingRequirement[] = [];
  for (const rule of rules) {
    if (rule.kind !== "requires") continue;
    const whenBlocks = presentKeys(rule.when, true);
    if (whenBlocks.length === 0) continue;
    if (!whenBlocks.every((b) => blocks.has(b))) continue;
    for (const b of presentKeys(rule.requires, true)) {
      if (!blocks.has(b)) out.push({ ruleId: rule.id, message: rule.message, block: b });
    }
  }
  return out;
}

function blockVerdict(rules: ConstraintRule[], present: Set<string>, block: string): BlockVerdict {
  if (present.has(block)) {
    const conflict = activeRejectedConflicts(rules, present).find((c) => c.blocks.has(block));
    if (conflict) return { state: "conflict", ruleId: conflict.ruleId, message: conflict.message };
    return { state: "present" };
  }
  const withBlock = new Set(present);
  withBlock.add(block);
  const newlyOffending = activeRejectedConflicts(rules, withBlock).find((c) => c.blocks.has(block));
  if (newlyOffending) {
    return { state: "incompatible", ruleId: newlyOffending.ruleId, message: newlyOffending.message };
  }
  const req = missingRequirements(rules, present).find((m) => m.block === block);
  if (req) return { state: "required", ruleId: req.ruleId, message: req.message };
  return { state: "available" };
}

interface MaterialView {
  index: number;
  label: string;
  present: Set<string>;
  regions: number[];
  values: Record<string, FormStateValue>;
}

const MATERIAL_META_KEYS = new Set(["id", "name", "type", "description", "regions"]);

function materialsFromForm(formState: FormState, universeHint: string[]): MaterialView[] {
  const raw = formState["materials"];
  if (!Array.isArray(raw)) return [];
  return raw.map((mat, index) => {
    const present = new Set<string>();
    // 0-based to match the `materials/<i>` validation path; a numeric name/id overrides it.
    let label = `Material ${index}`;
    let regions: number[] = [];
    let values: Record<string, FormStateValue> = {};
    if (mat !== null && typeof mat === "object" && !Array.isArray(mat)) {
      const obj = mat as Record<string, FormStateValue>;
      values = obj;
      const nameVal = obj["name"] ?? obj["id"];
      if (typeof nameVal === "string" && nameVal.length > 0) label = nameVal;
      if (typeof nameVal === "number") label = `Material ${nameVal}`;
      if (Array.isArray(obj["regions"])) {
        regions = obj["regions"].filter((value): value is number => typeof value === "number");
      }
      for (const block of universeHint) {
        if (obj[block] !== undefined && obj[block] !== null) present.add(block);
      }
      // Object-valued model blocks are config data even when no rule mentions them.
      for (const [key, value] of Object.entries(obj)) {
        if (
          !MATERIAL_META_KEYS.has(key) &&
          value !== null &&
          typeof value === "object" &&
          !Array.isArray(value)
        ) {
          present.add(key);
        }
      }
    }
    return { index, label, present, regions, values };
  });
}

function materialFieldSpecs(state: WorkflowAppState): FieldSpec[] {
  const materials = state.spec?.fields.find((field) => field.name === "materials");
  const item = materials?.type === "array" ? materials.items : undefined;
  return item?.type === "object" ? (item.fields ?? []) : [];
}

/** Optional object/union fields are selectable material blocks. */
function schemaMaterialBlocks(fields: FieldSpec[]): string[] {
  return fields
    .filter(
      (field) =>
        typeof field.name === "string" &&
        !MATERIAL_META_KEYS.has(field.name) &&
        (field.type === "object" || field.type === "union")
    )
    .map((field) => field.name as string);
}

export function renderMaterialsStep(
  state: WorkflowAppState,
  container: HTMLElement,
  callbacks: MaterialsStepCallbacks = {}
): void {
  container.replaceChildren();

  // The engine skips `material`-scope rules, so no `ConstraintEngine` is built here.
  const card = activeWorkflowCard(state);
  const shell = createStepShell("materials", "Materials");
  container.appendChild(shell.root);

  if (card === null) {
    shell.body.appendChild(emptyNote(EMPTY_MESSAGE, "data-step-empty"));
    return;
  }

  const rules = blockCompatRules(state.constraints?.rules ?? []);
  const fieldSpecs = materialFieldSpecs(state);

  shell.body.appendChild(renderCompatLegend(rules));

  // Rules describe relationships, not the full catalogue: seed the universe from
  // MaterialConfig so blocks no rule mentions stay addable.
  const ruleUniverse = blockUniverse(rules, new Set(schemaMaterialBlocks(fieldSpecs)));
  const materials = materialsFromForm(state.formState, ruleUniverse);

  if (materials.length === 0) {
    shell.body.appendChild(emptyNote(NO_MATERIALS_NOTE, "data-materials-empty"));
    const addBtn = document.createElement("button");
    addBtn.type = "button";
    addBtn.className = "nw-button nw-button--primary";
    addBtn.style.marginTop = "1rem";
    addBtn.textContent = "Add Material";
    addBtn.addEventListener("click", () => callbacks.onAddMaterial?.());
    shell.body.appendChild(addBtn);
    return;
  }

  const requested = Number(container.dataset["materialSelection"] ?? "0");
  const initialIndex = materials.some((material) => material.index === requested)
    ? requested
    : materials[0].index;
  container.dataset["materialSelection"] = String(initialIndex);

  const workspace = document.createElement("div");
  workspace.className = "materials-workspace";
  workspace.setAttribute("data-materials-workspace", "");

  const master = document.createElement("aside");
  master.className = "materials-master";
  const masterHeading = document.createElement("div");
  masterHeading.className = "materials-master-heading";
  masterHeading.style.display = "flex";
  masterHeading.style.justifyContent = "space-between";
  masterHeading.style.alignItems = "center";
  
  const headingText = document.createElement("div");
  headingText.innerHTML = `<strong>Material definitions</strong><span>${materials.length}</span>`;
  masterHeading.appendChild(headingText);

  const addMasterBtn = document.createElement("button");
  addMasterBtn.type = "button";
  addMasterBtn.className = "nw-button nw-button--small nw-button--secondary";
  addMasterBtn.textContent = "Add";
  addMasterBtn.addEventListener("click", () => callbacks.onAddMaterial?.());
  masterHeading.appendChild(addMasterBtn);

  master.appendChild(masterHeading);

  const search = document.createElement("input");
  search.type = "search";
  search.className = "materials-search";
  search.placeholder = "Filter materials";
  search.setAttribute("aria-label", "Filter materials");
  master.appendChild(search);

  const list = document.createElement("div");
  list.className = "materials-master-list";
  list.setAttribute("role", "listbox");
  master.appendChild(list);

  const detail = document.createElement("div");
  detail.className = "materials-detail";

  const selectMaterial = (index: number): void => {
    container.dataset["materialSelection"] = String(index);
    for (const button of list.querySelectorAll<HTMLButtonElement>("[data-material-select]")) {
      const selected = button.dataset["materialSelect"] === String(index);
      button.setAttribute("aria-selected", String(selected));
    }
    for (const panel of detail.querySelectorAll<HTMLElement>("[data-material-card]")) {
      panel.hidden = panel.dataset["materialCard"] !== String(index);
    }
  };

  for (const material of materials) {
    const button = renderMaterialMasterItem(material, materialValidationMessages(state, material.index));
    button.addEventListener("click", () => selectMaterial(material.index));
    list.appendChild(button);

    const panel = renderMaterialCard(
      rules,
      material,
      fieldSpecs,
      callbacks,
      materialValidationMessages(state, material.index)
    );
    detail.appendChild(panel);
  }

  search.addEventListener("input", () => {
    const query = search.value.trim().toLocaleLowerCase();
    for (const button of list.querySelectorAll<HTMLButtonElement>("[data-material-select]")) {
      button.hidden = query.length > 0 && !button.textContent?.toLocaleLowerCase().includes(query);
    }
  });

  workspace.append(master, detail);
  shell.body.appendChild(workspace);
  selectMaterial(initialIndex);
}

function materialValidationMessages(state: WorkflowAppState, index: number): string[] {
  const messages: string[] = [];
  for (const error of state.schemaValidation?.errors ?? []) {
    if (error.loc[0] === "materials" && error.loc[1] === index) messages.push(error.msg);
  }
  for (const violation of state.workflowValidation?.violations ?? []) {
    if (violation.field_path.startsWith("materials[")) messages.push(violation.message);
  }
  return [...new Set(messages)];
}

function renderMaterialMasterItem(material: MaterialView, validation: string[]): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "materials-master-item";
  button.dataset["materialSelect"] = String(material.index);
  button.setAttribute("role", "option");

  const title = document.createElement("strong");
  title.textContent = material.label;
  const summary = document.createElement("span");
  summary.textContent = `${material.present.size} model block${material.present.size === 1 ? "" : "s"} · ${material.regions.length} volume tag${material.regions.length === 1 ? "" : "s"}`;
  const status = document.createElement("span");
  status.className = validation.length > 0 ? "materials-status materials-status--error" : "materials-status";
  status.textContent = validation.length > 0 ? `${validation.length} issue${validation.length === 1 ? "" : "s"}` : "Configured";
  button.append(title, summary, status);
  return button;
}

function renderCompatLegend(rules: ConstraintRule[]): HTMLElement {
  const legend = document.createElement("div");
  legend.className = "material-compat-legend";
  legend.setAttribute("data-block-compat-rules", "");
  for (const rule of rules) {
    const item = document.createElement("p");
    item.className = "material-compat-rule";
    item.setAttribute("data-compat-rule", rule.id);
    item.setAttribute("data-rule-kind", rule.kind);
    item.textContent = rule.message;
    legend.appendChild(item);
  }
  return legend;
}

function renderMaterialCard(
  rules: ConstraintRule[],
  material: MaterialView,
  fieldSpecs: FieldSpec[],
  callbacks: MaterialsStepCallbacks,
  validation: string[]
): HTMLElement {
  const card = document.createElement("div");
  card.className = "material-card";
  card.setAttribute("data-material-card", String(material.index));

  const header = document.createElement("header");
  header.className = "material-card-header";
  const heading = document.createElement("div");
  const title = document.createElement("h3");
  title.className = "material-card-title";
  title.textContent = material.label;
  const meta = document.createElement("p");
  meta.textContent = `${material.regions.length} assigned volume tag${material.regions.length === 1 ? "" : "s"}`;
  heading.append(title, meta);
  const state = document.createElement("span");
  state.className = validation.length > 0 ? "materials-status materials-status--error" : "materials-status";
  state.textContent = validation.length > 0 ? "Needs attention" : "Configured";

  const controls = document.createElement("div");
  controls.style.display = "flex";
  controls.style.gap = "0.5rem";
  controls.style.alignItems = "center";
  
  const deleteBtn = document.createElement("button");
  deleteBtn.type = "button";
  deleteBtn.className = "nw-button nw-button--small nw-button--danger";
  deleteBtn.textContent = "Delete";
  deleteBtn.addEventListener("click", () => callbacks.onRemoveMaterial?.(material.index));
  
  controls.append(state, deleteBtn);
  header.append(heading, controls);
  card.appendChild(header);

  if (material.regions.length > 0) {
    const regions = document.createElement("div");
    regions.className = "material-region-chips";
    regions.setAttribute("aria-label", "Assigned volume tags");
    for (const region of material.regions) {
      const chip = document.createElement("span");
      chip.textContent = `Volume ${region}`;
      regions.appendChild(chip);
    }
    card.appendChild(regions);
  }

  if (validation.length > 0) {
    const issues = document.createElement("div");
    issues.className = "material-validation";
    issues.setAttribute("role", "alert");
    issues.setAttribute("data-material-validation", String(material.index));
    for (const message of validation) {
      const item = document.createElement("p");
      item.textContent = message;
      issues.appendChild(item);
    }
    card.appendChild(issues);
  }

  const behaviorSpec = fieldSpecs.find((field) => field.name === "type");
  if (behaviorSpec) {
    const behavior = document.createElement("div");
    behavior.className = "material-behavior-editor";
    behavior.setAttribute("data-material-behavior-editor", String(material.index));
    renderForm(
      { model: "MaterialConfig", fields: [behaviorSpec], reveals: [] },
      material.values,
      behavior,
      {
        validateOnChange: false,
        onStateChange: () => callbacks.onMaterialChange?.(material.index),
      }
    );
    const label = behavior.querySelector<HTMLLabelElement>('label[for="field--type"]');
    if (label) label.textContent = "Material behavior (required)";
    const input = behavior.querySelector<HTMLInputElement>('[data-path="type"]');
    if (input) {
      input.placeholder = "e.g. Elastic, PowerLawSimp, JohnsonCook";
      input.required = true;
    }
    // The constitutive-law `type` is required separately from the blocks (ticonstit
    // dispatches on it) and is easy to miss.
    const behaviorHint = document.createElement("p");
    behaviorHint.className = "material-behavior-hint";
    behaviorHint.setAttribute("data-material-behavior-hint", "");
    behaviorHint.textContent =
      "The constitutive-law name the solver dispatches on — required, and separate from the model blocks below (e.g. 'PowerLawSimp' for an Elastic + Plastic power-law material).";
    behavior.appendChild(behaviorHint);
    card.appendChild(behavior);
  }

  const blocks = document.createElement("div");
  blocks.className = "material-blocks";
  const selectableBlocks = new Set([...material.present, ...schemaMaterialBlocks(fieldSpecs)]);
  for (const block of blockUniverse(rules, selectableBlocks)) {
    blocks.appendChild(renderBlockToggle(rules, material, block, callbacks));
  }
  card.appendChild(blocks);

  const configured = [...material.present].sort();
  if (configured.length > 0) {
    const detailGrid = document.createElement("div");
    detailGrid.className = "material-model-grid";
    for (const block of configured) {
      detailGrid.appendChild(
        renderModelBlock(
          block,
          material.values[block],
          fieldSpecs.find((field) => field.name === block),
          material,
          callbacks
        )
      );
    }
    card.appendChild(detailGrid);
  }

  for (const miss of missingRequirements(rules, material.present)) {
    const warn = document.createElement("p");
    warn.className = "material-block-requires";
    warn.setAttribute("data-block-requires", miss.block);
    warn.setAttribute("data-rule-id", miss.ruleId);
    warn.title = miss.message;
    warn.textContent = miss.message;
    card.appendChild(warn);
  }

  return card;
}

function renderModelBlock(
  block: string,
  value: FormStateValue | undefined,
  fieldSpec: FieldSpec | undefined,
  material: MaterialView,
  callbacks: MaterialsStepCallbacks
): HTMLElement {
  const details = document.createElement("details");
  details.className = "material-model-block";
  details.open = true;
  details.dataset["modelBlock"] = block;
  const summary = document.createElement("summary");
  summary.textContent = block;
  details.appendChild(summary);

  if (fieldSpec) {
    const editor = document.createElement("div");
    editor.className = "material-model-editor";
    editor.setAttribute("data-material-model-editor", block);
    renderForm(
      { model: "MaterialConfig", fields: [fieldSpec], reveals: [] },
      material.values,
      editor,
      {
        validateOnChange: false,
        onStateChange: () => callbacks.onMaterialChange?.(material.index),
      }
    );
    details.appendChild(editor);
    return details;
  }

  // No field spec for this block: show its parameters read-only.
  const body = document.createElement("dl");
  if (value !== null && typeof value === "object" && !Array.isArray(value)) {
    for (const [name, fieldValue] of Object.entries(value)) {
      const term = document.createElement("dt");
      term.textContent = name;
      const description = document.createElement("dd");
      description.textContent = formatMaterialValue(fieldValue);
      body.append(term, description);
    }
  }
  if (body.childElementCount === 0) {
    const empty = document.createElement("p");
    empty.className = "material-model-empty";
    empty.textContent = "Block is present; no parameters are set yet.";
    details.appendChild(empty);
  } else {
    details.appendChild(body);
  }
  return details;
}

function formatMaterialValue(value: FormStateValue): string {
  if (value === null) return "—";
  if (Array.isArray(value)) return value.map((item) => formatMaterialValue(item)).join(", ");
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

function renderBlockToggle(
  rules: ConstraintRule[],
  material: MaterialView,
  block: string,
  callbacks: MaterialsStepCallbacks
): HTMLElement {
  const verdict = blockVerdict(rules, material.present, block);
  const present = material.present.has(block);
  const blockable = verdict.state === "incompatible";

  const wrap = document.createElement("label");
  wrap.className = `material-block material-block--${verdict.state}`;
  wrap.setAttribute("data-block", block);
  wrap.setAttribute("data-block-state", verdict.state);
  if (verdict.ruleId) wrap.setAttribute("data-rule-id", verdict.ruleId);
  if (verdict.message) wrap.title = verdict.message;

  const cb = document.createElement("input");
  cb.type = "checkbox";
  cb.className = "material-block-toggle";
  cb.setAttribute("data-block-toggle", block);
  cb.checked = present;
  // A block that cannot be added yet is disabled; a present block stays toggleable for removal.
  cb.disabled = blockable && !present;
  cb.addEventListener("change", () => {
    callbacks.onToggleBlock?.(material.index, block, cb.checked);
  });
  wrap.appendChild(cb);

  const name = document.createElement("span");
  name.className = "material-block-name";
  name.textContent = block;
  wrap.appendChild(name);

  if (verdict.message) {
    const chip = document.createElement("span");
    chip.className = `step-chip step-chip--${verdict.state}`;
    chip.setAttribute("data-block-reason", verdict.state);
    chip.textContent = verdict.message;
    wrap.appendChild(chip);
  }

  return wrap;
}

function emptyNote(text: string, dataAttr: string): HTMLElement {
  const p = document.createElement("p");
  p.className = "workflow-step-empty";
  p.setAttribute(dataAttr, "");
  p.textContent = text;
  return p;
}
