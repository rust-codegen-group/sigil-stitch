#!/usr/bin/env bash
set -euo pipefail

if [ -z "${SIGIL_STITCH_OXFMT_RUNNER:-}" ] && ! command -v oxfmt >/dev/null 2>&1; then
  if command -v vpx >/dev/null 2>&1; then
    export SIGIL_STITCH_OXFMT_RUNNER=vpx
  else
    export SIGIL_STITCH_OXFMT_RUNNER=npx
  fi
fi
cargo test --test integration javascript::oxfmt_compatibility -- --ignored --nocapture
