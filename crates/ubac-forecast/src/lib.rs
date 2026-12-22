// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The forecasts of Ubac, fetched on a schedule and never on a page view.
//!
//! Open-Meteo counts every location of a request as an API call, and its free tier allows 600
//! of them a minute, 5 000 an hour and 10 000 a day. A site that asks on a page view spends
//! that quota with its traffic. Here a *pass* asks for every station at once and stores the
//! answers; the site reads what was stored. The cost is then stations × passes a day, whatever
//! the traffic: the small resorts are asked by one pass a day only ([`Asked`]).
//!
//! - [`open_meteo`]: the query, the URL of a request and the types of an answer.
//! - [`Altitudes`]: the altitudes a station is asked its forecast for.
//! - [`Asked`]: the stations a pass asks, and [`is_small_resort`].
//! - [`Bulletins`] and [`StationWeather`]: the stored format, which the site reads back.
//! - [`pass`]: one pass over every station, and [`Services`], what it needs from outside.
//!
//! The library does no I/O. [`Services`] gives a pass the network, the place its answers are
//! stored in, the wait between two requests and the clock: the Worker implements it with its
//! R2 bucket for its Cron Triggers, and the binary of this crate (`make forecasts`) with a
//! directory. A test implements it in memory and never waits.
//!
//! Target: Wasm (`wasm32-unknown-unknown`) and native, without any `cfg` in the library.

mod altitudes;
mod asked;
mod bulletins;
pub mod open_meteo;
pub mod pass;
mod station;

pub use crate::altitudes::{Altitudes, Level, MIN_ALTITUDE_SPAN_M};
pub use crate::asked::{Asked, SMALL_RESORT_KM, is_small_resort};
pub use crate::bulletins::{
    BULLETINS_KEY, BULLETINS_VERSION, Bulletins, BulletinsError, DatedDays, Jour, StationDays,
};
pub use crate::pass::{PassError, PassReport, Services, Target};
pub use crate::station::{LevelForecast, STATION_WEATHER_VERSION, StationWeather, station_key};
