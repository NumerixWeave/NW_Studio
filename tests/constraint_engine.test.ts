// Fixtures are copied verbatim from the generated manifest, and every assertion
// reads the expected reason/ruleId/evidence from the fixture object, so a test
// passes only if optionState reads the manifest rather than a hard-coded rule.

import { describe, it, expect } from "vitest";
import {
  createConstraintEngine,
  writeDottedPath,
} from "../src/workflows/constraint_engine.ts";
import {
  applyPatch,
  buildPatch,
  formatPatchEntry,
  patchForDisabledOption,
} from "../src/workflows/patch.ts";
import type {
  AllowedOption,
  ConstraintManifest,
  ConstraintRule,
  DisabledOption,
  ExposureRule,
  FormState,
} from "../src/workflows/workflow_types.ts";

const DISABLED_UL: DisabledOption = {
  path: "physics.mechanics.formulation",
  value: "updated_lagrangian",
  reason: "not planned yet",
  policy: "product_policy",
  source: "owner product policy",
  revisit_when: "a real updated_lagrangian runtime path exists (then re-classify by probe)",
  suggested_patch: { "physics.mechanics.formulation": "total_lagrangian" },
};

const DISABLED_MONOLITHIC_COUPLING: DisabledOption = {
  path: "physics.coupling_mode",
  value: "monolithic",
  reason: "monolithic coupling is not implemented; use staggered",
  policy: "not_implemented",
  source: "_validate_no_monolithic_coupling",
  suggested_patch: { "physics.coupling_mode": "staggered" },
};

const RULE_EXPLICIT_DAMAGE: ConstraintRule = {
  id: "explicit_damage_requires_forward_euler_inputs",
  severity: "error",
  scope: "config",
  when: { "physics.damage.solver_approach": "explicit" },
  requires: {
    "physics.mechanics.analysis_type": "explicit_dynamic",
    "physics.damage.model": "phase_field",
    "physics.damage.pf_viscosity": { gt: 0 },
  },
  message:
    "Explicit PFF uses forward-Euler damage mass, so it needs explicit dynamics, a phase_field model, and positive PF viscosity (pf_viscosity > 0).",
  field_path: "physics.damage.pf_viscosity",
  source_validator: "_validate_explicit_damage_approach",
  kind: "requires",
  suggested_patch: {
    "physics.mechanics.analysis_type": "explicit_dynamic",
    "physics.damage.model": "phase_field",
  },
};

const RULE_COUPLED_ASB: ConstraintRule = {
  id: "explicit_coupled_pff_requires_asb_viscosity",
  severity: "error",
  scope: "config",
  when: {
    "physics.damage.solver_approach": "explicit",
    "physics.damage.pf_type": "coupled",
  },
  requires: { "physics.damage.pf_viscosity_asb": { gt: 0 } },
  message:
    "Coupled explicit PFF drives a second (ASB/shear) damage field, so it also needs pf_viscosity_asb > 0 for the forward-Euler shear sweep.",
  field_path: "physics.damage.pf_viscosity_asb",
  source_validator: "_validate_explicit_damage_approach",
  kind: "requires",
};

// A config-scope kind:"rejected" rule — proves optionState maps rejected -> disabled.
const RULE_MCV_REJECTED: ConstraintRule = {
  id: "mcv_thermal_forbids_dsource_dt",
  severity: "error",
  scope: "config",
  when: {
    "solver.thermal.type": "implicit_mcv",
    "physics.thermal.coupling": "staggered",
    "solver.thermal.include_dsource_dt": true,
  },
  requires: { "solver.thermal.include_dsource_dt": false },
  message:
    "solver.thermal.include_dsource_dt is invalid under implicit_mcv + staggered thermal coupling: the plastic source is piecewise-constant over the thermal sub-step, so tau*ds/dt vanishes. Rejected ONLY on this MCV staggered path — it stays legal for non-MCV staggered thermal.",
  field_path: "solver.thermal.include_dsource_dt",
  source_validator: "_validate_mcv_thermal_consistency",
  kind: "rejected",
  suggested_patch: { "solver.thermal.include_dsource_dt": false },
};

const ALLOWED_COUPLED: AllowedOption = {
  path: "physics.damage.pf_type",
  value: "coupled",
  status: "allowed",
  corrects_claim: "The retired sim-setup lessons.md flagged pf_type=coupled as a blocked ERROR.",
  evidence: [
    "apps/tifem/src/tifem/Sim_managers/config/schema.py",
    "examples/fem/demos/12_expdyn_tl_jc_coupled_pff/config.yaml",
    "examples/fem/demos/21_expanding_shell_coupled/config.yaml",
  ],
};

