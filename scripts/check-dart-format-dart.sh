#!/usr/bin/env bash
set -euo pipefail

DART_VERSION="3.14.5"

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
      ARCHIVE="dartsdk-macos-arm64-release.zip"
      SHA256="d2d889b38065b497a713ec766c88c73e2f057a3f47b0217b003e3aadcecbb57f"
      ;;
    Darwin:x86_64)
      ARCHIVE="dartsdk-macos-x64-release.zip"
      SHA256="3a5bac17aa214cbfa33a0a8ece6152c81a17c39ecb92e1c783c852f6f66fde3c"
      ;;
    Linux:x86_64)
      ARCHIVE="dartsdk-linux-x64-release.zip"
      SHA256="a3adc63537fd9b84a3cc53bd3efff002f9360afb73ca9da6c43e1295e1b1051c"
      ;;
    Linux:aarch64|Linux:arm64)
      ARCHIVE="dartsdk-linux-arm64-release.zip"
      SHA256="7558b59d3e4c1155a18227a57cbeef7d03169037cb56c08a7e09dca0b80bf8f5"
      ;;
    *)
      echo "error: unsupported platform for Dart SDK ${DART_VERSION}: ${os}/${arch}" >&2
      exit 1
      ;;
  esac
}

is_supported_dart() {
  local bin="$1"
  local version_out
  [ -x "$bin" ] || return 1
  version_out="$("$bin" --version 2>&1 || true)"
  case "$version_out" in
    *"Dart SDK version: ${DART_VERSION} "*) ;;
    *) return 1 ;;
  esac
  printf 'void main() {}\n' | "$bin" format \
    --output=show \
    --summary=none \
    --show=none \
    --language-version=3.14 \
    --page-width=80 \
    --stdin-name=check.dart >/dev/null 2>&1
}

if [ -n "${SIGIL_DART_BIN:-}" ]; then
  if ! is_supported_dart "$SIGIL_DART_BIN"; then
    echo "error: SIGIL_DART_BIN is not an executable Dart SDK ${DART_VERSION} binary: $SIGIL_DART_BIN" >&2
    exit 1
  fi
elif command -v dart >/dev/null 2>&1 && is_supported_dart "$(command -v dart)"; then
  export SIGIL_DART_BIN="$(command -v dart)"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/dart-${DART_VERSION}"
  BIN_PATH="${CACHE_DIR}/dart-sdk/bin/dart"
  if ! is_supported_dart "$BIN_PATH"; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download Dart SDK ${DART_VERSION}" >&2
      exit 1
    fi
    if ! command -v unzip >/dev/null 2>&1; then
      echo "error: unzip is required to extract Dart SDK ${DART_VERSION}" >&2
      exit 1
    fi
    select_archive
    URL="https://storage.googleapis.com/dart-archive/channels/stable/release/${DART_VERSION}/sdk/${ARCHIVE}"
    mkdir -p "$CACHE_DIR"
    TMP_DIR="$(mktemp -d "${CACHE_DIR}/download.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$URL" -o "${TMP_DIR}/${ARCHIVE}"
    verify_sha256 "${TMP_DIR}/${ARCHIVE}" "$SHA256"
    unzip -qo "${TMP_DIR}/${ARCHIVE}" -d "$TMP_DIR"
    rm -rf "${CACHE_DIR}/dart-sdk"
    mv "${TMP_DIR}/dart-sdk" "${CACHE_DIR}/dart-sdk"
    chmod +x "$BIN_PATH"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  export SIGIL_DART_BIN="$BIN_PATH"
fi

cargo test --test integration dart::dart_format_compatibility -- --ignored --nocapture
