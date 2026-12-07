# Changelog

All notable changes to NumerixWeave Studio are listed here. Studio's version is
independent of the NumerixWeave packages; compatibility is decided by the
capability protocol major version only.

## Release checklist

Every release, in this order:

1. Bump `version` in `package.json`, `src-tauri/Cargo.toml` (then
   `cargo update -p numerixweave-studio --manifest-path src-tauri/Cargo.toml`
   so `Cargo.lock` follows) and `src-tauri/tauri.conf.json`.
2. Bump `version` and `date-released` in `CITATION.cff`.
3. If NumerixWeave changed the capability protocol, copy its
   `libs/nw-capabilities/src/nw_capabilities/openapi-v1.json` to
   `protocol/openapi-v1.json` and run `pnpm generate:api`.
4. Add the entry below.
5. `pnpm install --frozen-lockfile`, `pnpm gate:provider-onboarding`,
   `pnpm ci:studio`,
   `cargo test --manifest-path src-tauri/Cargo.toml`.

## 0.1.0 - public beta

First public release.

### Added

- Tauri 2 desktop shell (Rust) that verifies a selected NumerixWeave workspace
  Python, launches the installed capability service with
  `python -m nw_capabilities serve` on an ephemeral loopback port with a
  per-launch token, waits for its ready handshake, and stops it on exit.
- TypeScript client generated from the pinned capability protocol
  (`protocol/openapi-v1.json`, OpenAPI 3) with `openapi-typescript`;
  `pnpm check:api` fails when the committed client drifts from the protocol.
- Provider discovery from the service: the TiFEM, TiFFT and TiPF providers of
  NumerixWeave appear with their templates and schemas; a provider that fails
  to import is reported on its own while the others stay usable.
- Configuration authoring: provider-guided workflow pages with built-in
  widgets, the complete schema editor as the fallback, provider evaluation
  diagnostics, and a canonical YAML preview. Documents open from and save to
  user-chosen YAML files.
- Runs: start and cancel a run of the saved document, with stdout, stderr,
  exit status and provider-reported artifacts in the run record.
- Absolute file-system paths are redacted from telemetry and snapshots.
- Protocol-major compatibility check that stops before any document change
  and names the expected and observed versions.
- `pnpm check:protocol-sync` and `pnpm ci:research` to byte-compare the
  protocol copy with an explicit NumerixWeave OpenAPI file.
- `scripts/build_all.sh` to build unsigned bundles for the host platform.

### Known limitations

See `docs/known-limitations.md`: local, trusted, first-party use only; no
signed installers or automatic updates; YAML comments are not preserved;
tested on macOS (Apple silicon) and Linux (arm64 bundle, x86_64 test suites);
**not tested on Windows**.