const ALLOWED_HYBRID: AllowedOption = {
  path: "solver.damage.phi_solver.type",
  value: "hybrid",
  status: "allowed",
  corrects_claim:
    "The retired sim-setup lessons.md flagged phi_solver.type=hybrid as not factory-supported.",
  evidence: [
    "apps/tifem/src/tifem/Sim_managers/config/schema.py",
    "apps/tifem/src/tifem/Sim_managers/factories/solver_factory.py",
  ],
};

const EXPOSURE_TL: ExposureRule = {
  path: "physics.mechanics.formulation",
  value: "total_lagrangian",
  exposure: "primary",
  note: "primary/default for most workflows",
};

const EXPOSURE_ELEMENT_DUMP: ExposureRule = {
  path: "output.element_dump.enabled",
  value: "true",
  exposure: "advanced",
  note: "advanced; show only when TL + a plastic material exists",
};

// The exposure_levels twin of the updated_lagrangian disable; one test drops the
// disabled_options twin to exercise the exposure-only fall-through.
const EXPOSURE_UL_DISABLED: ExposureRule = {
  path: "physics.mechanics.formulation",
  value: "updated_lagrangian",
  exposure: "disabled",
  note: "disabled globally by product policy — not planned yet",
};

/** The manifest fixture the engine consumes (real tifem entries, live envelope). */
const MANIFEST: ConstraintManifest = {
  version: 1,
  app: "tifem",
  app_status: "live",
  repo_sha: "a88adde6e946570414d7a66cfca6f638fce4bcdb",
  generated_at: "2026-07-08T17:24:17+00:00",
  validator_currency: { ok: true, checks: [] },
  rules: [RULE_EXPLICIT_DAMAGE, RULE_COUPLED_ASB, RULE_MCV_REJECTED],
  disabled_options: [DISABLED_UL, DISABLED_MONOLITHIC_COUPLING],
  allowed_options: [ALLOWED_COUPLED, ALLOWED_HYBRID],
  exposure_levels: [EXPOSURE_TL, EXPOSURE_ELEMENT_DUMP],
};

/** The explicit-PFF workflow form, coupled damage, ASB viscosity NOT yet set (0). */
function explicitCoupledForm(asbViscosity: number): FormState {
  return {
    physics: {
      damage: {
        solver_approach: "explicit",
        pf_type: "coupled",
        model: "phase_field",
        pf_viscosity: 1.0,
        pf_viscosity_asb: asbViscosity,
      },
      mechanics: { analysis_type: "explicit_dynamic" },
    },
  };
}

