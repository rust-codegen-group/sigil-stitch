#!/usr/bin/env bash
set -euo pipefail

export SIGIL_STITCH_CLANG_FORMAT_UVX=1
cargo test --test integration cpp::clang_format_compatibility -- --ignored --nocapture
