#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if ! command -v docker >/dev/null 2>&1; then
  echo "error: docker is required to run the oracle formatter container" >&2
  exit 1
fi

DEFAULT_REPO="${SIGIL_ORACLE_IMAGE_REPO:-ghcr.io/rust-codegen-group/sigil-stitch-oracle}"
TAG="$("${SCRIPT_DIR}/oracle-image-tag.sh")"
IMAGE="${SIGIL_ORACLE_IMAGE:-${DEFAULT_REPO}:${TAG}}"

if [ "${1:-}" = "--build" ]; then
  shift
  if [ "$#" -gt 0 ]; then
    echo "usage: $0 [--build]" >&2
    exit 1
  fi
  docker build \
    --platform linux/amd64 \
    -f "${REPO_ROOT}/.github/docker/oracle-formatters.Dockerfile" \
    -t "${IMAGE}" \
    "${REPO_ROOT}"
  echo "Built oracle formatter image: ${IMAGE}"
  exit 0
fi

# Isolate Linux cargo registry and build outputs in Docker volumes so host
# macOS/Linux target directories are never clobbered.
docker run --rm \
  --platform linux/amd64 \
  -e CARGO_TARGET_DIR=/target-cache \
  -e RUSTFLAGS="${RUSTFLAGS:--Dwarnings}" \
  -e RUST_BACKTRACE="${RUST_BACKTRACE:-1}" \
  -v "${REPO_ROOT}:/workspace" \
  -v sigil-stitch-oracle-cargo:/usr/local/cargo/registry \
  -v sigil-stitch-oracle-target:/target-cache \
  -w /workspace \
  "${IMAGE}" \
  bash -lc 'verify-oracle-env && cargo nextest run --test integration --run-ignored ignored-only --no-fail-fast --no-tests=fail "$@"' -- "$@"