describe("constraint engine", () => {
  const engine = createConstraintEngine(MANIFEST);

  it("unsupported options render disabled with a reason and ruleId from the manifest", () => {
    const state = engine.optionState("physics.coupling_mode", "monolithic", {}, "elastic");

    expect(state.kind).toBe("disabled");
    if (state.kind !== "disabled") throw new Error("unreachable");

    expect(state.reason).toBe(DISABLED_MONOLITHIC_COUPLING.reason);
    expect(state.ruleId).toBe(DISABLED_MONOLITHIC_COUPLING.source);
    expect(state.reason).toBe("monolithic coupling is not implemented; use staggered");

    // A value with no disabled_options entry at the same path is not disabled.
    expect(engine.optionState("physics.coupling_mode", "staggered", {}, "elastic").kind).toBe(
      "enabled"
    );
  });

  it("coupled requires pf_viscosity_asb; hybrid is advanced/experimental, not invalid", () => {
    // With pf_viscosity_asb unmet, coupled surfaces the rule as a warning, not invalid.
    const coupled = engine.optionState(
      "physics.damage.pf_type",
      "coupled",
      explicitCoupledForm(0.0),
      "explicit_pff"
    );
    expect(coupled.kind).toBe("warning");
    if (coupled.kind !== "warning") throw new Error("unreachable");
    expect(coupled.ruleId).toBe(RULE_COUPLED_ASB.id);
    expect(coupled.message).toBe(RULE_COUPLED_ASB.message); // straight from the manifest
    expect(coupled.message).toContain("pf_viscosity_asb");

    // Once pf_viscosity_asb > 0 the rule no longer fires and coupled falls
    // through to its allowed_options entry (experimental).
    const coupledSatisfied = engine.optionState(
      "physics.damage.pf_type",
      "coupled",
      explicitCoupledForm(5.0),
      "explicit_pff"
    );
    expect(coupledSatisfied.kind).toBe("experimental");
    if (coupledSatisfied.kind !== "experimental") throw new Error("unreachable");
    expect(coupledSatisfied.message).toBe(ALLOWED_COUPLED.corrects_claim);
    expect(coupledSatisfied.evidence).toEqual(ALLOWED_COUPLED.evidence);

    const hybrid = engine.optionState(
      "solver.damage.phi_solver.type",
      "hybrid",
      {},
      "explicit_pff"
    );
    expect(hybrid.kind).toBe("experimental");
    if (hybrid.kind !== "experimental") throw new Error("unreachable");
    expect(hybrid.message).toBe(ALLOWED_HYBRID.corrects_claim);
    expect(hybrid.evidence).toEqual(ALLOWED_HYBRID.evidence);
    expect(hybrid.evidence).toHaveLength(2);
  });

  it("updated_lagrangian disabled reason reads 'not planned yet' (from the manifest)", () => {
    const state = engine.optionState(
      "physics.mechanics.formulation",
      "updated_lagrangian",
      {},
      "elastic"
    );
    expect(state.kind).toBe("disabled");
    if (state.kind !== "disabled") throw new Error("unreachable");
    expect(state.reason).toBe(DISABLED_UL.reason);
    expect(state.reason).toBe("not planned yet");
    expect(state.ruleId).toBe(DISABLED_UL.source);

    expect(
      engine.optionState("physics.mechanics.formulation", "total_lagrangian", {}, "elastic").kind
    ).toBe("enabled");
  });

  it("a config kind:'rejected' rule maps to disabled; exposure advanced maps to experimental", () => {
    const mcvForm: FormState = {
      solver: { thermal: { type: "implicit_mcv", include_dsource_dt: true } },
      physics: { thermal: { coupling: "staggered" } },
    };
    const rejected = engine.optionState(
      "solver.thermal.include_dsource_dt",
      true,
      mcvForm,
      "thermal"
    );
    expect(rejected.kind).toBe("disabled");
    if (rejected.kind !== "disabled") throw new Error("unreachable");
    expect(rejected.ruleId).toBe(RULE_MCV_REJECTED.id);
    expect(rejected.reason).toBe(RULE_MCV_REJECTED.message);

    const advanced = engine.optionState("output.element_dump.enabled", true, {}, "damage");
    expect(advanced.kind).toBe("experimental");
    if (advanced.kind !== "experimental") throw new Error("unreachable");
    expect(advanced.message).toBe(EXPOSURE_ELEMENT_DUMP.note);
    expect(advanced.evidence).toEqual([]);
  });

  it("exposure 'disabled' with NO disabled_options twin maps to disabled (not enabled)", () => {
    // An exposure "disabled" verdict with no disabled_options twin must still
    // disable, with reason/ruleId from the exposure entry.
    const manifestNoTwin: ConstraintManifest = {
      ...MANIFEST,
      disabled_options: [DISABLED_MONOLITHIC_COUPLING], // no updated_lagrangian twin
      exposure_levels: [EXPOSURE_TL, EXPOSURE_ELEMENT_DUMP, EXPOSURE_UL_DISABLED],
    };
    const engineNoTwin = createConstraintEngine(manifestNoTwin);

    const state = engineNoTwin.optionState(
      "physics.mechanics.formulation",
      "updated_lagrangian",
      {},
      "elastic"
    );
    expect(state.kind).toBe("disabled");
    if (state.kind !== "disabled") throw new Error("unreachable");
    expect(state.reason).toBe(EXPOSURE_UL_DISABLED.note);
    expect(state.ruleId).toBe(
      `exposure:${EXPOSURE_UL_DISABLED.path}=${EXPOSURE_UL_DISABLED.value}`
    );
  });

  it("degrades safely: null manifest and unknown options both report enabled", () => {
    const empty = createConstraintEngine(null);
    expect(empty.optionState("physics.mechanics.formulation", "updated_lagrangian", {}, null).kind).toBe(
      "enabled"
    );

    expect(engine.optionState("mesh.element_type", "hex8", {}, "elastic").kind).toBe("enabled");
    const singleForm: FormState = {
      physics: {
        damage: { solver_approach: "explicit", pf_type: "coupled", pf_viscosity_asb: 3.0 },
      },
    };
    expect(engine.optionState("physics.damage.pf_type", "single", singleForm, "pff").kind).toBe(
      "enabled"
    );
  });

});

