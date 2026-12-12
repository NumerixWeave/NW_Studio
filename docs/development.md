# Development

NumerixWeave Studio is an independent desktop client. Runtime integration with
NumerixWeave is **only** through an installed capability service process.
Studio must not import, `PYTHONPATH`, or otherwise read NumerixWeave
application source.

## Prerequisites

- Rust >= 1.88 (2021 edition)
- Node.js >= 22.13 (required by pnpm 11)
- pnpm 11.0.9, pinned by `packageManager` in `package.json`
  (`corepack enable` selects it automatically)
- A NumerixWeave **workspace Python** that already has `nw-capabilities[server]`
  and at least one capability provider installed (`uv sync --all-packages --extra server`
  in that workspace; `--extra server` selects the `server` extra of `nw-capabilities`)

`uv` is used by the selected NumerixWeave environment. It is not required to
typecheck or unit-test this repository.

## Client commands

From this repository root:

```bash
pnpm install
pnpm generate:api
pnpm gate:provider-onboarding
pnpm ci:studio
export NUMERIXWEAVE_OPENAPI="$(cd ../NumerixWeave && pwd)/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json"
pnpm ci:research
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --manifest-path src-tauri/Cargo.toml
```

`pnpm generate:api` writes `src/platform/api.generated.ts` from the pinned
`protocol/openapi-v1.json`. Do not hand-edit the generated file. CI regenerates
it and fails on a diff. `pnpm ci:studio` is checkout-independent and protects
the ordinary frontend job. `pnpm ci:research` additionally byte-compares the
protocol with the explicit `NUMERIXWEAVE_OPENAPI` authority. Both commands fail
if generated types contain
`tifem` / `tifft` / `tipf` / `SimConfig`. `pnpm check:source-imports` rejects a
sibling `file:../NumerixWeave` dependency and NumerixWeave `apps/*/src` reads.

The separate `Public NumerixWeave protocol compatibility` CI job is dormant
while the repository variable `NUMERIXWEAVE_PUBLIC_RELEASE_REF` is unset. Set it
to an immutable `public-beta-*` release tag once a NumerixWeave release that
carries the capability service is published in the public
`NumerixWeave/NumerixWeave` repository; do not set it while that repository is
still private, even if the tag exists. The job then compares Studio's protocol
copy with that release without giving Studio credentials for the private
development repository.

`pnpm tauri dev` opens a packaged window and is optional. It needs a display.

### Opt-in packaged-workspace test

`cargo test` skips
`real_packaged_probe_reports_three_providers_and_idle_restart_is_clean`
(`src-tauri/tests/capability_service_spawn.rs`) unless
`NUMERIXWEAVE_PACKAGED_WORKSPACE` names a NumerixWeave checkout. With it set,
the test launches the real capability service from that workspace's
`.venv/bin/python` (the same `python -m nw_capabilities` probe and launch the
app uses), checks that the service reports the `tifem`, `tifft` and `tipf`
providers and answers an authenticated health check, shuts it down, then does
the same launch again to prove an idle restart is clean and the port is
released.

Prerequisites: the workspace has a synchronized `.venv`
(`uv sync --all-packages --extra server` in NumerixWeave, so
`nw-capabilities[server]` and all three providers are installed). The test
fails, rather than skips, when the variable is set but `.venv/bin/python` is
missing.

```bash
NUMERIXWEAVE_PACKAGED_WORKSPACE="$(cd ../NumerixWeave && pwd)" \
  cargo test --manifest-path src-tauri/Cargo.toml --test capability_service_spawn \
  real_packaged_probe
```

## Select a NumerixWeave workspace Python

1. Install NumerixWeave in its own clone (`uv sync --all-packages --extra server`;
   without the extra the capability service cannot start).
2. Launch Studio and choose the NumerixWeave checkout folder when prompted.
3. Studio probes and then spawns the **installed** module:

   ```bash
   python -m nw_capabilities serve --port 0 --token <token>
   ```

Do **not** add a sibling-source import of `libs/nw-capabilities`, `apps/tifem`,
or any other NumerixWeave tree. The service must come from the selected
environment's site-packages.

There is one launch path and one protocol authority. Studio does not carry a
legacy backend selector or TiFEM-specific compatibility routes.

## What this repository must not contain

- a Python FastAPI / `nw_capabilities` server implementation
- simulation-provider implementation
- a git submodule of NumerixWeave
- a copied `apps/*/capabilities` tree
- `file:../NumerixWeave` or other unpinned sibling checkout dependencies

The primary frontend CI job checks out **only** this repository. The
separate, dormant compatibility job reads only an immutable public
`NumerixWeave/NumerixWeave` release tag.

## Tests and fixtures

`tests/scenarios/` reads in-tree fixtures under `tests/fixtures/`. No test reads
a sibling NumerixWeave checkout. For the complete first-run guide and failure
messages, see [`setup.md`](setup.md).
