import { beforeEach, describe, expect, it } from "vitest";
import {
  describeTelemetryTarget,
  diffTelemetrySnapshots,
  isSidecarApiRequest,
  sanitizeTelemetryValue,
} from "../src/telemetry.ts";

describe("GUI telemetry primitives", () => {
  beforeEach(() => {
    document.body.replaceChildren();
  });

  it("describes number inputs with their field path, raw value, and parsed number", () => {
    const input = document.createElement("input");
    input.type = "number";
    input.setAttribute("data-knob-input", "solver.time.dt");
    input.value = "0.025";
    document.body.appendChild(input);

    expect(describeTelemetryTarget(input)).toMatchObject({
      tag: "input",
      fieldPath: "solver.time.dt",
      value: { raw: "0.025", number: 0.025 },
    });
  });

  it("redacts sensitive control values and nested state values", () => {
    const input = document.createElement("input");
    input.name = "api_token";
    input.value = "do-not-log-this";
    document.body.appendChild(input);

    expect(describeTelemetryTarget(input)?.value).toBe("[REDACTED]");
    expect(sanitizeTelemetryValue({ auth: { token: "do-not-log-this" } })).toEqual({
      auth: { token: "[REDACTED]" },
    });
  });

  it("reports additions, changes, and deletions as explicit JSON-pointer diffs", () => {
    expect(
      diffTelemetrySnapshots(
        { formState: { dt: 0.1, deleted: true }, step: "solver" },
        { formState: { dt: 0.05, added: "yes" }, step: "solver" }
      )
    ).toEqual([
      { path: "/formState/dt", kind: "changed", before: 0.1, after: 0.05 },
      { path: "/formState/deleted", kind: "removed", before: true },
      { path: "/formState/added", kind: "added", after: "yes" },
    ]);
  });

  it("captures sidecar API traffic but excludes the telemetry sink's Tauri IPC request", () => {
    expect(isSidecarApiRequest("http://127.0.0.1:43123/api/validate")).toBe(true);
    expect(isSidecarApiRequest("http://ipc.localhost/record_gui_telemetry")).toBe(false);
    expect(isSidecarApiRequest("http://ipc.localhost/plugin%3Aevent%7Clisten")).toBe(false);
  });
});
