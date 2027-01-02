#!/usr/bin/env bash
set -euo pipefail

MAGO_VERSION="1.74.1"

verify_sha256() {
  local file="$1"
  local expected="$2"
  local actual=""
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum -- "$file" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 -- "$file" | awk '{print $1}')"
  else
    echo "error: neither sha256sum nor shasum is available to verify $file" >&2
    exit 1
  fi
  if [ "$actual" != "$expected" ]; then
    echo "error: SHA-256 mismatch for $file" >&2
    echo "  expected: $expected" >&2
    echo "  actual:   $actual" >&2
    exit 1
  fi
}

select_archive() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}:${arch}" in
    Darwin:arm64|Darwin:aarch64)
      TARGET="aarch64-apple-darwin"
      SHA256="5e9b0210a32ddb4a88fe46b23a94747d3adc952f3aed942bade690786806b108"
      ;;
    Darwin:x86_64)
      TARGET="x86_64-apple-darwin"
      SHA256="31690b5cab248dea98bb0f75a55051a95ab64eaadb336d0ab1ed9e7247b2fa8e"
      ;;
    Linux:x86_64)
      TARGET="x86_64-unknown-linux-musl"
      SHA256="fe41f72c11d31455fac8784f0f26a89b9c0035467cfa72e3effdc0abaaecbb7b"
      ;;
    Linux:aarch64|Linux:arm64)
      TARGET="aarch64-unknown-linux-musl"
      SHA256="7800b9832b1c6a566e4091d7c2441eb9867bedadddaba2f6c8170c348c90a69f"
      ;;
    *)
      echo "error: unsupported platform for mago ${MAGO_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
  ARCHIVE="mago-${MAGO_VERSION}-${TARGET}.tar.gz"
  EXTRACTED_DIR="mago-${MAGO_VERSION}-${TARGET}"
}

is_supported_mago() {
  local bin="$1"
  local version_out
  [ -x "$bin" ] || return 1
  version_out="$("$bin" --version 2>/dev/null | tr -d '\r' | head -n 1 || true)"
  [ "$version_out" = "mago ${MAGO_VERSION}" ]
}

if [ -n "${SIGIL_MAGO_BIN:-}" ]; then
  if ! is_supported_mago "$SIGIL_MAGO_BIN"; then
    echo "error: SIGIL_MAGO_BIN is not an executable mago ${MAGO_VERSION} binary: $SIGIL_MAGO_BIN" >&2
    exit 1
  fi
elif command -v mago >/dev/null 2>&1 && is_supported_mago "$(command -v mago)"; then
  export SIGIL_MAGO_BIN="$(command -v mago)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/mago-${MAGO_VERSION}"
  BIN_PATH="${CACHE_DIR}/mago"
  if ! is_supported_mago "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download mago ${MAGO_VERSION}" >&2
      exit 1
    fi
    if ! command -v tar >/dev/null 2>&1; then
      echo "error: tar is required to extract mago ${MAGO_VERSION}" >&2
      exit 1
    fi
    select_archive
    URL="https://github.com/carthage-software/mago/releases/download/${MAGO_VERSION}/${ARCHIVE}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/${ARCHIVE}"
    verify_sha256 "${TMP_DIR}/${ARCHIVE}" "$SHA256"
    tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "$TMP_DIR"
    chmod +x "${TMP_DIR}/${EXTRACTED_DIR}/mago"
    mv "${TMP_DIR}/${EXTRACTED_DIR}/mago" "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_MAGO_BIN="$BIN_PATH"
fi

cargo test --test integration php::mago_compatibility -- --ignored --nocapture