describe("patch", () => {
  it("builds a visible {path, from, to, ruleId, reason} patch from a disabled option's suggested_patch", () => {
    const form: FormState = {
      physics: { mechanics: { formulation: "updated_lagrangian" } },
    };
    const patch = patchForDisabledOption(DISABLED_UL, form);

    expect(patch).toHaveLength(1);
    const [entry] = patch;
    expect(entry.path).toBe("physics.mechanics.formulation");
    expect(entry.from).toBe("updated_lagrangian"); // current value read from the form
    expect(entry.to).toBe("total_lagrangian"); // the manifest's suggested value
    expect(entry.ruleId).toBe(DISABLED_UL.source);
    expect(entry.reason).toBe(DISABLED_UL.reason);
    expect(formatPatchEntry(entry)).toContain("not planned yet");
  });

  it("applyPatch returns a NEW form with the value written; the original is untouched", () => {
    const form: FormState = {
      physics: { mechanics: { formulation: "updated_lagrangian" } },
    };
    const patch = patchForDisabledOption(DISABLED_UL, form);
    const next = applyPatch(form, patch);

    expect(next).not.toBe(form);
    const mech = (next.physics as Record<string, unknown>)["mechanics"] as Record<string, unknown>;
    expect(mech["formulation"]).toBe("total_lagrangian");
    const origMech = (form.physics as Record<string, unknown>)["mechanics"] as Record<
      string,
      unknown
    >;
    expect(origMech["formulation"]).toBe("updated_lagrangian");
  });

  it("carries a boolean suggested_patch value (include_dsource_dt: false) as a real boolean", () => {
    // A non-string suggested_patch value lands as that value, not a string.
    const patch = buildPatch(
      RULE_MCV_REJECTED.suggested_patch!,
      { ruleId: RULE_MCV_REJECTED.id, reason: RULE_MCV_REJECTED.message },
      {}
    );
    expect(patch).toHaveLength(1);
    expect(patch[0].from).toBeUndefined(); // not set in an empty form
    expect(patch[0].to).toBe(false);

    const next = applyPatch({}, patch);
    const thermal = ((next.solver as Record<string, unknown>)["thermal"] ??
      {}) as Record<string, unknown>;
    expect(thermal["include_dsource_dt"]).toBe(false);
  });

  it("throws loudly on a predicate suggested_patch value (malformed manifest)", () => {
    expect(() =>
      buildPatch(
        { "physics.damage.pf_viscosity": { gt: 0 } },
        { ruleId: "bogus", reason: "bad" },
        {}
      )
    ).toThrow(/concrete scalar/);
  });
});

describe("writeDottedPath array indexing", () => {
  it("indexes an existing array without clobbering the row's sibling fields", () => {
    const state: Record<string, unknown> = {
      boundary_conditions: {
        dirichlet: [{ components: [], field: null, region: null, value: null }],
      },
    };
    writeDottedPath(state, "boundary_conditions.dirichlet.0.region", "fixed_end");
    const bc = state.boundary_conditions as Record<string, unknown>;
    expect(Array.isArray(bc.dirichlet)).toBe(true);
    expect((bc.dirichlet as unknown[])[0]).toEqual({
      components: [],
      field: null,
      region: "fixed_end",
      value: null,
    });
  });

  it("creates an array (not an object keyed '0') when the next segment is numeric", () => {
    const state: Record<string, unknown> = {};
    writeDottedPath(state, "boundary_conditions.loads.0.region", "loaded_end");
    const bc = state.boundary_conditions as Record<string, unknown>;
    expect(bc.loads).toEqual([{ region: "loaded_end" }]);
  });

  it("writes a second row without disturbing the first", () => {
    const state: Record<string, unknown> = {
      boundary_conditions: { dirichlet: [{ region: "a" }] },
    };
    writeDottedPath(state, "boundary_conditions.dirichlet.1.region", "b");
    const bc = state.boundary_conditions as Record<string, unknown>;
    expect(bc.dirichlet).toEqual([{ region: "a" }, { region: "b" }]);
  });

  it("still writes plain object paths unchanged", () => {
    const state: Record<string, unknown> = {};
    writeDottedPath(state, "physics.mechanics.analysis_type", "quasi_static");
    const physics = state.physics as Record<string, unknown>;
    const mechanics = physics.mechanics as Record<string, unknown>;
    expect(mechanics.analysis_type).toBe("quasi_static");
  });
});
