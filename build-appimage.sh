#!/usr/bin/env bash
# Build a Linux AppImage into ./dist via cargo-packager.
# After first run, file-manager integration: sgg install-shell
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=packaging/common.sh
source "$ROOT/packaging/common.sh"

require_host linux

# cargo-packager caches AppRun-* as 0744/0764. Recent appimagetool refuses
# that mode (others cannot execute → "Permission denied" at runtime) and
# aborts with no AppImage. Seed/fix the cache to 0755 before packaging.
ensure_appimage_apprun() {
  local tools="${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage"
  mkdir -p "$tools"
  local arch
  case "$(uname -m)" in
    x86_64|amd64) arch=x86_64 ;;
    aarch64|arm64) arch=aarch64 ;;
    *) arch=x86_64 ;;
  esac
  local apprun="$tools/AppRun-$arch"
  if [[ ! -f "$apprun" ]]; then
    echo "==> fetching AppRun-$arch into cargo-packager cache"
    curl -fsSL -o "$apprun" \
      "https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-${arch}"
  fi
  chmod 0755 "$apprun"
  # Any previously downloaded AppRun* must be world-executable too.
  find "$tools" -maxdepth 1 -type f -name 'AppRun*' -exec chmod 0755 {} +
  echo "==> AppRun permissions: $(stat -c '%a %n' "$apprun" 2>/dev/null || stat -f '%Lp %N' "$apprun")"
}

ensure_appimage_apprun
run_packager appimage

echo "==> AppImage(s) in $DIST"
ls -lh "$DIST"/*.AppImage 2>/dev/null || ls -lh "$DIST"
echo "note: run 'sgg install-shell' once for Nautilus / file-manager actions."
