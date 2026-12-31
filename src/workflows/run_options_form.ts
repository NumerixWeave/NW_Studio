/** Form of the run options, drawn from the service's description of the application and machine. */

import type { Diagnostic, UiStateRef } from "../platform/api.generated.ts";
import type {
  RunOptionChoice,
  RunOptionsController,
  RunOptionsDescriptor,
  RunOptionsState,
  RunOptionValues,
} from "../platform/run_options.ts";
import { applyJsonPatch } from "../platform/document_store.ts";
import { renderSchemaEditor, type SchemaEditorBinding } from "../schema/schema_editor.ts";
import { captureInteractionState, restoreInteractionState } from "./interaction_state.ts";
import type { JsonSchema, JsonSchemaObject } from "../schema/schema_types.ts";

/**
 * Returns the function that stops the form from following the controller. `idScope` names the
 * place on the page: it keeps ids unique and lets the focus return after the page is drawn again.
 */
export function mountRunOptionsForm(
  host: HTMLElement,
  controller: RunOptionsController,
  idScope: string
): () => void {
  const root = document.createElement("section");
  root.className = "nw-run-options";
  root.setAttribute("data-run-options", "");
  root.setAttribute("aria-label", "Run options");
  host.appendChild(root);
  let ownEdit = false;
  let editor: SchemaEditorBinding | null = null;

  function paint(): void {
    // The editor already shows its own edit; drawing it again would take the focus away.
    const state = controller.getState();
    if (ownEdit) {
      editor?.applyDiagnostics(state.diagnostics);
      return;
    }
    const interaction = captureInteractionState(root);
    draw(state);
    restoreInteractionState(root, interaction);
  }

  function draw(state: RunOptionsState): void {
    editor = null;
    root.replaceChildren();
    root.hidden = state.appId === null;
    root.dataset["status"] = state.status;
    const title = document.createElement("h3");
    title.textContent = "How to run";
    root.appendChild(title);
    if (state.status !== "ready") {
      const note = document.createElement("p");
      note.className = "nw-field__hint";
      note.setAttribute("role", "status");
      note.textContent = state.status === "loading" ? "Reading what this machine offers…" : state.message;
      root.appendChild(note);
      if (state.status === "failed") root.appendChild(refreshButton("Try again"));
    }
    if (!state.descriptor) return;
    const descriptor = state.descriptor;
    if (state.status === "ready") root.appendChild(machineLine(descriptor));
    const editorHost = document.createElement("div");
    root.appendChild(editorHost);
    editor = renderSchemaEditor({
      schema: optionsSchema(descriptor, state.values),
      document: { ...state.values },
      container: editorHost,
      idScope,
      uiState: choiceStates(descriptor),
      diagnostics: state.diagnostics as Diagnostic[],
      onPatch: (ops) => {
        const before = controller.getState().values;
        const values = applyJsonPatch(before, ops) as RunOptionValues;
        // The form shows GPUs only for cuda, and the service refuses them for anything else.
        if (values["backend"] !== "cuda") delete values["devices"];
        // Backend and launcher decide which other options make sense.
        const redraw = before["backend"] !== values["backend"] || before["launcher"] !== values["launcher"];
        ownEdit = !redraw;
        controller.setValues(values);
        ownEdit = false;
      },
    });
  }

  function refreshButton(label: string): HTMLButtonElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "nw-button nw-button--quiet nw-button--small";
    button.textContent = label;
    button.setAttribute("data-run-options-refresh", "");
    button.addEventListener("click", () => void controller.load(controller.getState().appId, true));
    return button;
  }

  function machineLine(descriptor: RunOptionsDescriptor): HTMLElement {
    const line = document.createElement("p");
    line.className = "nw-field__hint";
    const machine = descriptor.machine;
    const parts = [
      typeof machine?.gpu_count === "number" ? count(machine.gpu_count, "GPU") : "",
      typeof machine?.cpu_count === "number" ? count(machine.cpu_count, "CPU core") : "",
    ].filter(Boolean);
    line.textContent = parts.length > 0 ? `This machine: ${parts.join(", ")}. ` : "";
    line.appendChild(refreshButton("Check again"));
    return line;
  }

  const stop = controller.subscribe(paint);
  paint();
  return () => {
    stop();
    root.remove();
  };
}

function count(value: number, noun: string): string {
  return `${value} ${noun}${value === 1 ? "" : "s"}`;
}

/** The options schema, limited to what the current choice can use. */
function optionsSchema(descriptor: RunOptionsDescriptor, values: RunOptionValues): JsonSchema {
  const schema = descriptor.options_schema;
  if (typeof schema !== "object" || !schema.properties) return { type: "object", properties: {} };
  const { description: _description, ...root } = schema;
  const properties: Record<string, JsonSchema> = Object.fromEntries(
    Object.entries(schema.properties).map(([name, property]) => [name, withPlainDefault(property)])
  );
  const limit = processLimit(descriptor, values);
  const processes = properties["processes"];
  if (limit !== null && typeof processes === "object") properties["processes"] = withMaximum(processes, limit);
  if (values["backend"] !== "cuda") delete properties["devices"];
  return { ...root, title: "Options", properties };
}

/** Unlike a document field, an option that is not set has an effect: the service decides. */
function withPlainDefault(schema: JsonSchema): JsonSchema {
  if (typeof schema !== "object" || !("default" in schema)) return schema;
  const { default: value, description, ...rest } = schema;
  if (value === null) return { ...rest, description: description ?? "If not set, the service chooses." };
  const note = `Default: ${String(value)}.`;
  return { ...rest, description: description ? `${description} ${note}` : note };
}

function withMaximum(schema: JsonSchemaObject, limit: number): JsonSchemaObject {
  const maximum = Math.min(limit, schema.maximum ?? limit);
  const note = `Up to ${maximum} on this machine.`;
  return { ...schema, maximum, description: schema.description ? `${schema.description} ${note}` : note };
}

/** Most processes that the chosen launcher, or any available one, can start. */
function processLimit(descriptor: RunOptionsDescriptor, values: RunOptionValues): number | null {
  const launchers = (descriptor.launchers ?? []).filter((choice) => choice.available !== false);
  const chosen = launchers.filter((choice) => choice.value === values["launcher"]);
  const limits = (chosen.length > 0 ? chosen : launchers)
    .map((choice) => choice.max_processes)
    .filter((limit): limit is number => typeof limit === "number");
  return limits.length > 0 ? Math.max(...limits) : null;
}

function choiceStates(descriptor: RunOptionsDescriptor): UiStateRef[] {
  return [
    choiceState("/backend", descriptor.backends ?? []),
    choiceState("/launcher", descriptor.launchers ?? []),
  ];
}

function choiceState(pointer: string, choices: readonly RunOptionChoice[]): UiStateRef {
  return {
    pointer,
    visible: true,
    enabled: true,
    state: "supported",
    reason: "",
    options: choices.map((choice) => ({
      value: choice.value,
      available: choice.available !== false,
      state: choice.available === false ? "unavailable" : choice.maturity === "experimental" ? "experimental" : "supported",
      reason: choice.unavailable_reason ?? "",
    })),
  } as UiStateRef;
}
