#!/usr/bin/env node
/** Byte-compare Studio's protocol copy with an explicit backend authority. */
import { readFileSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const STUDIO_PROTOCOL = resolve(ROOT, "protocol/openapi-v1.json");

function fail(message) {
  console.error(message);
  process.exit(1);
}

const rawArgs = process.argv.slice(2);
const args = rawArgs[0] === "--" ? rawArgs.slice(1) : rawArgs;
const environmentAuthority = process.env.NUMERIXWEAVE_OPENAPI;
let authorityInput;
if (args.length === 0 && environmentAuthority) {
  authorityInput = environmentAuthority;
} else if (args.length === 2 && args[0] === "--authoritative" && args[1]) {
  authorityInput = args[1];
} else {
  fail(
    "usage: check_protocol_sync.mjs --authoritative <NumerixWeave openapi-v1.json> " +
      "or set NUMERIXWEAVE_OPENAPI"
  );
}
if (!isAbsolute(authorityInput)) {
  fail("authoritative OpenAPI input must be an absolute path");
}

let authoritative;
try {
  authoritative = realpathSync(authorityInput);
} catch {
  fail(`authoritative OpenAPI input is unavailable: ${authorityInput}`);
}

if (authoritative === realpathSync(STUDIO_PROTOCOL)) {
  fail("authoritative OpenAPI input must not be Studio's protocol copy");
}

const studioBytes = readFileSync(STUDIO_PROTOCOL);
const authoritativeBytes = readFileSync(authoritative);
for (const [label, bytes] of [
  ["Studio", studioBytes],
  ["authoritative", authoritativeBytes],
]) {
  try {
    const parsed = JSON.parse(bytes.toString("utf8"));
    if (typeof parsed.openapi !== "string" || !parsed.openapi.startsWith("3.")) {
      fail(`${label} input is not an OpenAPI 3 document`);
    }
  } catch (error) {
    fail(`${label} input is not valid JSON: ${error.message}`);
  }
}

if (!studioBytes.equals(authoritativeBytes)) {
  fail("Studio protocol/openapi-v1.json differs byte-for-byte from the authoritative input");
}

console.log("Studio protocol matches the authoritative NumerixWeave OpenAPI artifact");
