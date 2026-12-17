// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The shared types of Ubac: what the site, the generator of the domain files and the status
//! adapters all need, and nothing that does I/O.
//!
//! The crate opens no socket and no file, and reads no clock: a caller fetches, reads the time and
//! passes both in. The data files it holds are embedded at compile time with `include_str!`.
//!
//! - [`lang`]: the languages of the site and their rules.
//! - [`stations`]: a station, the embedded station file and the names of the countries.
//! - [`domain`]: the ski domain of a station, as a domain file of `data/domains` holds it.
//! - [`status`]: which lifts and pistes are open, and the trait a provider adapter implements.
//! - [`USER_AGENT`]: how the project names itself to the services it calls.
//!
//! Target: Wasm (`wasm32-unknown-unknown`) and native, without any `cfg`.

pub mod domain;
pub mod lang;
pub mod stations;
pub mod status;

/// `User-Agent` of every request the project sends to another service: the name and version of
/// the project, then its address as the contact, `<client name>/<version> (<contact information>)`.
/// The Wikimedia User-Agent policy asks for this form and refuses a generic agent (read on
/// 2026-12-15). The site sends it to the services it calls, and the generator of the domain files
/// sends it to OpenSkiData.
///
/// It is a text only: this crate sends nothing. Every crate of the workspace has the version and
/// the repository of the workspace, so the text is the same wherever it is read from.
pub const USER_AGENT: &str = concat!(
    "ubac/",
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);
