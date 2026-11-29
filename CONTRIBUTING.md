# Contributing

## Local setup

```bash
pnpm install --frozen-lockfile
pnpm ci:studio
cargo test --manifest-path src-tauri/Cargo.toml
```

`pnpm ci:studio` checks the generated protocol client, typechecks, runs the
source-import scan and the Vitest suite, and builds the frontend. It needs no
NumerixWeave checkout. On Linux, `cargo test` needs the Tauri system libraries
listed in `.github/workflows/ci.yml`.

With a NumerixWeave checkout next to this one, also run the cross-repository
protocol check:

```bash
export NUMERIXWEAVE_OPENAPI="$(cd ../NumerixWeave && pwd)/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json"
pnpm ci:research
```

## Design constraints

- Studio reaches NumerixWeave only through the installed capability service.
  Do not import, vendor, or read NumerixWeave source, and do not add a
  submodule or a `file:../NumerixWeave` dependency
  (`pnpm check:source-imports` enforces this).
- `protocol/openapi-v1.json` is a byte-identical copy of the NumerixWeave
  protocol. Do not edit it or `src/platform/api.generated.ts` by hand;
  regenerate with `pnpm generate:api`.
- Generic Studio code must not branch on a provider id. Provider-specific
  behavior comes from provider metadata and schemas.
- Every bug fix comes with a focused regression test.

See [`docs/development.md`](docs/development.md) for the full rules.

## Pull requests

Open pull requests against `dev`. CI runs the frontend and Rust jobs of
`.github/workflows/ci.yml`; both must pass.
