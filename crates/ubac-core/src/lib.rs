// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The shared types of Ubac: what the site, the generator of the domain files and the status
//! adapters all need, and nothing that does I/O.
//!
//! The crate opens no socket and no file, and reads no clock: a caller fetches, reads the time and
//! passes both in. The data files it holds are embedded at compile time with `include_str!`.
//!
//! - [`stations`]: a station, the embedded station file and the names of the countries.
//! - [`domain`]: the ski domain of a station, as a domain file of `data/domains` holds it.
//! - [`status`]: which lifts and pistes are open, and the trait a provider adapter implements.
//!
//! Target: Wasm (`wasm32-unknown-unknown`) and native, without any `cfg`.

pub mod domain;
pub mod stations;
pub mod status;
