import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { FormSpec } from "../../src/types.ts";

const HERE = dirname(fileURLToPath(import.meta.url));

export function loadMockAuthoringProfile(): Record<string, unknown> {
  return JSON.parse(
    readFileSync(resolve(HERE, "fixtures/authoring_profile.json"), "utf8")
  ) as Record<string, unknown>;
}

export function loadMockManifest(): Record<string, unknown> {
  return JSON.parse(readFileSync(resolve(HERE, "fixtures/manifest.json"), "utf8")) as Record<
    string,
    unknown
  >;
}

export function cloneJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export function tinySpec(): FormSpec {
  return {
    model: "Case",
    reveals: [],
    fields: [
      { name: "mode", type: "string", constraints: {} },
      { name: "mesh", type: "object", constraints: {}, fields: [{ name: "path", type: "string", constraints: {} }] },
    ],
  };
}

export function firstView(profile: Record<string, unknown>): Record<string, unknown> {
  const views = profile["views"] as Record<string, unknown>[];
  return views[0] as Record<string, unknown>;
}

export function firstPages(profile: Record<string, unknown>): Record<string, unknown>[] {
  return firstView(profile)["pages"] as Record<string, unknown>[];
}
