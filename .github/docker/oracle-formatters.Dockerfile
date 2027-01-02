# syntax=docker/dockerfile:1.7

# ==============================================================================
# Pinned toolchain and oracle formatter versions (linux/amd64)
#
# Update versions and SHA-256 digests here. Each formatter builds in its own
# stage so BuildKit downloads them in parallel and adding or bumping one tool
# does not invalidate unrelated layers. `tool-ocamlformat` builds pinned
# `ocamlformat.${OCAMLFORMAT_VERSION}` via `opam` from `opam.ocaml.org` because
# upstream does not publish prebuilt Linux ELF binaries.
# ==============================================================================

# Base OS and language runtimes
ARG UBUNTU_VERSION=26.04
ARG SWIFT_VERSION=6.4.4
ARG RUST_VERSION=1.101.0
ARG GO_VERSION=1.24.13
ARG TEMURIN_JDK_VERSION=21.0.13.1_2
ARG DOTNET_RUNTIME_VERSION=10.0.16
ARG OCAML_VERSION=5.5

# Test runner
ARG CARGO_NEXTEST_VERSION=0.9.155
ARG CARGO_NEXTEST_SHA256=57a03a92e0777006803c182d1008645f63970ee1a6ccba205f06ae9971d3ded3

# Pinned standalone oracle formatters
ARG RUFF_VERSION=0.17.5
ARG RUFF_SHA256=dc94b7e225b8910fb6f55298ada32d00e356dbd195a5ffb647847f388cb54f84

ARG OXFMT_VERSION=0.85.0
ARG OXFMT_SHA256=745dc14ee7ec98854d72a634c6341dd4dccad201a5dd3c164b4542e2faea46c6

ARG CLANG_FORMAT_VERSION=23.1.8
ARG CLANG_FORMAT_URL=https://files.pythonhosted.org/packages/1f/59/7b2f54f5ea4a46f6b89d9d514070202b5b75a7f7ca4c3da29376c1545bc3/clang_format-23.1.8-py2.py3-none-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl
ARG CLANG_FORMAT_SHA256=c19d177badee30701cdfc7d943102a806bf8455bd5061efda2082f68752ef843

ARG STYLUA_VERSION=2.7.0
ARG STYLUA_SHA256=aabe53d02e8f13a8a105a4d440f0352cb6eb4f22989f337c79bc5ef659277856

ARG SCALAFMT_VERSION=3.11.5
ARG SCALAFMT_SHA256=7b0e44cc193eeff06daa14b394dc0489d8eaa4537eb945522f7f267641ed8c2b

ARG GJF_VERSION=2.0.0
ARG GJF_SHA256=c78feb48c549fa7114b7ea11db3b456808f7b371ffe84e6643a44dd2f9588639

ARG KTFMT_VERSION=0.65.1
ARG KTFMT_SHA256=97caf2a7f78fe4d129e96b53d6df238d00540c2fc35cb930a86548ebfeb36da1

ARG CSHARPIER_VERSION=1.4.3
ARG CSHARPIER_SHA256=262ee89457c0bb9e8c7c0b128e2c546caa0310b2a7cdcc19cb3fe98fe23a5cec

ARG DART_VERSION=3.14.5
ARG DART_SHA256=a3adc63537fd9b84a3cc53bd3efff002f9360afb73ca9da6c43e1295e1b1051c

ARG RUBYFMT_VERSION=0.14.1
ARG RUBYFMT_SHA256=9590cc3b8b2ed37a250a5f7c22a542ce014f13954f613c93a72230de8a74fbbd

ARG SHFMT_VERSION=3.15.0
ARG SHFMT_SHA256=f2492d84c0608cccadabf7b1f94f0b669352f17c5d19ecac5f1418b6835f5e41

ARG MAGO_VERSION=1.74.1
ARG MAGO_SHA256=fe41f72c11d31455fac8784f0f26a89b9c0035467cfa72e3effdc0abaaecbb7b

ARG OCAMLFORMAT_VERSION=0.30.0

# ==============================================================================
# Runtime and toolchain stages
# ==============================================================================

FROM rust:${RUST_VERSION}-slim-bookworm AS rust-toolchain
RUN rustup component add rustfmt \
    && chmod -R a+rwX "${RUSTUP_HOME}" "${CARGO_HOME}"

FROM golang:${GO_VERSION}-bookworm AS go-toolchain

FROM eclipse-temurin:${TEMURIN_JDK_VERSION}-jdk-resolute AS java-runtime

FROM mcr.microsoft.com/dotnet/runtime:${DOTNET_RUNTIME_VERSION}-resolute AS dotnet-runtime

