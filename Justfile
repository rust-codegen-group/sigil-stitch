# List available recipes
default:
    @just --list

# Run all tests
test:
    cargo nextest run --workspace
    cargo test --doc --workspace

# Run all tests with junit output
test-ci:
    cargo nextest run --workspace --profile ci
    cargo test --doc --workspace

# Execute every ordinary example through its public entry point.
# Compiler-acceptance examples are intentionally separate because they require
# installed target compilers and generate fixtures for source_acceptance.
example-smoke:
    set -eu; for example in bash_codegen c_codegen code_fragments cpp_codegen csharp_codegen dart_codegen go_codegen haskell_codegen inline_control_flow java_codegen js_codegen kotlin_codegen language_spacing lua_codegen macro_features meta_programming multi_language_project ocaml_codegen php_codegen python_codegen response_types ruby_codegen rust_codegen scala_codegen swift_codegen typescript_codegen zsh_codegen; do cargo run --quiet --example "$example" >/dev/null; done

# Run doctests only
test-doc:
    cargo test --doc --workspace

# Check formatting
fmt-check:
    cargo fmt --all -- --check

# Run clippy
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Build the project
build:
    cargo build --workspace

# Run all checks (fmt + lint + test)
check: fmt-check lint test

# Check generated Python against the pinned Ruff oracle
ruff-python:
    scripts/check-ruff-python.sh

# Check generated JavaScript against the pinned Oxfmt oracle
oxfmt-javascript:
    scripts/check-oxfmt-javascript.sh

# Check generated TypeScript against the pinned Oxfmt oracle
oxfmt-typescript:
    scripts/check-oxfmt-typescript.sh

# Check generated Rust against the rustfmt Edition 2024 oracle
rustfmt-rust:
    scripts/check-rustfmt-rust.sh

# Check generated Go against the gofmt oracle
gofmt-go:
    scripts/check-gofmt-go.sh

# Check generated C against the pinned clang-format oracle
clang-format-c:
    scripts/check-clang-format-c.sh

# Check generated C++ against the pinned clang-format oracle
clang-format-cpp:
    scripts/check-clang-format-cpp.sh

# Check generated Java against the pinned google-java-format oracle
google-java-format-java:
    scripts/check-google-java-format-java.sh

# Check generated Lua against the pinned StyLua oracle
stylua-lua:
    scripts/check-stylua-lua.sh

# Check generated Swift against the pinned swift format oracle
swift-format-swift:
    scripts/check-swift-format-swift.sh

# Check generated Kotlin against the pinned ktfmt oracle
ktfmt-kotlin:
    scripts/check-ktfmt-kotlin.sh

# Check generated Scala against the pinned scalafmt oracle
scalafmt-scala:
    scripts/check-scalafmt-scala.sh

# Check generated C# against the pinned CSharpier oracle
csharpier-csharp:
    scripts/check-csharpier-csharp.sh

# Check generated Dart against the pinned dart format oracle
dart-format-dart:
    scripts/check-dart-format-dart.sh

# Check generated Ruby against the pinned rubyfmt oracle
rubyfmt-ruby:
    scripts/check-rubyfmt-ruby.sh

# Check generated Bash and Zsh against the pinned shfmt oracle
shfmt-shell:
    scripts/check-shfmt-shell.sh

# Check generated PHP against the pinned Mago oracle
mago-php:
    scripts/check-mago-php.sh

# Check generated OCaml against the pinned ocamlformat oracle
ocamlformat-ocaml:
    scripts/check-ocamlformat-ocaml.sh

# Print the content-addressed tag for the prebuilt oracle formatter image
oracle-image-tag:
    @scripts/oracle-image-tag.sh

# Build the linux/amd64 oracle formatter image locally
oracle-docker-build:
    scripts/run-oracle-docker.sh --build

# Run all (or filtered) oracle formatter suites inside the prebuilt container
oracle-docker *args:
    scripts/run-oracle-docker.sh {{args}}

# Verify the exact approved public API delta for the active release line.
semver-check:
    cargo test --test compatibility_semver_script
    scripts/check-semver.sh

# Show coverage summary table
[env('LLVM_PROFILE_FILE_NAME', 'sigil-stitch-%4m.profraw')]
coverage:
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'cargo llvm-cov clean --profraw-only; rm -f target/llvm-cov-target/*.profdata' EXIT
    cargo llvm-cov nextest --workspace --summary-only

# Generate HTML coverage report and open in browser
[env('LLVM_PROFILE_FILE_NAME', 'sigil-stitch-%4m.profraw')]
coverage-html:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p coverage/html
    trap 'cargo llvm-cov clean --profraw-only; rm -f target/llvm-cov-target/*.profdata' EXIT
    cargo llvm-cov --html --output-dir coverage/html
    open coverage/html/index.html 2>/dev/null || true

# Generate LCOV output for CI/editors
[env('LLVM_PROFILE_FILE_NAME', 'sigil-stitch-%4m.profraw')]
coverage-lcov:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p coverage
    trap 'cargo llvm-cov clean --profraw-only; rm -f target/llvm-cov-target/*.profdata' EXIT
    cargo llvm-cov --lcov --output-path coverage/lcov.info

# Generate LCOV output using nextest
[env('LLVM_PROFILE_FILE_NAME', 'sigil-stitch-%4m.profraw')]
coverage-nextest:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p coverage
    trap 'cargo llvm-cov clean --profraw-only; rm -f target/llvm-cov-target/*.profdata' EXIT
    cargo llvm-cov nextest --workspace --lcov --output-path coverage/lcov.info

# Measure standalone TypeName materialization without a timing gate
bench-type-name-lowering:
    cargo bench --bench type_name_lowering

# Local generated-source compiler acceptance; all selected compilers are required
generated-source-acceptance *args:
    cargo run --quiet --example source_acceptance -- {{args}}

# Update golden test files
bless:
    BLESS=1 cargo test --workspace

# Build docs
doc:
    cargo doc --no-deps --open

# Build the mdbook
book:
    mdbook build docs

# Test documentation code examples through Cargo's doctest harness
book-test:
    cargo test --locked --manifest-path docs/Cargo.toml --doc

# Serve the mdbook with live reload
book-serve:
    mdbook serve docs --open

# Publish to crates.io (macros crate first, then main crate)
publish:
    cargo publish -p sigil-stitch-macros
    cargo publish -p sigil-stitch
