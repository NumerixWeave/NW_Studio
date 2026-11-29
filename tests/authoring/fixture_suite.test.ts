import { describe, expect, it } from "vitest";
import {
  MAX_CONDITION_DEPTH,
  MAX_CONDITION_TERMS,
  conditionDepth,
  evaluateCondition,
} from "../../src/authoring/conditions.ts";
import {
  checkProfileMatchesManifest,
  parseAuthoringProfile,
  parseWidgetRef,
  validateAuthoringProfile,
} from "../../src/authoring/validate.ts";
import type { WorkflowStepId } from "../../src/workflows/workflow_types.ts";
import { widgetId } from "../../src/authoring/authoring_types.ts";
import { loadMockAuthoringProfile, loadMockManifest } from "./helpers.ts";
import type { ManifestIdentity } from "../../src/authoring/authoring_types.ts";

describe("authoring fixture suite", () => {
  it("parses the mockapp profile with string page ids", () => {
    const profile = validateAuthoringProfile(loadMockAuthoringProfile());
    expect(profile.app_id).toBe("mockapp");
    expect(profile.views).toHaveLength(1);
    const pages = profile.views[0]!.pages.map((page) => page.id);
    expect(pages).toEqual(["geometry", "solution"]);
    const asStep: WorkflowStepId[] = pages;
    expect(asStep).toEqual(["geometry", "solution"]);
    const widget = profile.views[0]!.pages[0]!.blocks[0]!.fields[0]!.widget;
    expect(widget).not.toBeNull();
    expect(widgetId(widget!)).toBe("file-picker@1");
    expect(widget!.fallback).toBe("optional");
  });

  it("keeps the condition vocabulary closed and bounded", () => {
    const profile = parseAuthoringProfile(loadMockAuthoringProfile());
    const iteration = profile.views[0]!.pages[1]!.blocks[1]!;
    expect(iteration.visible_when?.op).toBe("equals");
    expect(evaluateCondition(iteration.visible_when!, { mode: "implicit" })).toBe(true);
    expect(evaluateCondition(iteration.visible_when!, { mode: "explicit" })).toBe(false);
    const enabled = iteration.fields[1]!.enabled_when!;
    expect(enabled.op).toBe("all_of");
    expect(conditionDepth(enabled)).toBeLessThanOrEqual(MAX_CONDITION_DEPTH);
    expect(MAX_CONDITION_TERMS).toBe(16);
    expect(MAX_CONDITION_DEPTH).toBe(4);
    expect(evaluateCondition(enabled, { mode: "implicit", solver: { kind: "cg" } })).toBe(true);
  });

  it("matches the mockapp manifest majors", () => {
    const profile = parseAuthoringProfile(loadMockAuthoringProfile());
    const manifest = loadMockManifest() as unknown as ManifestIdentity;
    expect(checkProfileMatchesManifest(profile, manifest)).toEqual([]);
    const mismatched = {
      ...manifest,
      versions: {
        ...manifest.versions,
        widget: { major: 9, minor: 0, patch: 0 },
      },
    };
    const errors = checkProfileMatchesManifest(profile, mismatched);
    expect(errors[0]?.code).toBe("incompatible_widget_major");
    expect(errors[0]?.message).toContain("9.0.0");
  });

  it("parses versioned widget ids", () => {
    const ref = parseWidgetRef("mesh-picker@2");
    expect(widgetId(ref)).toBe("mesh-picker@2");
    expect(() => parseWidgetRef("MeshPicker@1")).toThrow(/mesh-picker@1/);
  });
});
