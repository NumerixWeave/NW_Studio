# NumerixWeave Studio

<img src="docs/assets/nw-studio.webp" alt="NumerixWeave Studio logo" width="200" align="right">

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25120483.svg)](https://doi.org/10.5281/zenodo.25120483)

Tauri 2 + Vite + TypeScript desktop client for
[NumerixWeave](https://github.com/NumerixWeave/NumerixWeave).

Studio talks HTTP to an **installed** NumerixWeave capability service
(`nw-capabilities`) from a selected workspace Python. It does not own
simulation providers, a Python capability server, or NumerixWeave application
source, and it cannot run simulations without that service.

The client is independently versioned and built. NumerixWeave remains the sole
owner of simulation implementations and provider behavior.

Status: public beta (0.1.0). Studio is research software for trusted, local,
first-party use; see [`docs/known-limitations.md`](docs/known-limitations.md).

## Prerequisites

- [Rust](https://rustup.rs/) >= 1.88 (2021 edition)
- [Node.js](https://nodejs.org/) >= 22.13 (required by pnpm 11)
- [pnpm](https://pnpm.io/) 11.0.9, pinned by `packageManager` in `package.json`
- A Python 3.12 environment with `nw-capabilities[server]` and the capability
  providers: from PyPI (below), or a NumerixWeave checkout after
  `uv sync --all-packages --extra server` (`--extra server` selects the `server`
  extra of `nw-capabilities`, since the workspace root has none of its own)
- On Linux, the Tauri system libraries (WebKitGTK 4.1, GTK 3, and the others
  listed in `.github/workflows/ci.yml`)

## Install NumerixWeave from PyPI

Studio needs a Python 3.12 environment with the capability service and the
providers. The simplest is a standalone environment from PyPI (macOS arm64,
Linux x86_64 or aarch64):

```bash
python3.12 -m venv ~/nw-env
~/nw-env/bin/pip install "numerixweave-engine[all]" "nw-capabilities[server]"
~/nw-env/bin/python -m nw_capabilities probe --json   # "classification": "ready"
export NUMERIXWEAVE_VENV=~/nw-env
```

Then build and launch Studio from the same shell:

```bash
git clone https://github.com/NumerixWeave/NW_Studio.git
cd NW_Studio
pnpm install
pnpm tauri dev
```

To work on NumerixWeave itself, use a checkout instead (below).

## Install from a NumerixWeave checkout

```bash
git clone https://github.com/NumerixWeave/NumerixWeave.git
cd NumerixWeave
# --extra server installs the server extra of nw-capabilities (FastAPI, uvicorn);
# the workspace requires Python 3.12, which uv selects or downloads.
uv sync --all-packages --extra server
uv run python -m nw_capabilities probe --json

cd ..
git clone https://github.com/NumerixWeave/NW_Studio.git
cd NW_Studio
pnpm install
pnpm tauri dev
```

The capability service that Studio talks to is described on the
[NumerixWeave documentation site](https://numerixweave.github.io/NumerixWeave/capabilities/studio-setup/).
[`docs/setup.md`](docs/setup.md) covers the first run, choosing the workspace
Python, the compatibility rule, and troubleshooting.

## Development

```bash
pnpm install
pnpm generate:api
pnpm gate:provider-onboarding
pnpm ci:studio
cargo test --manifest-path src-tauri/Cargo.toml
cargo build --manifest-path src-tauri/Cargo.toml
```

Protocol types are generated from the pinned `protocol/openapi-v1.json`. Do not
edit `src/platform/api.generated.ts`. `pnpm check:api` regenerates to a temporary
file and requires a byte-for-byte match, so it is safe to run in a clean Studio
checkout.

For combined verification with an independent NumerixWeave checkout, pass the
backend artifact explicitly:

```bash
pnpm check:protocol-sync -- \
  --authoritative /path/to/NumerixWeave/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json
```

The argument is the complete input contract for local or CI orchestration: the
check makes no sibling-directory or ambient-working-directory assumption and
rejects missing, invalid, self-referential, or byte-different inputs.

When launched (`pnpm tauri dev`, which needs a display), the shell probes the
selected workspace Python and starts:

```bash
python -m nw_capabilities serve --port 0 --token <token>
```

Do not import NumerixWeave source. The two-repository workflow and the
development rules are in [`docs/development.md`](docs/development.md).

## Builds

There are no prebuilt installers. `bash scripts/build_all.sh` builds the
bundles for the host platform with `pnpm tauri build` and copies them to
`bundles/<platform>/`. The bundles are **unsigned** and not notarized, so
macOS Gatekeeper and Windows SmartScreen warn when they are opened.

Bundle builds were tested on macOS (Apple silicon) and on Linux arm64
(Ubuntu 24.04). **Windows is not tested**: no Windows build or test run has
been made.

## Identity

| Surface | Value |
|---|---|
| npm package | `numerixweave-studio` (private, not published to npm) |
| Cargo package / lib | `numerixweave-studio` / `numerixweave_studio_lib` |
| Tauri productName | `NumerixWeave Studio` |
| bundle identifier | `com.numerixweave.studio` |

## Contributing and citing

See [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`CITATION.cff`](CITATION.cff).
Changes are listed in [`CHANGELOG.md`](CHANGELOG.md).

## License

MIT. See [`LICENSE`](LICENSE).
