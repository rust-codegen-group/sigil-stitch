#!/usr/bin/env bash
set -euo pipefail

OCAMLFORMAT_VERSION="0.30.0"

is_supported_ocamlformat() {
  local bin="$1"
  local version_out
  [ -x "$bin" ] || return 1
  version_out="$("$bin" --version 2>/dev/null | tr -d '\r' | head -n 1 || true)"
  [ "$version_out" = "${OCAMLFORMAT_VERSION}" ]
}

CACHE_BIN="${XDG_CACHE_HOME:-$HOME/.cache}/sigil-stitch/ocamlformat-${OCAMLFORMAT_VERSION}/ocamlformat"

if [ -n "${SIGIL_OCAMLFORMAT_BIN:-}" ]; then
  if ! is_supported_ocamlformat "$SIGIL_OCAMLFORMAT_BIN"; then
    echo "error: SIGIL_OCAMLFORMAT_BIN is not an executable ocamlformat ${OCAMLFORMAT_VERSION} binary: $SIGIL_OCAMLFORMAT_BIN" >&2
    exit 1
  fi
elif is_supported_ocamlformat "$CACHE_BIN"; then
  export SIGIL_OCAMLFORMAT_BIN="$CACHE_BIN"
elif command -v ocamlformat >/dev/null 2>&1 && is_supported_ocamlformat "$(command -v ocamlformat)"; then
  export SIGIL_OCAMLFORMAT_BIN="$(command -v ocamlformat)"
else
  echo "error: ocamlformat ${OCAMLFORMAT_VERSION} was not found." >&2
  echo "Install it locally via opam:" >&2
  echo "  opam install ocamlformat.${OCAMLFORMAT_VERSION}" >&2
  echo "  mkdir -p \"$(dirname "$CACHE_BIN")\" && install -m 0755 \"\$(opam var bin)/ocamlformat\" \"$CACHE_BIN\"" >&2
  echo "Or set SIGIL_OCAMLFORMAT_BIN to an ocamlformat ${OCAMLFORMAT_VERSION} executable," >&2
  echo "or run inside the prebuilt oracle container via: just oracle-docker ocaml::ocamlformat_compatibility" >&2
  exit 1
fi

cargo test --test integration ocaml::ocamlformat_compatibility -- --ignored --nocapture
