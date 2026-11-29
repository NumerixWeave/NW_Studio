#!/usr/bin/env bash
# Build Studio for the host platform and copy its bundles to bundles/<platform>/.
# Usage: bash scripts/build_all.sh [--clean]   (--clean removes target/ and dist/)
# Bundles go to bundles/, not dist/: dist/ is Vite's frontendDist and is emptied
# by every `pnpm tauri build`. Binaries are unsigned.

set -euo pipefail

CLEAN=0
for arg in "$@"; do
  case "${arg}" in
    --clean) CLEAN=1 ;;
    *) echo "Unknown option: ${arg}"; echo "Usage: $0 [--clean]"; exit 1 ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUI_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
BUNDLE_ROOT="${GUI_DIR}/src-tauri/target/release/bundle"

OS="$(uname -s)"
case "${OS}" in
  Darwin)  PLATFORM="macos" ;;
  Linux)   PLATFORM="linux" ;;
  MINGW*|MSYS*|CYGWIN*|Windows_NT) PLATFORM="windows" ;;
  *)       echo "Unsupported platform: ${OS}"; exit 1 ;;
esac

DEST="${GUI_DIR}/bundles/${PLATFORM}"
mkdir -p "${DEST}"

echo "==> Platform: ${PLATFORM}"
echo "==> Building NumerixWeave Studio (this takes several minutes on first run)..."
cd "${GUI_DIR}"
pnpm tauri build

echo "==> Copying bundles to ${DEST}/"

# Copy the host's bundles; a missing glob is skipped.
copy_if_exists() {
  local src="$1"
  local label="$2"
  if compgen -G "${src}" > /dev/null 2>&1; then
    cp -r ${src} "${DEST}/"
    echo "    [ok] ${label}"
  else
    echo "    [skip] ${label} — not found at ${src}"
  fi
}

case "${PLATFORM}" in
  macos)
    copy_if_exists "${BUNDLE_ROOT}/macos/*.app"  ".app bundle"
    copy_if_exists "${BUNDLE_ROOT}/dmg/*.dmg"    ".dmg installer"
    ;;
  linux)
    copy_if_exists "${BUNDLE_ROOT}/appimage/*.AppImage" ".AppImage"
    ;;
  windows)
    copy_if_exists "${BUNDLE_ROOT}/msi/*.msi"    ".msi installer"
    ;;
esac

echo ""
echo "==> Done. Bundles are in ${DEST}/"
ls -lh "${DEST}/"

if [[ "${CLEAN}" -eq 1 ]]; then
  echo ""
  echo "==> --clean: removing build artifacts..."
  rm -rf "${GUI_DIR}/src-tauri/target"
  echo "    [ok] removed src-tauri/target/"
  rm -rf "${GUI_DIR}/dist"
  echo "    [ok] removed dist/"
  echo "==> Clean complete."
fi
