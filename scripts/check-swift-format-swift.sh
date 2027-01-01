#!/usr/bin/env bash
set -euo pipefail

if ! command -v swift >/dev/null 2>&1; then
    echo "error: swift is not installed or not on PATH" >&2
    exit 1
fi

swift_format_version="$(swift format --version)"
case "${swift_format_version}" in
    6.3.*) ;;
    *)
        echo "error: expected swift format 6.3.x, found '${swift_format_version}'" >&2
        exit 1
        ;;
esac
echo "Using swift format ${swift_format_version}"

cargo test --test integration swift::swift_format_compatibility -- --ignored --nocapture
