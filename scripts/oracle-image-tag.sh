#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

sha256_stdin() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 | awk '{print $1}'
  else
    echo "error: neither sha256sum nor shasum is available" >&2
    exit 1
  fi
}

cd "${REPO_ROOT}"

INPUTS=(
  ".github/docker/oracle-formatters.Dockerfile"
  "scripts/verify-oracle-env.sh"
)

hash="$({
  for path in "${INPUTS[@]}"; do
    if [ ! -f "${path}" ]; then
      echo "error: missing oracle image input file: ${path}" >&2
      exit 1
    fi
    file_hash="$(sha256_stdin < "${path}")"
    printf '%s  %s\n' "${file_hash}" "${path}"
  done
} | sha256_stdin | cut -c1-16)"

printf 'sha-%s\n' "${hash}"
