#!/usr/bin/env bash
set -euo pipefail

CSHARPIER_VERSION="1.4.3"
CSHARPIER_SHA256="262ee89457c0bb9e8c7c0b128e2c546caa0310b2a7cdcc19cb3fe98fe23a5cec"
CSHARPIER_URL="https://github.com/belav/csharpier/releases/download/${CSHARPIER_VERSION}/csharpier.${CSHARPIER_VERSION}.nupkg"

verify_sha256() {
  local file="$1"
  local actual=""
  if command -v sha256sum >/dev/null 2>&1; then
    actual="$(sha256sum -- "$file" | awk '{print $1}')"
  elif command -v shasum >/dev/null 2>&1; then
    actual="$(shasum -a 256 -- "$file" | awk '{print $1}')"
  else
    echo "error: neither sha256sum nor shasum is available to verify $file" >&2
    exit 1
  fi
  if [ "$actual" != "$CSHARPIER_SHA256" ]; then
    echo "error: SHA-256 mismatch for $file" >&2
    echo "  expected: $CSHARPIER_SHA256" >&2
    echo "  actual:   $actual" >&2
    exit 1
  fi
}

resolve_dotnet() {
  if [ -n "${SIGIL_DOTNET_BIN:-}" ]; then
    if [ ! -x "$SIGIL_DOTNET_BIN" ]; then
      echo "error: SIGIL_DOTNET_BIN is not executable: $SIGIL_DOTNET_BIN" >&2
      exit 1
    fi
    echo "$SIGIL_DOTNET_BIN"
    return
  fi
  if command -v dotnet >/dev/null 2>&1; then
    command -v dotnet
    return
  fi
  local cached="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/dotnet/dotnet"
  if [ -x "$cached" ]; then
    echo "$cached"
    return
  fi
  if [ -x "$HOME/.cache/sigil-stitch/dotnet/dotnet" ]; then
    echo "$HOME/.cache/sigil-stitch/dotnet/dotnet"
    return
  fi
  echo "error: .NET 10 runtime ('dotnet') is required to run CSharpier ${CSHARPIER_VERSION}." >&2
  echo "  Install .NET 10 or set SIGIL_DOTNET_BIN to an executable dotnet binary." >&2
  exit 1
}

verify_csharpier_version() {
  local dotnet_bin="$1"
  local dll_path="$2"
  local actual=""
  actual="$("$dotnet_bin" "$dll_path" --version 2>/dev/null | tr -d '\r' | head -n 1 || true)"
  if [ "$actual" != "$CSHARPIER_VERSION" ]; then
    echo "error: expected CSharpier ${CSHARPIER_VERSION} at $dll_path, got '${actual}'" >&2
    exit 1
  fi
}

DOTNET_BIN="$(resolve_dotnet)"
export SIGIL_DOTNET_BIN="$DOTNET_BIN"

if [ -n "${SIGIL_CSHARPIER_DLL:-}" ]; then
  if [ ! -f "$SIGIL_CSHARPIER_DLL" ]; then
    echo "error: SIGIL_CSHARPIER_DLL does not exist: $SIGIL_CSHARPIER_DLL" >&2
    exit 1
  fi
  verify_csharpier_version "$DOTNET_BIN" "$SIGIL_CSHARPIER_DLL"
else
  CACHE_ROOT="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch"
  INSTALL_DIR="${CACHE_ROOT}/csharpier-${CSHARPIER_VERSION}"
  DLL_PATH="${INSTALL_DIR}/tools/net10.0/any/CSharpier.dll"
  if [ ! -f "$DLL_PATH" ]; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download CSharpier ${CSHARPIER_VERSION}" >&2
      exit 1
    fi
    if ! command -v unzip >/dev/null 2>&1; then
      echo "error: unzip is required to extract CSharpier ${CSHARPIER_VERSION}" >&2
      exit 1
    fi
    mkdir -p "$CACHE_ROOT"
    TMP_DIR="$(mktemp -d "${CACHE_ROOT}/csharpier-${CSHARPIER_VERSION}.XXXXXX")"
    trap 'rm -rf "$TMP_DIR"' EXIT INT TERM
    NUPKG_PATH="${TMP_DIR}/csharpier.${CSHARPIER_VERSION}.nupkg"
    curl -fsSL --proto '=https' --tlsv1.2 "$CSHARPIER_URL" -o "$NUPKG_PATH"
    verify_sha256 "$NUPKG_PATH"
    STAGE_DIR="${TMP_DIR}/extracted"
    mkdir -p "$STAGE_DIR"
    unzip -qo "$NUPKG_PATH" -d "$STAGE_DIR"
    rm -rf "$INSTALL_DIR"
    mv "$STAGE_DIR" "$INSTALL_DIR"
    rm -rf "$TMP_DIR"
    trap - EXIT INT TERM
  fi
  verify_csharpier_version "$DOTNET_BIN" "$DLL_PATH"
  export SIGIL_CSHARPIER_DLL="$DLL_PATH"
fi

cargo test --test integration csharp::csharpier_compatibility -- --ignored --nocapture
