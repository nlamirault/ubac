// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The snow measured near each station (issue #123): the depth of snow on the ground of the
//! sensors of three networks, next to the modelled one of the forecast.
//!
//! - [`meteo_france`], [`slf`] and [`arpa_lombardia`] read the answers of the networks: the
//!   nivo-meteorological network of Météo-France (Licence Ouverte 2.0), the IMIS network of SLF
//!   (CC BY 4.0) and the sensors of ARPA Lombardia (CC0 1.0). Why these three, and why not the
//!   others the issue names, is in `docs/reference/snow-measurement-sources.md`.
//! - [`links`] holds the sensors of each station, computed once from the catalogue
//!   (`make snow-sensors`) into `data/snow-sensors.json`, which the crate embeds: no page and no
//!   pass computes a distance.
//! - [`pass`] fetches the latest measures and stores them, in the format of [`stored`], in the
//!   R2 bucket of the forecasts: the Worker runs it from the Cron Triggers of the forecast pass,
//!   and `make snow-depths` from a developer machine.
//!
//! Target: Wasm (`wasm32-unknown-unknown`) and native, without any `cfg`: the binary, native
//! only, is in `src/main.rs`.

pub mod arpa_lombardia;
pub mod links;
pub mod meteo_france;
pub mod pass;
pub mod sensor;
pub mod slf;
pub mod stored;
pub mod time;

pub use pass::{PassReport, Services};
pub use sensor::{Network, Reading, Sensor, SensorId};

/// An answer of a network that is not what the crate reads.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    /// The list of the posts of Météo-France does not start with its header.
    #[error("the list of the posts starts with {0:?}, not with its header")]
    Header(String),
    /// A line of the list of the posts is not a post.
    #[error("line {line} of the list of the posts is not a post: {text:?}")]
    Row {
        /// Its number in the file, from 1.
        line: usize,
        /// Its text.
        text: String,
    },
    /// The header of a yearly file of Météo-France lacks a column the crate reads.
    #[error("the file has no column {0}")]
    MissingColumn(&'static str),
    /// A yearly file of Météo-France that is not a gzip-compressed text.
    #[error("the file is not a gzip-compressed text: {0}")]
    Gzip(String),
    /// An answer of SLF or of ARPA Lombardia that is not the JSON it documents.
    #[error("the answer is not the JSON expected: {0}")]
    Json(String),
}
