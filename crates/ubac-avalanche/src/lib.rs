// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The avalanche danger level of the day, on the European scale of EAWS, for the stations whose
//! avalanche service the site may read.
//!
//! A level is one figure per area and per day. A *pass* fetches the bulletin of each source and
//! stores its ratings next to the forecasts; a page reads what was stored, and finds the area of
//! its station in a file written at build time. Neither the area nor the level is fetched or
//! computed on a page view.
//!
//! - [`Level`]: the five levels of the scale.
//! - [`Source`]: the services read, where their bulletin is and the credit they ask.
//! - [`Ratings`]: the stored format, the rating of each micro-region of a bulletin.
//! - [`pass`]: one pass over the sources, with the [`ubac_forecast::Services`] of the forecast
//!   pass.
//! - [`areas`]: the micro-region of each station, from `data/avalanche-areas.json`.
//! - [`shapes`]: the shapes of the micro-regions, from which `make avalanche-areas` writes that
//!   file.
//!
//! The library does no I/O. Target: Wasm (`wasm32-unknown-unknown`) and native, without any
//! `cfg` in the library.

pub mod areas;
mod caaml;
mod level;
pub mod pass;
mod ratings;
pub mod shapes;
mod source;
mod time;

pub use crate::caaml::CaamlError;
pub use crate::level::Level;
pub use crate::ratings::{RATINGS_VERSION, Ratings, RegionRating};
pub use crate::source::Source;
pub use crate::time::{InvalidTime, parse_time};
