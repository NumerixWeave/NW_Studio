# Known limitations

Studio is research software for trusted, local, first-party NumerixWeave
environments.

- Remote capability servers and multi-user deployment are unsupported.
- Arbitrary or malicious third-party providers are not sandboxed.
- The local service uses an inexpensive loopback token; it is not a remote
  authentication system.
- Source installation is the supported distribution model. Signed installers,
  automatic updates, release channels, and hosted telemetry are out of scope.
- YAML is rendered canonically; comments and original formatting are not
  preserved.
- Tested platforms for 0.1.0: macOS on Apple silicon (arm64; `.app` and `.dmg`
  bundles) and Linux on arm64 (Ubuntu 24.04; AppImage bundle). The test suites
  also run on Linux x86_64 in CI, where no bundle is built.
- **Windows is not tested.** No Windows build, bundle or test run has been
  made for this release; the `msi` bundle target is configured but unverified.
- macOS is the primary development platform.
- Compatibility is protocol-major only. Historical compatibility modes and an
  old-GUI rollback path are intentionally absent.
- GPU behavior and large research cases require their normal app-specific
  validation; Studio's own tests use small in-tree CPU fixtures.
