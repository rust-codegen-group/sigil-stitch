#!/usr/bin/env bash
set -euo pipefail

cargo test --test integration rust::rustfmt_compatibility -- --ignored --nocapture
