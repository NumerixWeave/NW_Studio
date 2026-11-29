import { describe, expect, it, vi } from "vitest";

import {
  createButton,
  createCard,
  createChip,
  createDataTable,
  createDisclosure,
  createField,
  createNumberControl,
  createSelect,
  createStatePanel,
  createSwitch,
  createTabs,
  decorateControl,
} from "../src/ui/components.ts";
import { renderLockedKnob, renderScalarKnob } from "../src/workflows/steps/step_kit.ts";

describe("shared UI components", () => {
  it("creates button hierarchy with disabled and loading contracts", () => {
    const onClick = vi.fn();
    const primary = createButton("Run", { variant: "primary", onClick });
    primary.click();
    expect(primary.classList.contains("nw-button--primary")).toBe(true);
    expect(onClick).toHaveBeenCalledOnce();

    const loading = createButton("Loading", { loading: true });
    expect(loading.disabled).toBe(true);
    expect(loading.getAttribute("aria-busy")).toBe("true");
    expect(loading.dataset["uiState"]).toBe("loading");
  });

  it("associates fields with typed controls and exposes semantic states", () => {
    const select = createSelect({
      id: "method",
      value: "cg",
      options: [
        { label: "CG", value: "cg" },
        { label: "Unavailable", value: "blocked", disabled: true },
      ],
    });
    const field = createField(select, { label: "Linear solver", state: "warning", message: "Review" });
    expect(field.querySelector("label")?.htmlFor).toBe("method");
    expect(select.classList.contains("nw-control--select")).toBe(true);
    expect(select.options[1].disabled).toBe(true);
    expect(field.dataset["uiState"]).toBe("warning");

    const numeric = createNumberControl({ id: "youngs", value: 210, unit: "GPa" });
    const numericField = createField(numeric, { label: "Young’s modulus" });
    expect(numericField.querySelector("label")?.htmlFor).toBe("youngs");
    expect(numeric.querySelector(".nw-number-control__unit")?.textContent).toBe("GPa");

    const invalid = document.createElement("input");
    decorateControl(invalid, "error");
    expect(invalid.dataset["uiState"]).toBe("error");
  });

  it("creates accessible switches, tabs, disclosures, tables, cards and chips", () => {
    const toggle = createSwitch({ id: "checkpoint", label: "Write checkpoints", checked: true });
    const input = toggle.querySelector<HTMLInputElement>("input")!;
    expect(input.getAttribute("role")).toBe("switch");
    expect(input.checked).toBe(true);

    const firstContent = document.createElement("p");
    firstContent.textContent = "first";
    const secondContent = document.createElement("p");
    secondContent.textContent = "second";
    const tabs = createTabs([
      { id: "one", label: "One", content: firstContent },
      { id: "two", label: "Two", content: secondContent },
    ]);
    document.body.appendChild(tabs.root);
    expect(tabs.activeId()).toBe("one");
    tabs.root.querySelector<HTMLButtonElement>("[data-tab='two']")!.click();
    expect(tabs.activeId()).toBe("two");
    expect(tabs.root.querySelector<HTMLElement>("[data-tab-panel='one']")!.hidden).toBe(true);
    const firstTab = tabs.root.querySelector<HTMLButtonElement>("[data-tab='one']")!;
    const secondTab = tabs.root.querySelector<HTMLButtonElement>("[data-tab='two']")!;
    expect(secondTab.getAttribute("aria-controls")).toBe(
      tabs.root.querySelector<HTMLElement>("[data-tab-panel='two']")!.id
    );
    secondTab.focus();
    secondTab.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expect(tabs.activeId()).toBe("one");
    expect(document.activeElement).toBe(firstTab);

    const body = document.createElement("p");
    const disclosure = createDisclosure("Advanced", body);
    expect(disclosure.querySelector("summary")?.textContent).toBe("Advanced");

    const table = createDataTable("Regions", ["ID", "State"], [["1", "valid"]]);
    expect(table.querySelector("caption")?.textContent).toBe("Regions");
    expect(table.querySelectorAll("th")).toHaveLength(2);

    const card = createCard("Elastic", "Small-strain workflow", { selected: true, interactive: true });
    expect(card.getAttribute("aria-pressed")).toBe("true");
    expect(createChip("valid", "success").dataset["tone"]).toBe("success");
  });

  it("renders reusable feedback and integrates shared classes into curated knobs", () => {
    const error = createStatePanel({ state: "error", title: "Invalid", message: "Fix the value." });
    expect(error.getAttribute("role")).toBe("alert");
    const loading = createStatePanel({ state: "loading", title: "Loading", message: "Please wait." });
    expect(loading.getAttribute("aria-busy")).toBe("true");

    const scalar = renderScalarKnob("solver.tol", "Tolerance", 1e-6);
    expect(scalar.classList.contains("nw-field")).toBe(true);
    expect(scalar.querySelector(".nw-control")).not.toBeNull();
    const locked = renderLockedKnob("physics.type", "Analysis", "quasi_static");
    expect(locked.querySelector(".nw-chip--locked")).not.toBeNull();
  });
});
