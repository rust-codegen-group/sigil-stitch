#!/usr/bin/env bash
set -euo pipefail

GJF_VERSION="2.0.0"
GJF_SHA256="c78feb48c549fa7114b7ea11db3b456808f7b371ffe84e6643a44dd2f9588639"
GJF_URL="https://github.com/google/google-java-format/releases/download/v${GJF_VERSION}/google-java-format-${GJF_VERSION}-all-deps.jar"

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
  if [ "$actual" != "$GJF_SHA256" ]; then
    echo "error: SHA-256 mismatch for $file" >&2
    echo "  expected: $GJF_SHA256" >&2
    echo "  actual:   $actual" >&2
    exit 1
  fi
}

if ! command -v java >/dev/null 2>&1; then
  echo "error: java is required to run google-java-format ${GJF_VERSION}" >&2
  exit 1
fi

if [ -n "${GOOGLE_JAVA_FORMAT_JAR:-}" ]; then
  if [ ! -f "$GOOGLE_JAVA_FORMAT_JAR" ]; then
    echo "error: GOOGLE_JAVA_FORMAT_JAR does not exist: $GOOGLE_JAVA_FORMAT_JAR" >&2
    exit 1
  fi
  verify_sha256 "$GOOGLE_JAVA_FORMAT_JAR"
else
  CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch"
  JAR_PATH="${CACHE_DIR}/google-java-format-${GJF_VERSION}-all-deps.jar"
  if [ ! -f "$JAR_PATH" ]; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "error: curl is required to download google-java-format ${GJF_VERSION}" >&2
      exit 1
    fi
    mkdir -p "$CACHE_DIR"
    TMP_JAR="$(mktemp "${CACHE_DIR}/google-java-format-${GJF_VERSION}.jar.XXXXXX")"
    trap 'rm -f "$TMP_JAR"' EXIT INT TERM
    curl -fsSL --proto '=https' --tlsv1.2 "$GJF_URL" -o "$TMP_JAR"
    verify_sha256 "$TMP_JAR"
    mv "$TMP_JAR" "$JAR_PATH"
    trap - EXIT INT TERM
  else
    verify_sha256 "$JAR_PATH"
  fi
  export GOOGLE_JAVA_FORMAT_JAR="$JAR_PATH"
fi

cargo test --test integration java::google_java_format_compatibility -- --ignored --nocapture
