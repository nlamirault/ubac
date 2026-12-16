#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
# SPDX-License-Identifier: Apache-2.0

# Builds the Cloudflare Worker: the `build.command` of wrangler.jsonc.
#
# The Workers Builds image has no Rust toolchain, and wrangler runs this command in every step
# that needs the Worker (build, deploy, preview), each in its own shell. So the script brings its
# own toolchain: it loads the cargo environment when there is one and installs rustup when
# `cargo` is still missing. The toolchain itself comes from rust-toolchain.toml, at the root of the
# repository: rustup finds it from any directory under it.
#
# The Worker is the library of crates/ubac-web. worker-build reads the Cargo.toml of the directory
# it runs in, which must be a package and not the virtual manifest of the root, and writes build/
# there: wrangler.jsonc names crates/ubac-web/build/index.js. So the script moves to the crate,
# wherever it is called from.

set -euo pipefail

CARGO_ENV="${CARGO_HOME:-${HOME}/.cargo}/env"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE_DIR="${SCRIPT_DIR}/../crates/ubac-web"

# Puts cargo on the PATH when rustup is installed but this shell has not loaded it.
load_cargo_env() {
  if [[ -f "${CARGO_ENV}" ]]; then
    # shellcheck source=/dev/null
    . "${CARGO_ENV}"
  fi
}

load_cargo_env
if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo not found: installing rustup"
  # No default toolchain: the next step installs the one rust-toolchain.toml names, and a
  # default one would be a second download that nothing uses.
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
    sh -s -- -y --profile minimal --default-toolchain none
  load_cargo_env
fi

cd "${CRATE_DIR}"

# Without an argument, rustup installs the channel, the wasm32 target and the components of
# rust-toolchain.toml, and does nothing when they are already there (rustup 1.28 or later).
# A toolchain that does not come from rustup (a distribution package) ignores that file and
# manages its own targets.
if command -v rustup >/dev/null 2>&1; then
  rustup toolchain install
fi

cargo install -q "worker-build@^0.9"
worker-build --release
