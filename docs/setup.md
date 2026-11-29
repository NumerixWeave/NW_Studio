# Source setup and first run

NumerixWeave Studio is an independent local client. NumerixWeave owns the
capability service and the TiFEM, TiFFT, and TiPF providers.

## Install from source

```bash
git clone https://github.com/NumerixWeave/NumerixWeave.git
cd NumerixWeave
uv sync --all-packages --extra server
uv run python -m nw_capabilities probe --json

cd ..
git clone https://github.com/NumerixWeave/NW_Studio.git
cd NW_Studio
pnpm install
export NUMERIXWEAVE_OPENAPI="$(cd ../NumerixWeave && pwd)/libs/nw-capabilities/src/nw_capabilities/openapi-v1.json"
pnpm ci:research
cargo test --manifest-path src-tauri/Cargo.toml
pnpm tauri dev
```

`NUMERIXWEAVE_OPENAPI` is the explicit cross-repository protocol authority.
`pnpm ci:research` fails closed when it is absent and checks both the generated
client and byte-for-byte protocol synchronization before tests and the build.

Choose the NumerixWeave checkout or its `.venv` in Studio. The Rust shell
verifies that Python and launches `python -m nw_capabilities serve` with an
ephemeral loopback port and token. Until the service reports ready, the window
shows the workspace setup prompts instead of the editor.

Compatibility is intentionally simple: Studio and the service must have the
same protocol major. A mismatch stops before document mutation and names the
expected and observed versions. Unknown additive fields in the same major may
be ignored.

## Create or open a configuration

1. Select TiFEM, TiFFT, or TiPF.
2. Create from a provider template, or press **Open YAML** to load a file.
3. Use provider-guided pages or the complete schema editor. Known widgets are
   conveniences; provider evaluation remains authoritative.
4. Resolve diagnostics and inspect the canonical YAML.
5. Save to a chosen path, then start or cancel the run from the Run inspector.

Saved documents use the selected path. Run records show stdout, stderr, status,
and provider-reported artifacts. Outputs stay under the selected run/output
directory.

## Troubleshooting

- **Python unavailable:** reselect the NumerixWeave checkout containing
  `.venv`, or its Python executable.
- **Provider missing:** in NumerixWeave run `uv sync --all-packages --extra
  server`, then confirm `probe --json` lists all three apps.
- **Provider import failure:** the failed provider is isolated in discovery;
  reinstall that member and use its diagnostic without changing other apps.
- **Protocol mismatch:** update one checkout so both use the same protocol
  major. There is no legacy compatibility mode.
- **Run failure:** inspect the run's stdout/stderr and reproduce the saved YAML
  using the provider's source command when deeper debugging is needed.

macOS is the primary development platform; Linux arm64 is also tested and
Windows is not tested. See
[`known-limitations.md`](known-limitations.md) for the deliberately narrow
research-code support boundary.
