#!/usr/bin/env bash
set -euo pipefail

STYLUA_VERSION="2.7.0"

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
      ARCHIVE="stylua-macos-aarch64.zip"
      SHA256="34490cc709eecb943296cd4604580a723d875d456a61cf7403875bfd49e486dc"
      ;;
    Darwin:x86_64)
      ARCHIVE="stylua-macos-x86_64.zip"
      SHA256="c09647cf6c73b12f943b9423503663e5dc993ba9962fb844e515616aaa595e6d"
      ;;
    Linux:x86_64)
      ARCHIVE="stylua-linux-x86_64-musl.zip"
      SHA256="aabe53d02e8f13a8a105a4d440f0352cb6eb4f22989f337c79bc5ef659277856"
      ;;
    Linux:aarch64|Linux:arm64)
      ARCHIVE="stylua-linux-aarch64-musl.zip"
      SHA256="04c0c2d6a92a1eed9cdde7062bf3c117001f763cd98385e06757b7efd3a86c5c"
      ;;
    *)
      echo "error: unsupported platform for stylua ${STYLUA_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

is_supported_stylua() {
  local bin="$1"
  [ -x "$bin" ] \
    && [ "$("$bin" --version 2>/dev/null || true)" = "stylua ${STYLUA_VERSION}" ] \
    && printf 'local a = 1 // 2\n' | "$bin" --syntax Lua54 - >/dev/null 2>&1
}

if [ -n "${SIGIL_STYLUA_BIN:-}" ]; then
  if [ ! -x "$SIGIL_STYLUA_BIN" ]; then
    echo "error: SIGIL_STYLUA_BIN is not executable: $SIGIL_STYLUA_BIN" >&2
    exit 1
  fi
elif command -v stylua >/dev/null 2>&1 && is_supported_stylua "$(command -v stylua)"; then
  export SIGIL_STYLUA_BIN="$(command -v stylua)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/stylua-${STYLUA_VERSION}"
  BIN_PATH="${CACHE_DIR}/stylua"
  if ! is_supported_stylua "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download stylua ${STYLUA_VERSION}" >&2
      exit 1
    fi
    if ! command -v unzip >/dev/null 2>&1; then
      echo "error: unzip is required to extract stylua ${STYLUA_VERSION}" >&2
      exit 1
    fi
    select_archive
    URL="https://github.com/JohnnyMorganz/StyLua/releases/download/v${STYLUA_VERSION}/${ARCHIVE}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/${ARCHIVE}"
    verify_sha256 "${TMP_DIR}/${ARCHIVE}" "$SHA256"
    unzip -qo "${TMP_DIR}/${ARCHIVE}" -d "$TMP_DIR"
    chmod +x "${TMP_DIR}/stylua"
    mv "${TMP_DIR}/stylua" "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_STYLUA_BIN="$BIN_PATH"
fi

cargo test --test integration lua::stylua_compatibility -- --ignored --nocapture