FROM ubuntu:${UBUNTU_VERSION} AS asset-downloader
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ARG TARGETARCH
RUN [ "${TARGETARCH:-amd64}" = "amd64" ] || { echo "error: oracle-formatters.Dockerfile currently supports linux/amd64 only (got ${TARGETARCH})" >&2; exit 1; }
# hadolint ignore=DL3008
RUN export DEBIAN_FRONTEND=noninteractive \
    && apt-get -q update \
    && apt-get -q install -y --no-install-recommends ca-certificates curl unzip \
    && rm -rf /var/lib/apt/lists/*

# ==============================================================================
# Per-formatter asset stages
# ==============================================================================

FROM asset-downloader AS tool-cargo-nextest
ARG CARGO_NEXTEST_VERSION
ARG CARGO_NEXTEST_SHA256
RUN set -eux; \
    url="https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-${CARGO_NEXTEST_VERSION}/cargo-nextest-${CARGO_NEXTEST_VERSION}-x86_64-unknown-linux-gnu.tar.gz"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/nextest.tar.gz; \
    echo "${CARGO_NEXTEST_SHA256}  /tmp/nextest.tar.gz" | sha256sum -c -; \
    mkdir -p /out/usr/local/bin; \
    tar -xzf /tmp/nextest.tar.gz -C /out/usr/local/bin cargo-nextest; \
    chmod 0755 /out/usr/local/bin/cargo-nextest; \
    rm -f /tmp/nextest.tar.gz

FROM asset-downloader AS tool-ruff
ARG RUFF_VERSION
ARG RUFF_SHA256
RUN set -eux; \
    url="https://github.com/astral-sh/ruff/releases/download/${RUFF_VERSION}/ruff-x86_64-unknown-linux-musl.tar.gz"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/ruff.tar.gz; \
    echo "${RUFF_SHA256}  /tmp/ruff.tar.gz" | sha256sum -c -; \
    mkdir -p /out/usr/local/bin; \
    tar -xzf /tmp/ruff.tar.gz -C /out/usr/local/bin --strip-components=1 ruff-x86_64-unknown-linux-musl/ruff; \
    chmod 0755 /out/usr/local/bin/ruff; \
    rm -f /tmp/ruff.tar.gz

FROM asset-downloader AS tool-oxfmt
ARG OXFMT_VERSION
ARG OXFMT_SHA256
RUN set -eux; \
    url="https://github.com/oxc-project/oxc/releases/download/oxfmt_v${OXFMT_VERSION}/oxfmt-x86_64-unknown-linux-musl.tar.gz"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/oxfmt.tar.gz; \
    echo "${OXFMT_SHA256}  /tmp/oxfmt.tar.gz" | sha256sum -c -; \
    mkdir -p /tmp/oxfmt /out/usr/local/bin; \
    tar -xzf /tmp/oxfmt.tar.gz -C /tmp/oxfmt; \
    install -m 0755 /tmp/oxfmt/oxfmt-x86_64-unknown-linux-musl /out/usr/local/bin/oxfmt; \
    rm -rf /tmp/oxfmt /tmp/oxfmt.tar.gz

FROM asset-downloader AS tool-clang-format
ARG CLANG_FORMAT_URL
ARG CLANG_FORMAT_SHA256
RUN set -eux; \
    curl -fsSL --proto '=https' --tlsv1.2 "${CLANG_FORMAT_URL}" -o /tmp/clang-format.whl; \
    echo "${CLANG_FORMAT_SHA256}  /tmp/clang-format.whl" | sha256sum -c -; \
    mkdir -p /tmp/clang-format /out/usr/local/bin; \
    unzip -qo /tmp/clang-format.whl clang_format/data/bin/clang-format -d /tmp/clang-format; \
    install -m 0755 /tmp/clang-format/clang_format/data/bin/clang-format /out/usr/local/bin/clang-format; \
    rm -rf /tmp/clang-format /tmp/clang-format.whl

FROM asset-downloader AS tool-stylua
ARG STYLUA_VERSION
ARG STYLUA_SHA256
RUN set -eux; \
    url="https://github.com/JohnnyMorganz/StyLua/releases/download/v${STYLUA_VERSION}/stylua-linux-x86_64-musl.zip"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/stylua.zip; \
    echo "${STYLUA_SHA256}  /tmp/stylua.zip" | sha256sum -c -; \
    mkdir -p /tmp/stylua /out/usr/local/bin; \
    unzip -qo /tmp/stylua.zip stylua -d /tmp/stylua; \
    install -m 0755 /tmp/stylua/stylua /out/usr/local/bin/stylua; \
    rm -rf /tmp/stylua /tmp/stylua.zip

FROM asset-downloader AS tool-scalafmt
ARG SCALAFMT_VERSION
ARG SCALAFMT_SHA256
RUN set -eux; \
    url="https://github.com/scalameta/scalafmt/releases/download/v${SCALAFMT_VERSION}/scalafmt-x86_64-pc-linux.zip"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/scalafmt.zip; \
    echo "${SCALAFMT_SHA256}  /tmp/scalafmt.zip" | sha256sum -c -; \
    mkdir -p /tmp/scalafmt /out/usr/local/bin; \
    unzip -qo /tmp/scalafmt.zip scalafmt -d /tmp/scalafmt; \
    install -m 0755 /tmp/scalafmt/scalafmt /out/usr/local/bin/scalafmt; \
    rm -rf /tmp/scalafmt /tmp/scalafmt.zip

FROM asset-downloader AS tool-google-java-format
ARG GJF_VERSION
ARG GJF_SHA256
RUN set -eux; \
    url="https://github.com/google/google-java-format/releases/download/v${GJF_VERSION}/google-java-format-${GJF_VERSION}-all-deps.jar"; \
    mkdir -p /out/opt/oracle; \
    dest="/out/opt/oracle/google-java-format-${GJF_VERSION}-all-deps.jar"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o "${dest}"; \
    echo "${GJF_SHA256}  ${dest}" | sha256sum -c -; \
    chmod 0644 "${dest}"

FROM asset-downloader AS tool-ktfmt
ARG KTFMT_VERSION
ARG KTFMT_SHA256
RUN set -eux; \
    url="https://github.com/Kotlin/ktfmt/releases/download/v${KTFMT_VERSION}/ktfmt-${KTFMT_VERSION}-with-dependencies.jar"; \
    mkdir -p /out/opt/oracle; \
    dest="/out/opt/oracle/ktfmt-${KTFMT_VERSION}-with-dependencies.jar"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o "${dest}"; \
    echo "${KTFMT_SHA256}  ${dest}" | sha256sum -c -; \
    chmod 0644 "${dest}"

FROM asset-downloader AS tool-csharpier
ARG CSHARPIER_VERSION
ARG CSHARPIER_SHA256
RUN set -eux; \
    url="https://github.com/belav/csharpier/releases/download/${CSHARPIER_VERSION}/csharpier.${CSHARPIER_VERSION}.nupkg"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/csharpier.nupkg; \
    echo "${CSHARPIER_SHA256}  /tmp/csharpier.nupkg" | sha256sum -c -; \
    mkdir -p "/out/opt/oracle/csharpier-${CSHARPIER_VERSION}"; \
    unzip -qo /tmp/csharpier.nupkg -d "/out/opt/oracle/csharpier-${CSHARPIER_VERSION}"; \
    chmod -R a+rX "/out/opt/oracle/csharpier-${CSHARPIER_VERSION}"; \
    rm -f /tmp/csharpier.nupkg

FROM asset-downloader AS tool-dart
ARG DART_VERSION
ARG DART_SHA256
RUN set -eux; \
    url="https://storage.googleapis.com/dart-archive/channels/stable/release/${DART_VERSION}/sdk/dartsdk-linux-x64-release.zip"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/dartsdk.zip; \
    echo "${DART_SHA256}  /tmp/dartsdk.zip" | sha256sum -c -; \
    mkdir -p "/out/opt/oracle/dart-${DART_VERSION}"; \
    unzip -qo /tmp/dartsdk.zip -d "/out/opt/oracle/dart-${DART_VERSION}"; \
    chmod -R a+rX "/out/opt/oracle/dart-${DART_VERSION}"; \
    rm -f /tmp/dartsdk.zip

FROM asset-downloader AS tool-rubyfmt
ARG RUBYFMT_VERSION
ARG RUBYFMT_SHA256
RUN set -eux; \
    url="https://github.com/fables-tales/rubyfmt/releases/download/v${RUBYFMT_VERSION}/rubyfmt-v${RUBYFMT_VERSION}-Linux-x86_64.tar.gz"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/rubyfmt.tar.gz; \
    echo "${RUBYFMT_SHA256}  /tmp/rubyfmt.tar.gz" | sha256sum -c -; \
    mkdir -p /tmp/rubyfmt /out/usr/local/bin; \
    tar -xzf /tmp/rubyfmt.tar.gz -C /tmp/rubyfmt; \
    extracted="$(find /tmp/rubyfmt -type f -name rubyfmt | head -n 1)"; \
    test -n "${extracted}"; \
    install -m 0755 "${extracted}" /out/usr/local/bin/rubyfmt; \
    rm -rf /tmp/rubyfmt /tmp/rubyfmt.tar.gz

FROM asset-downloader AS tool-shfmt
ARG SHFMT_VERSION
ARG SHFMT_SHA256
RUN set -eux; \
    url="https://github.com/mvdan/sh/releases/download/v${SHFMT_VERSION}/shfmt_v${SHFMT_VERSION}_linux_amd64"; \
    mkdir -p /out/usr/local/bin; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/shfmt; \
    echo "${SHFMT_SHA256}  /tmp/shfmt" | sha256sum -c -; \
    install -m 0755 /tmp/shfmt /out/usr/local/bin/shfmt; \
    rm -f /tmp/shfmt

FROM asset-downloader AS tool-mago
ARG MAGO_VERSION
ARG MAGO_SHA256
RUN set -eux; \
    url="https://github.com/carthage-software/mago/releases/download/${MAGO_VERSION}/mago-${MAGO_VERSION}-x86_64-unknown-linux-musl.tar.gz"; \
    curl -fsSL --proto '=https' --tlsv1.2 "${url}" -o /tmp/mago.tar.gz; \
    echo "${MAGO_SHA256}  /tmp/mago.tar.gz" | sha256sum -c -; \
    mkdir -p /tmp/mago /out/usr/local/bin; \
    tar -xzf /tmp/mago.tar.gz -C /tmp/mago; \
    install -m 0755 "/tmp/mago/mago-${MAGO_VERSION}-x86_64-unknown-linux-musl/mago" /out/usr/local/bin/mago; \
    rm -rf /tmp/mago /tmp/mago.tar.gz

FROM ocaml/opam:ubuntu-${UBUNTU_VERSION}-ocaml-${OCAML_VERSION} AS tool-ocamlformat
ARG OCAMLFORMAT_VERSION
RUN set -eux; \
    opam repository set-url default https://opam.ocaml.org; \
    opam update -y; \
    opam install -y --confirm-level=unsafe-yes "ocamlformat.${OCAMLFORMAT_VERSION}"; \
    mkdir -p /home/opam/out; \
    install -m 0755 "$(opam var bin)/ocamlformat" /home/opam/out/ocamlformat

# ==============================================================================
# Final oracle-formatters environment image
# ==============================================================================

FROM swift:${SWIFT_VERSION}-resolute AS oracle-formatters
SHELL ["/bin/bash", "-o", "pipefail", "-c"]

ARG SWIFT_VERSION
ARG RUFF_VERSION
ARG OXFMT_VERSION
ARG CLANG_FORMAT_VERSION
ARG STYLUA_VERSION
ARG SCALAFMT_VERSION
ARG GJF_VERSION
ARG KTFMT_VERSION
ARG CSHARPIER_VERSION
ARG DART_VERSION
ARG RUBYFMT_VERSION
ARG SHFMT_VERSION
ARG MAGO_VERSION
ARG OCAMLFORMAT_VERSION

LABEL org.opencontainers.image.source="https://github.com/rust-codegen-group/sigil-stitch" \
      org.opencontainers.image.description="Prebuilt pinned oracle formatter environment for sigil-stitch" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0"

# hadolint ignore=DL3008
RUN export DEBIAN_FRONTEND=noninteractive \
    && apt-get -q update \
    && apt-get -q install -y --no-install-recommends \
        ca-certificates \
        curl \
        gcc \
        libicu78 \
        libssl3t64 \
        locales \
        python3 \
        tar \
        zstd \
    && echo "en_US.UTF-8 UTF-8" >> /etc/locale.gen \
    && locale-gen en_US.UTF-8 \
    && rm -rf /var/lib/apt/lists/*

COPY --from=rust-toolchain /usr/local/rustup /usr/local/rustup
COPY --from=rust-toolchain /usr/local/cargo /usr/local/cargo
COPY --from=go-toolchain /usr/local/go/bin/gofmt /usr/local/bin/gofmt
COPY --from=java-runtime /opt/java/openjdk /opt/java/openjdk
COPY --from=dotnet-runtime /usr/share/dotnet /usr/share/dotnet

COPY --from=tool-cargo-nextest /out/usr/local/bin/cargo-nextest /usr/local/bin/cargo-nextest
COPY --from=tool-ruff /out/usr/local/bin/ruff /usr/local/bin/ruff
COPY --from=tool-oxfmt /out/usr/local/bin/oxfmt /usr/local/bin/oxfmt
COPY --from=tool-clang-format /out/usr/local/bin/clang-format /usr/local/bin/clang-format
COPY --from=tool-stylua /out/usr/local/bin/stylua /usr/local/bin/stylua
COPY --from=tool-scalafmt /out/usr/local/bin/scalafmt /usr/local/bin/scalafmt
COPY --from=tool-google-java-format /out/opt/oracle /opt/oracle
COPY --from=tool-ktfmt /out/opt/oracle /opt/oracle
COPY --from=tool-csharpier /out/opt/oracle /opt/oracle
COPY --from=tool-dart /out/opt/oracle /opt/oracle
COPY --from=tool-rubyfmt /out/usr/local/bin/rubyfmt /usr/local/bin/rubyfmt
COPY --from=tool-shfmt /out/usr/local/bin/shfmt /usr/local/bin/shfmt
COPY --from=tool-mago /out/usr/local/bin/mago /usr/local/bin/mago
COPY --from=tool-ocamlformat /home/opam/out/ocamlformat /usr/local/bin/ocamlformat

RUN find /opt/java/openjdk/lib -name '*.so' -exec dirname '{}' ';' | sort -u > /etc/ld.so.conf.d/docker-openjdk.conf \
    && ldconfig \
    && ln -sf /opt/java/openjdk/bin/java /usr/local/bin/java \
    && ln -sf /usr/share/dotnet/dotnet /usr/local/bin/dotnet \
    && ln -sf "/opt/oracle/dart-${DART_VERSION}/dart-sdk/bin/dart" /usr/local/bin/dart

ENV LANG=en_US.UTF-8 \
    LANGUAGE=en_US:en \
    LC_ALL=en_US.UTF-8 \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    JAVA_HOME=/opt/java/openjdk \
    DOTNET_ROOT=/usr/share/dotnet \
    DOTNET_CLI_TELEMETRY_OPTOUT=1 \
    DOTNET_NOLOGO=1 \
    GOOGLE_JAVA_FORMAT_JAR="/opt/oracle/google-java-format-${GJF_VERSION}-all-deps.jar" \
    KTFMT_JAR="/opt/oracle/ktfmt-${KTFMT_VERSION}-with-dependencies.jar" \
    SIGIL_STYLUA_BIN=/usr/local/bin/stylua \
    SIGIL_SCALAFMT_BIN=/usr/local/bin/scalafmt \
    SIGIL_DOTNET_BIN=/usr/share/dotnet/dotnet \
    SIGIL_CSHARPIER_DLL="/opt/oracle/csharpier-${CSHARPIER_VERSION}/tools/net10.0/any/CSharpier.dll" \
    SIGIL_DART_BIN="/opt/oracle/dart-${DART_VERSION}/dart-sdk/bin/dart" \
    SIGIL_RUBYFMT_BIN=/usr/local/bin/rubyfmt \
    SIGIL_SHFMT_BIN=/usr/local/bin/shfmt \
    SIGIL_MAGO_BIN=/usr/local/bin/mago \
    SIGIL_OCAMLFORMAT_BIN=/usr/local/bin/ocamlformat \
    ORACLE_EXPECTED_SWIFT_VERSION="${SWIFT_VERSION}" \
    ORACLE_EXPECTED_RUFF_VERSION="${RUFF_VERSION}" \
    ORACLE_EXPECTED_OXFMT_VERSION="${OXFMT_VERSION}" \
    ORACLE_EXPECTED_CLANG_FORMAT_VERSION="${CLANG_FORMAT_VERSION}" \
    ORACLE_EXPECTED_STYLUA_VERSION="${STYLUA_VERSION}" \
    ORACLE_EXPECTED_SCALAFMT_VERSION="${SCALAFMT_VERSION}" \
    ORACLE_EXPECTED_CSHARPIER_VERSION="${CSHARPIER_VERSION}" \
    ORACLE_EXPECTED_DART_VERSION="${DART_VERSION}" \
    ORACLE_EXPECTED_RUBYFMT_VERSION="${RUBYFMT_VERSION}" \
    ORACLE_EXPECTED_SHFMT_VERSION="${SHFMT_VERSION}" \
    ORACLE_EXPECTED_MAGO_VERSION="${MAGO_VERSION}" \
    ORACLE_EXPECTED_OCAMLFORMAT_VERSION="${OCAMLFORMAT_VERSION}" \
    PATH="/usr/local/cargo/bin:/opt/java/openjdk/bin:/usr/share/dotnet:/opt/oracle/dart-${DART_VERSION}/dart-sdk/bin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"

COPY --chmod=0755 scripts/verify-oracle-env.sh /usr/local/bin/verify-oracle-env

RUN /usr/local/bin/verify-oracle-env
