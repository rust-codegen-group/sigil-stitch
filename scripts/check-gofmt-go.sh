#!/usr/bin/env bash
set -euo pipefail

cargo test --test integration go::gofmt_compatibility -- --ignored --nocapture
