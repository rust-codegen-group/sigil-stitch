#!/usr/bin/env bash
set -euo pipefail

SHFMT_VERSION="3.15.0"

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

select_binary() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "${os}:${arch}" in
    Darwin:arm64|Darwin:aarch64)
      ASSET="shfmt_v${SHFMT_VERSION}_darwin_arm64"
      SHA256="f47c095e05b61181986ae2043ff5025b6b7232ac194a75f519ab3f8e364653a9"
      ;;
    Darwin:x86_64)
      ASSET="shfmt_v${SHFMT_VERSION}_darwin_amd64"
      SHA256="443074cbeda9421d3733e33f2600f918f92a0e3386dfd012379a7c933f06e89d"
      ;;
    Linux:x86_64)
      ASSET="shfmt_v${SHFMT_VERSION}_linux_amd64"
      SHA256="f2492d84c0608cccadabf7b1f94f0b669352f17c5d19ecac5f1418b6835f5e41"
      ;;
    Linux:aarch64|Linux:arm64)
      ASSET="shfmt_v${SHFMT_VERSION}_linux_arm64"
      SHA256="80d76b688845a088c186a33842ab92678de473535e8c4a52a8777d0c69bd435a"
      ;;
    *)
      echo "error: unsupported platform for shfmt v${SHFMT_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

is_supported_shfmt() {
  local bin="$1"
  [ -x "$bin" ] \
    && [ "$("$bin" --version 2>/dev/null || true)" = "v${SHFMT_VERSION}" ]
}

if [ -n "${SIGIL_SHFMT_BIN:-}" ]; then
  if ! is_supported_shfmt "$SIGIL_SHFMT_BIN"; then
    echo "error: SIGIL_SHFMT_BIN must be an executable shfmt v${SHFMT_VERSION}: $SIGIL_SHFMT_BIN" >&2
    exit 1
  fi
elif command -v shfmt >/dev/null 2>&1 && is_supported_shfmt "$(command -v shfmt)"; then
  export SIGIL_SHFMT_BIN="$(command -v shfmt)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/shfmt-${SHFMT_VERSION}"
  BIN_PATH="${CACHE_DIR}/shfmt"
  if ! is_supported_shfmt "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download shfmt v${SHFMT_VERSION}" >&2
      exit 1
    fi
    select_binary
    URL="https://github.com/mvdan/sh/releases/download/v${SHFMT_VERSION}/${ASSET}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/shfmt"
    verify_sha256 "${TMP_DIR}/shfmt" "$SHA256"
    chmod +x "${TMP_DIR}/shfmt"
    mv "${TMP_DIR}/shfmt" "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_SHFMT_BIN="$BIN_PATH"
fi

cargo test --test integration bash::shfmt_compatibility -- --ignored --nocapture
cargo test --test integration zsh::shfmt_compatibility -- --ignored --nocapture
