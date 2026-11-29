import { afterEach, describe, expect, it } from "vitest";
import { unifyDiagnostics } from "../../src/platform/field_state.ts";
import { renderUnifiedIssues } from "../../src/inspector/issues_tab.ts";
import { renderDocumentInspector } from "../../src/inspector/document_tab.ts";
import { diagnostic, sampleDocument } from "./helpers.ts";

afterEach(() => {
  document.body.replaceChildren();
});

describe("unified diagnostics", () => {
  it("keeps structural and semantic findings in one model with source and severity", () => {
    const unified = unifyDiagnostics([
      diagnostic({
        code: "schema.required",
        message: "name is required",
        pointer: "/name",
        source: "schema",
        severity: "error",
      }),
      diagnostic({
        code: "provider.unsupported_mode",
        message: "mode is unsupported at runtime",
        pointer: "/mode",
        source: "provider",
        severity: "error",
        details: { kind: "support" },
      }),
      diagnostic({
        code: "resource.missing",
        message: "mesh file is missing",
        pointer: "/mesh/path",
        source: "provider",
        severity: "warning",
      }),
    ]);
    expect(unified.map((item) => item.kind)).toEqual(["structural", "support", "resource"]);
    expect(unified[0]?.source).toBe("schema");
    expect(unified[1]?.source).toBe("provider");
  });

  it("still lists an issue when the guided page omits the field", () => {
    const formRoot = document.createElement("div");
    const visible = document.createElement("input");
    visible.setAttribute("data-pointer", "/name");
    formRoot.appendChild(visible);
    document.body.appendChild(formRoot);
    const container = document.createElement("div");
    document.body.appendChild(container);
    renderUnifiedIssues(
      unifyDiagnostics([
        diagnostic({ message: "name is required", pointer: "/name", source: "schema" }),
        diagnostic({
          message: "hidden solver option is unsupported",
          pointer: "/solver/secret",
          source: "provider",
          details: { kind: "support" },
        }),
      ]),
      [],
      container,
      { formRoot }
    );
    const hidden = container.querySelector<HTMLElement>('[data-diagnostic-pointer="/solver/secret"]')!;
    expect(hidden).toBeTruthy();
    expect(hidden.getAttribute("data-field-visible")).toBe("false");
    expect(hidden.textContent).toContain("hidden solver option is unsupported");
    expect(container.querySelector('[data-diagnostic-pointer="/name"]')?.getAttribute("data-field-visible")).toBe(
      "true"
    );
  });

  it("shows evaluation status in the document inspector without requiring a guided control", () => {
    const container = document.createElement("div");
    document.body.appendChild(container);
    const documentState = {
      ...sampleDocument({ name: "case" }),
      rendered: "name: case\n",
      valid: false,
    };
    renderDocumentInspector(documentState, container, {
      requestRevision: 1,
      evaluationRevision: 2,
      valid: false,
      diagnostics: unifyDiagnostics([
        diagnostic({ message: "off-page issue", pointer: "/not/in/guided", source: "provider" }),
      ]),
      suggestedFixes: [],
      uiState: [],
      result: {
        valid: false,
        diagnostics: [],
        suggested_fixes: [],
        ui_state: [],
        document: {
          app_id: "mockapp",
          schema_id: "mock.schema",
          schema_version: { major: 1, minor: 0, patch: 0 },
          authored: { name: "case" },
          normalized: { name: "case" },
          provider_revision: "rev-1",
          source: null,
        },
      },
      document: documentState,
    });
    expect(container.getAttribute("data-document-eval") ?? container.firstElementChild?.getAttribute("data-document-eval")).toBe(
      "invalid"
    );
    expect(container.textContent).toContain("Evaluation reported issues");
    expect(container.querySelector("[data-document-render='yaml']")?.textContent).toContain("name: case");
  });
});
