#!/usr/bin/env bash
set -euo pipefail

die() {
  echo "verify-oracle-env: $*" >&2
  exit 1
}

check_exact() {
  local name="$1"
  local actual="$2"
  local expected="$3"
  if [ "${actual}" != "${expected}" ]; then
    die "${name}: expected '${expected}', got '${actual}'"
  fi
}

check_prefix() {
  local name="$1"
  local actual="$2"
  local prefix="$3"
  case "${actual}" in
    "${prefix}"*) ;;
    *) die "${name}: expected prefix '${prefix}', got '${actual}'" ;;
  esac
}

EXPECTED_SWIFT_VERSION="${ORACLE_EXPECTED_SWIFT_VERSION:-6.4.4}"
EXPECTED_RUFF_VERSION="${ORACLE_EXPECTED_RUFF_VERSION:-0.17.5}"
EXPECTED_OXFMT_VERSION="${ORACLE_EXPECTED_OXFMT_VERSION:-0.85.0}"
EXPECTED_CLANG_FORMAT_VERSION="${ORACLE_EXPECTED_CLANG_FORMAT_VERSION:-23.1.8}"
EXPECTED_STYLUA_VERSION="${ORACLE_EXPECTED_STYLUA_VERSION:-2.7.0}"
EXPECTED_SCALAFMT_VERSION="${ORACLE_EXPECTED_SCALAFMT_VERSION:-3.11.5}"
EXPECTED_CSHARPIER_VERSION="${ORACLE_EXPECTED_CSHARPIER_VERSION:-1.4.3}"
EXPECTED_DART_VERSION="${ORACLE_EXPECTED_DART_VERSION:-3.14.5}"
EXPECTED_RUBYFMT_VERSION="${ORACLE_EXPECTED_RUBYFMT_VERSION:-0.14.1}"
EXPECTED_SHFMT_VERSION="${ORACLE_EXPECTED_SHFMT_VERSION:-3.15.0}"
EXPECTED_MAGO_VERSION="${ORACLE_EXPECTED_MAGO_VERSION:-1.74.1}"
EXPECTED_OCAMLFORMAT_VERSION="${ORACLE_EXPECTED_OCAMLFORMAT_VERSION:-0.30.0}"

verify_tmp="$(mktemp -d)"
trap 'rm -rf "${verify_tmp}"' EXIT

echo "rustc: $(rustc --version)"
echo "cargo: $(cargo --version)"
echo "nextest: $(cargo nextest --version | head -n 1)"

rustfmt_version="$(rustfmt --version)"
printf 'fn main() {}\n' | rustfmt --edition 2024 >/dev/null
echo "rustfmt: ${rustfmt_version}"

python3 -c "compile('x = 1\n', 'check.py', 'exec')"
ruff_version="$(ruff --version)"
check_exact "ruff" "${ruff_version}" "ruff ${EXPECTED_RUFF_VERSION}"
printf 'x = 1\n' | ruff format --isolated --stdin-filename check.py - >/dev/null
echo "ruff: ${ruff_version} ($(python3 --version))"

oxfmt_version="$(oxfmt --version)"
check_exact "oxfmt" "${oxfmt_version}" "Version: ${EXPECTED_OXFMT_VERSION}"
printf 'export const x: number = 1;\n' > "${verify_tmp}/sample.ts"
oxfmt --disable-nested-config --no-ignore --threads=1 --write "${verify_tmp}/sample.ts" >/dev/null
echo "oxfmt: ${oxfmt_version}"

printf 'package p\nvar x = 1\n' | gofmt >/dev/null
echo "gofmt: $(command -v gofmt)"

clang_format_version="$(clang-format --version)"
check_prefix "clang-format" "${clang_format_version}" "clang-format version ${EXPECTED_CLANG_FORMAT_VERSION}"
printf 'int x = 1;\n' | clang-format >/dev/null
echo "clang-format: ${clang_format_version}"

[ -f "${GOOGLE_JAVA_FORMAT_JAR:-}" ] || die "GOOGLE_JAVA_FORMAT_JAR is missing: ${GOOGLE_JAVA_FORMAT_JAR:-<unset>}"
printf 'class A {}\n' | java -jar "${GOOGLE_JAVA_FORMAT_JAR}" --aosp --assume-filename Sample.java - >/dev/null
echo "google-java-format: ${GOOGLE_JAVA_FORMAT_JAR} ($(java -version 2>&1 | head -n 1))"

[ -f "${KTFMT_JAR:-}" ] || die "KTFMT_JAR is missing: ${KTFMT_JAR:-<unset>}"
printf 'class A\n' | java -jar "${KTFMT_JAR}" --kotlinlang-style --stdin-name=Sample.kt - >/dev/null
echo "ktfmt: ${KTFMT_JAR}"

