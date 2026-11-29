#!/bin/sh
# Portable Antigravity Marketplace launcher for Spotbeam.
# Locates an installed spotbeam binary or downloads and SHA-256-verifies the matching
# GitHub Release binary into $PLUGIN_DATA/bin/spotbeam on first run.
# IMPORTANT: All diagnostics MUST go to stderr so MCP JSON-RPC / hook stdout stays clean.

set -eu

REPO="separatedolphin/spotbeam"
PLUGIN_VERSION="0.2.0"
SUBCMD="${1:-}"

DATA_DIR="${PLUGIN_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/spotbeam-plugin}"
BIN_DIR="${DATA_DIR}/bin"
CACHED_BIN="${BIN_DIR}/spotbeam"
VERSION_FILE="${BIN_DIR}/.version"

log() {
  printf '%s\n' "[spotbeam-launcher] $*" >&2
}

find_existing_bin() {
  if [ -n "${SPOTBEAM_BIN:-}" ] && [ -x "${SPOTBEAM_BIN}" ]; then
    printf '%s' "${SPOTBEAM_BIN}"
    return 0
  fi
  if [ -x "${CACHED_BIN}" ]; then
    if [ "${SUBCMD}" = "hook" ] || [ "$(cat "${VERSION_FILE}" 2>/dev/null || true)" = "${PLUGIN_VERSION}" ]; then
      printf '%s' "${CACHED_BIN}"
      return 0
    fi
  fi
  if command -v spotbeam >/dev/null 2>&1; then
    command -v spotbeam
    return 0
  fi
  if [ -x "${HOME}/.local/bin/spotbeam" ]; then
    printf '%s' "${HOME}/.local/bin/spotbeam"
    return 0
  fi
  if [ -x "${HOME}/.cargo/bin/spotbeam" ]; then
    printf '%s' "${HOME}/.cargo/bin/spotbeam"
    return 0
  fi
  return 1
}

fetch() {
  url="$1"
  out="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$out"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$out" "$url"
  else
    log "Neither curl nor wget is installed; cannot bootstrap spotbeam binary."
    return 1
  fi
}

bootstrap_binary() {
  os="$(uname -s)"
  if [ "$os" != "Linux" ]; then
    log "Spotbeam currently supports Linux (detected: $os). Track macOS/Windows support at https://github.com/${REPO}/issues/3"
    return 1
  fi

  arch="$(uname -m)"
  case "$arch" in
    x86_64|amd64) target="x86_64-unknown-linux-gnu" ;;
    aarch64|arm64) target="aarch64-unknown-linux-gnu" ;;
    *)
      log "Unsupported Linux architecture: $arch"
      return 1
      ;;
  esac

  mkdir -p "${BIN_DIR}"
  lock_dir="${BIN_DIR}/.download.lock"

  # Wait briefly if another launcher instance is already downloading
  waited=0
  while ! mkdir "${lock_dir}" 2>/dev/null; do
    if [ -x "${CACHED_BIN}" ] && [ "$(cat "${VERSION_FILE}" 2>/dev/null || true)" = "${PLUGIN_VERSION}" ]; then
      printf '%s' "${CACHED_BIN}"
      return 0
    fi
    waited=$((waited + 1))
    if [ "$waited" -ge 30 ]; then
      rm -rf "${lock_dir}" 2>/dev/null || true
      break
    fi
    sleep 1
  done

  tmpdir="$(mktemp -d)"
  cleanup() {
    rm -rf "${tmpdir}" "${lock_dir}" 2>/dev/null || true
  }
  trap cleanup EXIT INT TERM

  # Re-check after acquiring lock
  if [ -x "${CACHED_BIN}" ] && [ "$(cat "${VERSION_FILE}" 2>/dev/null || true)" = "${PLUGIN_VERSION}" ]; then
    cleanup
    trap - EXIT INT TERM
    printf '%s' "${CACHED_BIN}"
    return 0
  fi

  tag="v${PLUGIN_VERSION}"
  archive="spotbeam-${tag}-${target}.tar.gz"
  base_url="https://github.com/${REPO}/releases/download/${tag}"

  log "Downloading Spotbeam ${tag} (${target}) into ${CACHED_BIN}..."
  if ! fetch "${base_url}/${archive}" "${tmpdir}/${archive}"; then
    log "Failed to download ${base_url}/${archive}."
    return 1
  fi

  if fetch "${base_url}/SHA256SUMS.txt" "${tmpdir}/SHA256SUMS.txt" 2>/dev/null; then
    if command -v sha256sum >/dev/null 2>&1; then
      expected="$(awk -v f="${archive}" '$2 == f || $2 == "*" f { print $1; exit }' "${tmpdir}/SHA256SUMS.txt")"
      if [ -n "${expected}" ]; then
        actual="$(sha256sum "${tmpdir}/${archive}" | awk '{ print $1 }')"
        if [ "${expected}" != "${actual}" ]; then
          log "SHA-256 checksum mismatch for ${archive} (expected ${expected}, got ${actual})."
          return 1
        fi
      fi
    fi
  fi

  tar -xzf "${tmpdir}/${archive}" -C "${tmpdir}"
  extracted="$(find "${tmpdir}" -maxdepth 3 -type f -name spotbeam | head -n 1)"
  if [ -z "${extracted}" ]; then
    log "Archive ${archive} did not contain a spotbeam binary."
    return 1
  fi

  chmod 0755 "${extracted}"
  mv -f "${extracted}" "${CACHED_BIN}.tmp.$$"
  mv -f "${CACHED_BIN}.tmp.$$" "${CACHED_BIN}"
  printf '%s\n' "${PLUGIN_VERSION}" > "${VERSION_FILE}"

  cleanup
  trap - EXIT INT TERM
  log "Spotbeam ${tag} ready."
  printf '%s' "${CACHED_BIN}"
}

if BIN="$(find_existing_bin)"; then
  exec "${BIN}" "$@"
fi

# Never block or time out a PreInvocation hook while initial binary download happens
if [ "${SUBCMD}" = "hook" ]; then
  printf '{}\n'
  exit 0
fi

if BIN="$(bootstrap_binary)"; then
  exec "${BIN}" "$@"
fi

exit 1
