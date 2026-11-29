import { describe, expect, it } from "vitest";
import { renderWorkflowPicker } from "../../src/authoring/workflow_picker.ts";
import {
  collectOwnedFields,
  createWorkflowState,
  isFieldLocked,
  projectWorkflowCard,
} from "../../src/authoring/workflow_state.ts";
import { evidence, mockWorkflow, storeWith, tinyProfile } from "./helpers.ts";

describe("generic workflow picker", () => {
  it("renders provider maturity, evidence, gates, and notes without applying a seed", () => {
    const documents = storeWith({ mode: "demo" });
    const workflow = mockWorkflow("author-and-run", {
      title: "Author and run",
      description: "Guided authoring then a run.",
      evidence: [evidence("demo", "examples/mockapp/demos/01", "demo-backed")],
      seed: {
        kind: "patch",
        patch: [{ op: "replace", path: "/mode", value: "verification" }],
      },
      maturity: "stable",
      gate: "demo",
      gate_satisfied: true,
      notes: ["Provider-authored note"],
    });
    const workflows = createWorkflowState([workflow]);
    const host = document.createElement("div");
    document.body.appendChild(host);
    renderWorkflowPicker([workflow], host, { store: documents, workflows });

    const card = host.querySelector("[data-workflow-card='author-and-run']");
    expect(card).not.toBeNull();
    expect(card?.querySelector("[data-workflow-card-maturity]")?.textContent).toBe("stable");
    expect(card?.querySelector("[data-workflow-card-gate]")?.textContent).toBe("demo");
    expect(card?.querySelector("[data-workflow-card-evidence]")?.textContent).toMatch(
      /demo · examples\/mockapp\/demos\/01/
    );
    expect(card?.querySelector("[data-workflow-card-notes]")?.textContent).toMatch(
      /Provider-authored note/
    );
    expect(host.textContent).not.toMatch(/Simulation setup/);
    expect(host.textContent).not.toMatch(/Mechanics, damage, thermal/);

    card?.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    expect(documents.getState().authored).toEqual({ mode: "demo" });
    expect(host.querySelector("[data-patch-preview]")).not.toBeNull();
    expect(workflows.selectedId()).toBe("author-and-run");

    host.querySelector<HTMLButtonElement>("[data-patch-preview-apply]")?.click();
    expect(documents.getState().authored).toEqual({ mode: "verification" });
  });

  it("keeps gated workflows visible and disabled using provider notes", () => {
    const workflow = mockWorkflow("gated", {
      title: "Gated",
      gate: "benchmark",
      gate_satisfied: false,
      notes: ["Needs a benchmark citation."],
    });
    const host = document.createElement("div");
    renderWorkflowPicker([workflow], host);
    const card = host.querySelector<HTMLButtonElement>("[data-workflow-card='gated']");
    expect(card?.disabled).toBe(true);
    expect(card?.getAttribute("data-workflow-disabled-reason")).toBe(
      "Needs a benchmark citation."
    );
  });

  it("projects locked workflow-owned fields from authoring and workflow data", () => {
    const workflow = mockWorkflow("owned", {
      owned_fields: [
        {
          pointer: "/mode",
          exposure: "essential",
          locked: true,
          note: "workflow-owned",
          fixed_value: "demo",
        },
      ],
      field_exposure: { advanced: ["/solver/rtol"] },
    });
    const fields = collectOwnedFields(workflow, tinyProfile());
    expect(isFieldLocked(fields, "/mode")).toBe(true);
    expect(fields.find((field) => field.pointer === "/mode")?.source).toBe("authoring");
    expect(fields.find((field) => field.pointer === "/solver/rtol")?.exposure).toBe("advanced");
    expect(projectWorkflowCard(workflow).selectable).toBe(true);
  });
});
