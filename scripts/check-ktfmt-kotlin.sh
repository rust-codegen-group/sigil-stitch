#!/usr/bin/env bash
set -euo pipefail

KTFMT_VERSION="0.65.1"
KTFMT_SHA256="97caf2a7f78fe4d129e96b53d6df238d00540c2fc35cb930a86548ebfeb36da1"
KTFMT_URL="https://github.com/Kotlin/ktfmt/releases/download/v${KTFMT_VERSION}/ktfmt-${KTFMT_VERSION}-with-dependencies.jar"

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
  if [ "$actual" != "$KTFMT_SHA256" ]; then
    echo "error: SHA-256 mismatch for $file" >&2
    echo "  expected: $KTFMT_SHA256" >&2
    echo "  actual:   $actual" >&2
    exit 1
  fi
}

if ! command -v java >/dev/null 2>&1; then
  echo "error: java is required to run ktfmt ${KTFMT_VERSION}" >&2
  exit 1
fi

if [ -n "${KTFMT_JAR:-}" ]; then
  if [ ! -f "$KTFMT_JAR" ]; then
    echo "error: KTFMT_JAR does not exist: $KTFMT_JAR" >&2
    exit 1
  fi
  verify_sha256 "$KTFMT_JAR"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch"
  JAR_PATH="${CACHE_DIR}/ktfmt-${KTFMT_VERSION}-with-dependencies.jar"
  if [ ! -f "$JAR_PATH" ]; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download ktfmt ${KTFMT_VERSION}" >&2
      exit 1
    fi
    mkdir -p "$CACHE_DIR"
    TMP_JAR="$(mktemp "${CACHE_DIR}/ktfmt-${KTFMT_VERSION}.jar.XXXXXX")"
    trap 'rm -f "$TMP_JAR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$KTFMT_URL" -o "$TMP_JAR"
    verify_sha256 "$TMP_JAR"
    mv "$TMP_JAR" "$JAR_PATH"
    trap - EXIT INT TERM
  else
    verify_sha256 "$JAR_PATH"
  fi
  export KTFMT_JAR="$JAR_PATH"
fi

cargo test --test integration kotlin::ktfmt_compatibility -- --ignored --nocapture
