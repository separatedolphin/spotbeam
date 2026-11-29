#!/bin/sh
# Spotbeam single-command installer
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/separatedolphin/spotbeam/main/install.sh | sh
# Options (via `sh -s -- [options]`):
#   --version <tag>       Install a specific release tag (e.g. v0.2.0)
#   --install-dir <dir>   Binary install directory (default: ~/.local/bin)
#   --no-hotkeys          Install plugin without syncing desktop hotkeys
#   --no-plugin           Install only the spotbeam binary
#   --from-source         Build from source with cargo instead of downloading a release binary

set -eu

REPO="separatedolphin/spotbeam"
VERSION="${SPOTBEAM_VERSION:-}"
INSTALL_DIR="${SPOTBEAM_INSTALL_DIR:-$HOME/.local/bin}"
SYNC_HOTKEYS=1
INSTALL_PLUGIN=1
FROM_SOURCE="${SPOTBEAM_FROM_SOURCE:-0}"

if [ "${SPOTBEAM_NO_HOTKEYS:-0}" = "1" ]; then
  SYNC_HOTKEYS=0
fi
if [ "${SPOTBEAM_NO_PLUGIN:-0}" = "1" ]; then
  INSTALL_PLUGIN=0
fi

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version)
      VERSION="${2:-}"
      shift 2
      ;;
    --install-dir)
      INSTALL_DIR="${2:-}"
      shift 2
      ;;
    --no-hotkeys)
      SYNC_HOTKEYS=0
      shift
      ;;
    --no-plugin)
      INSTALL_PLUGIN=0
      shift
      ;;
    --from-source)
      FROM_SOURCE=1
      shift
      ;;
    -h|--help)
      sed -n '2,10p' "$0" 2>/dev/null || echo "Usage: curl -fsSL https://raw.githubusercontent.com/$REPO/main/install.sh | sh"
      exit 0
      ;;
    *)
      echo "spotbeam installer: unknown option: $1" >&2
      exit 1
      ;;
  esac
done

log() {
  printf '%s\n' "==> $*"
}

warn() {
  printf '%s\n' "warning: $*" >&2
}

die() {
  printf '%s\n' "error: $*" >&2
  exit 1
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1
}

fetch() {
  url="$1"
  out="$2"
  if need_cmd curl; then
    curl -fsSL "$url" -o "$out"
  elif need_cmd wget; then
    wget -qO "$out" "$url"
  else
    die "Neither curl nor wget is installed."
  fi
}

OS="$(uname -s)"
if [ "$OS" != "Linux" ]; then
  die "Spotbeam currently supports Linux (detected: $OS). Track macOS/Windows support at https://github.com/$REPO/issues/3"
fi

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64)
    TARGET="x86_64-unknown-linux-gnu"
    ;;
  aarch64|arm64)
    TARGET="aarch64-unknown-linux-gnu"
    ;;
  *)
    TARGET=""
    warn "No prebuilt release binary for architecture '$ARCH'; will try building from source."
    FROM_SOURCE=1
    ;;
esac

resolve_latest_version() {
  if need_cmd curl; then
    latest_url="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" 2>/dev/null || true)"
  elif need_cmd wget; then
    latest_url="$(wget --max-redirect=5 -S -O /dev/null "https://github.com/$REPO/releases/latest" 2>&1 | awk '/Location:/{loc=$2} END{gsub(/\r/, "", loc); print loc}')"
  else
    latest_url=""
  fi
  tag="$(printf '%s' "$latest_url" | sed -n 's#.*/releases/tag/\([^/?#]*\).*#\1#p')"
  printf '%s' "$tag"
}

install_from_source() {
  if ! need_cmd cargo; then
    die "Rust toolchain (cargo) is required to build from source. Install it from https://rustup.rs"
  fi
  log "Building and installing Spotbeam from source via cargo..."
  if [ -n "$VERSION" ]; then
    cargo install --git "https://github.com/$REPO.git" --tag "$VERSION" --locked --force
  else
    cargo install --git "https://github.com/$REPO.git" --locked --force
  fi
  BIN_PATH="$(command -v spotbeam || printf '%s' "$HOME/.cargo/bin/spotbeam")"
}

BIN_PATH=""

if [ "$FROM_SOURCE" = "1" ]; then
  install_from_source
else
  if [ -z "$VERSION" ]; then
    log "Resolving latest Spotbeam release..."
    VERSION="$(resolve_latest_version)"
  fi

  if [ -z "$VERSION" ]; then
    warn "Could not resolve a published GitHub Release yet; falling back to source build."
    install_from_source
  else
    ARCHIVE="spotbeam-${VERSION}-${TARGET}.tar.gz"
    BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
    TMPDIR="$(mktemp -d)"
    trap 'rm -rf "$TMPDIR"' EXIT INT TERM

    log "Downloading Spotbeam ${VERSION} (${TARGET})..."
    if fetch "${BASE_URL}/${ARCHIVE}" "${TMPDIR}/${ARCHIVE}"; then
      if fetch "${BASE_URL}/SHA256SUMS.txt" "${TMPDIR}/SHA256SUMS.txt" 2>/dev/null; then
        if need_cmd sha256sum; then
          expected="$(awk -v f="$ARCHIVE" '$2 == f || $2 == "*" f { print $1; exit }' "${TMPDIR}/SHA256SUMS.txt")"
          if [ -n "$expected" ]; then
            actual="$(sha256sum "${TMPDIR}/${ARCHIVE}" | awk '{ print $1 }')"
            if [ "$expected" != "$actual" ]; then
              die "SHA-256 checksum mismatch for ${ARCHIVE} (expected ${expected}, got ${actual})."
            fi
            log "Verified SHA-256 checksum."
          fi
        fi
      fi

      tar -xzf "${TMPDIR}/${ARCHIVE}" -C "$TMPDIR"
      EXTRACTED_BIN="$(find "$TMPDIR" -maxdepth 3 -type f -name spotbeam | head -n 1)"
      if [ -z "$EXTRACTED_BIN" ]; then
        die "Downloaded archive did not contain a spotbeam binary."
      fi

      mkdir -p "$INSTALL_DIR"
      chmod +x "$EXTRACTED_BIN"
      mv -f "$EXTRACTED_BIN" "${INSTALL_DIR}/spotbeam"
      BIN_PATH="${INSTALL_DIR}/spotbeam"
      log "Installed binary to ${BIN_PATH}"
    else
      warn "Prebuilt release asset ${ARCHIVE} was not available; falling back to cargo source install."
      install_from_source
    fi
  fi
fi

if [ "$INSTALL_PLUGIN" = "1" ]; then
  if [ "$SYNC_HOTKEYS" = "1" ]; then
    log "Installing Antigravity plugin bundle and syncing desktop hotkeys..."
    "$BIN_PATH" install-plugin --sync-hotkeys
  else
    log "Installing Antigravity plugin bundle..."
    "$BIN_PATH" install-plugin
  fi
fi

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    if [ "$BIN_PATH" = "${INSTALL_DIR}/spotbeam" ]; then
      warn "${INSTALL_DIR} is not in your PATH. Add this to your shell profile:"
      printf '  export PATH="%s:$PATH"\n' "$INSTALL_DIR"
    fi
    ;;
esac

printf '\n'
log "Spotbeam is ready!"
printf '%s\n' "  • Open Antigravity → Overview → Plugins → Spotbeam for the live chat-box indicator."
printf '%s\n' "  • Use Ctrl+Alt+S (Quick Capture), Ctrl+Alt+A (Point & Highlight), or /capture & /point in chat."
printf '%s\n' "  • Run 'spotbeam status' anytime to verify your setup."
