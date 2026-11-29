/**
 * Recognition helpers. `is_ambiguous` (margin < 0.15) is computed here because
 * the OpenAPI schema does not serialize it. Association is content-based: Studio
 * never reads an `app:` key out of YAML to decide the provider.
 */

import type { RecognitionCandidate, RecognitionResult } from "./api.generated.ts";

/** Default minimum score gap below which the user must choose (protocol). */
export const DEFAULT_AMBIGUITY_THRESHOLD = 0.15;

export function rankedCandidates(result: RecognitionResult): RecognitionCandidate[] {
  const candidates = Array.isArray(result.candidates) ? [...result.candidates] : [];
  return candidates.sort((a, b) => b.score - a.score);
}

export function bestCandidate(result: RecognitionResult): RecognitionCandidate | null {
  return rankedCandidates(result)[0] ?? null;
}

/** Score gap between the top two candidates. `1` when only one claims it; `0` when none. */
export function recognitionMargin(result: RecognitionResult): number {
  const ranked = rankedCandidates(result);
  if (ranked.length === 0) return 0;
  if (ranked.length === 1) return 1;
  return ranked[0].score - ranked[1].score;
}

export function isRecognized(result: RecognitionResult): boolean {
  return rankedCandidates(result).length > 0;
}

/**
 * True when the client must ask the user rather than pick the top score.
 * Zero candidates is unrecognized, not ambiguous — and must not open as a
 * hardcoded application.
 */
export function isAmbiguous(result: RecognitionResult): boolean {
  const ranked = rankedCandidates(result);
  const threshold =
    typeof result.ambiguity_threshold === "number"
      ? result.ambiguity_threshold
      : DEFAULT_AMBIGUITY_THRESHOLD;
  return ranked.length > 1 && recognitionMargin(result) < threshold;
}
