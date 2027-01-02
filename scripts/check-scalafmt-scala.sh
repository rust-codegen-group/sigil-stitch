#!/usr/bin/env bash
set -euo pipefail

SCALAFMT_VERSION="3.11.5"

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
      ARCHIVE="scalafmt-aarch64-apple-darwin.zip"
      SHA256="8ccd72f826dd33b5c7ab5e0e01944044d041aa8c3c49cbda3caac31930483d5d"
      ;;
    Darwin:x86_64)
      ARCHIVE="scalafmt-x86_64-apple-darwin.zip"
      SHA256="33d012e18f322ac9855496bb0f6c6528f5d880d8ba225e5031ec24fff6963394"
      ;;
    Linux:x86_64)
      ARCHIVE="scalafmt-x86_64-pc-linux.zip"
      SHA256="7b0e44cc193eeff06daa14b394dc0489d8eaa4537eb945522f7f267641ed8c2b"
      ;;
    Linux:aarch64|Linux:arm64)
      ARCHIVE="scalafmt-aarch64-pc-linux.zip"
      SHA256="691576a60e00f4bca150d251395196a382f0828697a9b1b4c9c44815eaea80bc"
      ;;
    *)
      echo "error: unsupported platform for scalafmt ${SCALAFMT_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

is_supported_scalafmt() {
  local bin="$1"
  [ -x "$bin" ] \
    && [ "$("$bin" --version 2>/dev/null || true)" = "scalafmt ${SCALAFMT_VERSION}" ]
}

if [ -n "${SIGIL_SCALAFMT_BIN:-}" ]; then
  if [ ! -x "$SIGIL_SCALAFMT_BIN" ]; then
    echo "error: SIGIL_SCALAFMT_BIN is not executable: $SIGIL_SCALAFMT_BIN" >&2
    exit 1
  fi
elif command -v scalafmt >/dev/null 2>&1 && is_supported_scalafmt "$(command -v scalafmt)"; then
  export SIGIL_SCALAFMT_BIN="$(command -v scalafmt)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/scalafmt-${SCALAFMT_VERSION}"
  BIN_PATH="${CACHE_DIR}/scalafmt"
  if ! is_supported_scalafmt "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download scalafmt ${SCALAFMT_VERSION}" >&2
      exit 1
    fi
    if ! command -v unzip >/dev/null 2>&1; then
      echo "error: unzip is required to extract scalafmt ${SCALAFMT_VERSION}" >&2
      exit 1
    fi
    select_archive
    URL="https://github.com/scalameta/scalafmt/releases/download/v${SCALAFMT_VERSION}/${ARCHIVE}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/${ARCHIVE}"
    verify_sha256 "${TMP_DIR}/${ARCHIVE}" "$SHA256"
    unzip -qo "${TMP_DIR}/${ARCHIVE}" -d "$TMP_DIR"
    chmod +x "${TMP_DIR}/scalafmt"
    mv "${TMP_DIR}/scalafmt" "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_SCALAFMT_BIN="$BIN_PATH"
fi

cargo test --test integration scala::scalafmt_compatibility -- --ignored --nocapture
