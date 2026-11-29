import { describe, expect, it } from "vitest";
import {
  applyProtocolError,
  applyRunEvent,
  decodeRunEvent,
  gateRun,
  idleRunSnapshot,
  viewStateOf,
} from "../../src/platform/run_store.ts";
import { capability, runEvent } from "./helpers.ts";

describe("run gating", () => {
  it("requires evaluation and simulation.run.local or run.execute", () => {
    expect(gateRun({ evaluation: { valid: true }, capabilities: [] }).ok).toBe(false);
    expect(gateRun({ evaluation: null, capabilities: [capability("run.execute")] }).ok).toBe(false);
    expect(
      gateRun({ evaluation: { valid: false }, capabilities: [capability("run.execute")] }).ok
    ).toBe(false);
    expect(
      gateRun({
        evaluation: { valid: true },
        capabilities: [capability("run.execute")],
      })
    ).toMatchObject({ ok: true, capabilityId: "run.execute" });
    expect(
      gateRun({
        evaluation: { valid: true },
        capabilities: [capability("simulation.run.local")],
      })
    ).toMatchObject({ ok: true, capabilityId: "simulation.run.local" });
    expect(
      gateRun({
        evaluation: { valid: true },
        capabilities: [capability("simulation.run.local", false, "no local runner")],
      })
    ).toMatchObject({
      ok: false,
      code: "capability-unavailable",
      message: "no local runner",
    });
  });
});

describe("structured event reduction", () => {
  it("does not infer failure from log text", () => {
    let state = idleRunSnapshot();
    state = applyRunEvent(state, runEvent({ kind: "started", sequence: 0 }));
    state = applyRunEvent(
      state,
      runEvent({
        kind: "log",
        sequence: 1,
        log: { stream: "stderr", text: "error: solver failed exit 1" },
      })
    );
    expect(state.phase).toBe("running");
    expect(state.logs[0]?.text).toContain("error: solver failed");
    expect(viewStateOf(state.phase)).toBe("running");
  });

  it("keeps an unknown compatible-minor kind without changing lifecycle", () => {
    let state = idleRunSnapshot();
    state = applyRunEvent(state, runEvent({ kind: "started", sequence: 0 }));
    state = applyRunEvent(
      state,
      runEvent({
        kind: "heartbeat",
        sequence: 1,
        version: { major: 1, minor: 1, patch: 0 },
        details: { note: "newer service" },
      })
    );
    expect(state.phase).toBe("running");
    expect(state.console.at(-1)).toMatchObject({ kind: "heartbeat", tone: "unknown" });
  });

  it("fails visibly on malformed or incompatible versions without dropping prior events", () => {
    let state = idleRunSnapshot();
    state = applyRunEvent(state, runEvent({ kind: "started", sequence: 0 }));
    const malformed = decodeRunEvent("not-json");
    expect(malformed.ok).toBe(false);
    const incompatible = decodeRunEvent(
      JSON.stringify(runEvent({ version: { major: 2, minor: 0, patch: 0 } }))
    );
    expect(incompatible.ok).toBe(false);
    if (!incompatible.ok) expect(incompatible.code).toBe("incompatible-version");
    const next = applyProtocolError(state, "run event version 2.0.0 is incompatible");
    expect(next.phase).toBe("protocol_error");
    expect(next.events).toHaveLength(1);
    expect(next.events[0]?.kind).toBe("started");
  });
});