stylua_bin="${SIGIL_STYLUA_BIN:-stylua}"
stylua_version="$("${stylua_bin}" --version)"
check_exact "stylua" "${stylua_version}" "stylua ${EXPECTED_STYLUA_VERSION}"
printf 'local a = 1 // 2\n' | "${stylua_bin}" --syntax Lua54 - >/dev/null
echo "stylua: ${stylua_version}"

swift_format_version="$(swift format --version)"
check_prefix "swift format" "${swift_format_version}" "${EXPECTED_SWIFT_VERSION%.*}."
printf 'let x = 1\n' | swift format format --assume-filename Sample.swift - >/dev/null
echo "swift format: ${swift_format_version}"

scalafmt_bin="${SIGIL_SCALAFMT_BIN:-scalafmt}"
scalafmt_version="$("${scalafmt_bin}" --version)"
check_exact "scalafmt" "${scalafmt_version}" "scalafmt ${EXPECTED_SCALAFMT_VERSION}"
scalafmt_config="$(printf 'version = %s\nrunner.dialect = scala3\n' "${EXPECTED_SCALAFMT_VERSION}")"
printf 'object A\n' | "${scalafmt_bin}" --config-str "${scalafmt_config}" --stdin --stdout --assume-filename Sample.scala >/dev/null
echo "scalafmt: ${scalafmt_version}"

dotnet_bin="${SIGIL_DOTNET_BIN:-dotnet}"
[ -f "${SIGIL_CSHARPIER_DLL:-}" ] || die "SIGIL_CSHARPIER_DLL is missing: ${SIGIL_CSHARPIER_DLL:-<unset>}"
csharpier_version="$("${dotnet_bin}" "${SIGIL_CSHARPIER_DLL}" --version | tr -d '\r' | head -n 1)"
check_exact "CSharpier" "${csharpier_version}" "${EXPECTED_CSHARPIER_VERSION}"
printf 'class A { }\n' | "${dotnet_bin}" "${SIGIL_CSHARPIER_DLL}" format --write-stdout --no-cache --no-msbuild-check --log-level Error --stdin-path /tmp/Sample.cs >/dev/null
echo "csharpier: ${csharpier_version} ($("${dotnet_bin}" --list-runtimes | head -n 1))"

dart_bin="${SIGIL_DART_BIN:-dart}"
dart_version="$("${dart_bin}" --version 2>&1)"
case "${dart_version}" in
  *"Dart SDK version: ${EXPECTED_DART_VERSION} "*) ;;
  *) die "dart: expected Dart SDK version ${EXPECTED_DART_VERSION}, got '${dart_version}'" ;;
esac
printf 'void main() {}\n' | "${dart_bin}" format --output=show --summary=none --show=none --language-version="${EXPECTED_DART_VERSION%.*}" --page-width=80 --stdin-name=check.dart >/dev/null
echo "dart: ${dart_version}"

rubyfmt_bin="${SIGIL_RUBYFMT_BIN:-rubyfmt}"
rubyfmt_version="$("${rubyfmt_bin}" --version)"
check_exact "rubyfmt" "${rubyfmt_version}" "rubyfmt ${EXPECTED_RUBYFMT_VERSION}"
printf 'def work\n  1\nend\n' | "${rubyfmt_bin}" --fail-fast >/dev/null
echo "rubyfmt: ${rubyfmt_version}"

shfmt_bin="${SIGIL_SHFMT_BIN:-shfmt}"
shfmt_version="$("${shfmt_bin}" --version)"
check_exact "shfmt" "${shfmt_version}" "v${EXPECTED_SHFMT_VERSION}"
printf 'echo hi\n' | "${shfmt_bin}" -ln bash -i 2 >/dev/null
echo "shfmt: ${shfmt_version}"

mago_bin="${SIGIL_MAGO_BIN:-mago}"
mago_version="$("${mago_bin}" --version | tr -d '\r' | head -n 1)"
check_exact "mago" "${mago_version}" "mago ${EXPECTED_MAGO_VERSION}"
printf '[formatter]\nprint-width = 80\ntab-width = 4\nsingle-quote = false\n' > "${verify_tmp}/mago.toml"
printf '<?php\nreturn 1;\n' | "${mago_bin}" --config "${verify_tmp}/mago.toml" format --stdin-input >/dev/null
echo "mago: ${mago_version}"

ocamlformat_bin="${SIGIL_OCAMLFORMAT_BIN:-ocamlformat}"
ocamlformat_version="$("${ocamlformat_bin}" --version | tr -d '\r' | head -n 1)"
check_exact "ocamlformat" "${ocamlformat_version}" "${EXPECTED_OCAMLFORMAT_VERSION}"
printf 'let x = 1\n' | "${ocamlformat_bin}" --enable-outside-detected-project --disable-conf-files --profile=default --impl - >/dev/null
echo "ocamlformat: ${ocamlformat_version}"
