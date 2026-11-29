import { describe, expect, it } from "vitest";
import type { RecognitionCandidate, RecognitionResult } from "../../src/platform/api.generated.ts";
import {
  bestCandidate,
  isAmbiguous,
  isRecognized,
  recognitionMargin,
} from "../../src/platform/app_detection.ts";

function candidate(app: string, score: number): RecognitionCandidate {
  return {
    app_id: app,
    provider_id: `${app}-provider`,
    score,
    confidence: "high",
    reasons: ["test fixture"],
    schema_id: `${app}.schema`,
    schema_version: { major: 1, minor: 0, patch: 0 },
  };
}

describe("recognition ambiguity", () => {
  it("is not ambiguous when the margin is at least 0.15", () => {
    const result: RecognitionResult = {
      candidates: [candidate("mockapp", 0.9), candidate("other", 0.2)],
      ambiguity_threshold: 0.15,
    };
    expect(isAmbiguous(result)).toBe(false);
    expect(bestCandidate(result)?.app_id).toBe("mockapp");
    expect(recognitionMargin(result)).toBeCloseTo(0.7);
  });

  it("asks the user when the margin is below 0.15", () => {
    const result: RecognitionResult = {
      candidates: [candidate("mockapp", 0.55), candidate("other", 0.5)],
      ambiguity_threshold: 0.15,
    };
    expect(isAmbiguous(result)).toBe(true);
    expect(recognitionMargin(result)).toBeCloseTo(0.05);
  });

  it("does not treat zero candidates as a default application", () => {
    const result: RecognitionResult = { candidates: [], ambiguity_threshold: 0.15 };
    expect(isRecognized(result)).toBe(false);
    expect(isAmbiguous(result)).toBe(false);
    expect(bestCandidate(result)).toBeNull();
    expect(recognitionMargin(result)).toBe(0);
  });
});
