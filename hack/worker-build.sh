#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
# SPDX-License-Identifier: Apache-2.0

# Builds the Cloudflare Worker: the `build.command` of wrangler.jsonc.
#
# The Workers Builds image has no Rust toolchain, and wrangler runs this command in every step
# that needs the Worker (build, deploy, preview), each in its own shell. So the script brings its
# own toolchain: it loads the cargo environment when there is one and installs rustup when
# `cargo` is still missing. On a machine that already has Rust it only builds.

set -euo pipefail

CARGO_ENV="${CARGO_HOME:-${HOME}/.cargo}/env"

# Puts cargo on the PATH when rustup is installed but this shell has not loaded it.
load_cargo_env() {
  if [[ -f "${CARGO_ENV}" ]]; then
    # shellcheck source=/dev/null
    . "${CARGO_ENV}"
  fi
}

load_cargo_env
if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo not found: installing the Rust toolchain with rustup"
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
  load_cargo_env
fi

# A toolchain that does not come from rustup (a distribution package) manages its own targets.
if command -v rustup >/dev/null 2>&1; then
  rustup target add wasm32-unknown-unknown
fi

cargo install -q "worker-build@^0.9"
worker-build --release
