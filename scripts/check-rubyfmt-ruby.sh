#!/usr/bin/env bash
set -euo pipefail

RUBYFMT_VERSION="0.14.1"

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
      ARCHIVE="rubyfmt-v${RUBYFMT_VERSION}-Darwin-arm64.tar.gz"
      SHA256="dcd4a504d78bcb9e18e0b07976790159bfb2d035162aaf3b6c2d2883da1dca38"
      ;;
    Linux:x86_64)
      ARCHIVE="rubyfmt-v${RUBYFMT_VERSION}-Linux-x86_64.tar.gz"
      SHA256="9590cc3b8b2ed37a250a5f7c22a542ce014f13954f613c93a72230de8a74fbbd"
      ;;
    Linux:aarch64|Linux:arm64)
      ARCHIVE="rubyfmt-v${RUBYFMT_VERSION}-Linux-aarch64.tar.gz"
      SHA256="fc429195d1315bb96b25beb6898bf2bec749e3f8d3c9b8dbb3be37c25752c3bd"
      ;;
    *)
      echo "error: unsupported platform for rubyfmt ${RUBYFMT_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

is_supported_rubyfmt() {
  local bin="$1"
  [ -x "$bin" ] \
    && [ "$("$bin" --version 2>/dev/null || true)" = "rubyfmt ${RUBYFMT_VERSION}" ] \
    && printf 'def work\n  1\nend\n' | "$bin" --fail-fast >/dev/null 2>&1
}

if [ -n "${SIGIL_RUBYFMT_BIN:-}" ]; then
  if ! is_supported_rubyfmt "$SIGIL_RUBYFMT_BIN"; then
    echo "error: SIGIL_RUBYFMT_BIN is not an executable rubyfmt ${RUBYFMT_VERSION} binary: $SIGIL_RUBYFMT_BIN" >&2
    exit 1
  fi
elif command -v rubyfmt >/dev/null 2>&1 && is_supported_rubyfmt "$(command -v rubyfmt)"; then
  export SIGIL_RUBYFMT_BIN="$(command -v rubyfmt)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/rubyfmt-${RUBYFMT_VERSION}"
  BIN_PATH="${CACHE_DIR}/rubyfmt"
  if ! is_supported_rubyfmt "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download rubyfmt ${RUBYFMT_VERSION}" >&2
      exit 1
    fi
    if ! command -v tar >/dev/null 2>&1; then
      echo "error: tar is required to extract rubyfmt ${RUBYFMT_VERSION}" >&2
      exit 1
    fi
    select_archive
    URL="https://github.com/fables-tales/rubyfmt/releases/download/v${RUBYFMT_VERSION}/${ARCHIVE}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/${ARCHIVE}"
    verify_sha256 "${TMP_DIR}/${ARCHIVE}" "$SHA256"
    tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "$TMP_DIR"
    EXTRACTED="$(find "$TMP_DIR" -type f -name rubyfmt | head -n 1)"
    if [ -z "$EXTRACTED" ]; then
      echo "error: rubyfmt binary not found inside ${ARCHIVE}" >&2
      exit 1
    fi
    chmod +x "$EXTRACTED"
    mv "$EXTRACTED" "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_RUBYFMT_BIN="$BIN_PATH"
fi

cargo test --test integration ruby::rubyfmt_compatibility -- --ignored --nocapture
