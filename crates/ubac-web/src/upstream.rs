// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What the server needs to call another service: the addresses kept in the state of the router,
//! the HTTP client, the clock that dates an answer and the server log.
use crate::domain::DomainFiles;
use crate::forecast::FORECAST_ENDPOINT;
use crate::map::CARTO_STYLE;
use crate::summary::WIKIPEDIA_ENDPOINT;
#[cfg(not(target_arch = "wasm32"))]
use core::time::Duration;
use std::sync::LazyLock;
use ubac_core::USER_AGENT;
use ubac_core::status::Timestamp;

pub(crate) static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let client = reqwest::Client::builder().user_agent(USER_AGENT);
    // Sur Workers, c'est la plateforme qui borne la durée des sous-requêtes.
    // The Wikipedia requests set their own timeout, on both targets.
    #[cfg(not(target_arch = "wasm32"))]
    let client = client.timeout(Duration::from_secs(15));
    client.build().expect("client HTTP")
});

/// Server log: stderr locally, the Worker console on Cloudflare.
pub(crate) fn journal(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    worker::console_error!("{message}");
}

/// What tells the time to the code that dates an answer of another service. It is a value of
/// the state of the router, never a call to the system: a test gives its own, and no test waits.
pub(crate) type Clock = fn() -> Timestamp;

/// The time of the machine: the system clock locally.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn system_clock() -> Timestamp {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Timestamp(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
}

/// The time of the machine: `Date.now()` on Cloudflare, where `std::time` has no clock. In a
/// Worker "`Date.now()` returns the time of the last I/O. It does not advance during code
/// execution" (developers.cloudflare.com, Workers, "Security model", read on 2026-12-17): read
/// once a forecast is received, it is the time that answer came.
#[cfg(target_arch = "wasm32")]
pub(crate) fn system_clock() -> Timestamp {
    Timestamp(worker::Date::now().as_millis())
}

/// The optional keys of the site, each one empty when there is none. They are named fields, not
/// two strings in a row: the two keys do not have the same secrecy, and must never be swapped.
#[derive(Clone, Default)]
pub struct Keys {
    /// `CARTO_KEY`, the key of the Carto style. It never leaves the server.
    pub carto: String,
    /// `MAPTILER_KEY`, the key of the MapTiler satellite tiles. The browser needs it to load the
    /// tiles, so it is written into the map style: MapTiler restricts it by HTTP origin.
    pub maptiler: String,
}

/// What the handlers that call another service read from the state of the router.
#[derive(Clone)]
pub(crate) struct Upstream {
    /// Key of the Carto style, empty when there is none.
    pub(crate) carto_key: String,
    /// Key of the MapTiler satellite tiles, empty when there is none.
    pub(crate) maptiler_key: String,
    /// Address of the Carto style.
    pub(crate) style_endpoint: String,
    /// Address of the Open-Meteo forecast API.
    pub(crate) forecast_endpoint: String,
    /// Address of the MediaWiki Action API of Wikipedia, where `{lang}` stands for the code of
    /// the language asked.
    pub(crate) wikipedia_endpoint: String,
    /// The clock that dates a forecast when it is received.
    pub(crate) clock: Clock,
    /// Where the domain file of a station without an embedded file is read from.
    pub(crate) domains: DomainFiles,
}

/// An address where nothing listens: a call fails at once and never leaves the machine.
const NOWHERE: &str = "http://127.0.0.1:1/not-called";

impl Upstream {
    /// No service at all: every call to another service fails at once. For the tests, which
    /// must not reach another host.
    pub(crate) fn offline() -> Self {
        Self {
            carto_key: String::new(),
            maptiler_key: String::new(),
            style_endpoint: NOWHERE.to_owned(),
            forecast_endpoint: NOWHERE.to_owned(),
            wikipedia_endpoint: NOWHERE.to_owned(),
            clock: system_clock,
            domains: DomainFiles::Embedded,
        }
    }

    /// The public services the site calls, with `keys` for the map style.
    pub(crate) fn public(keys: &Keys) -> Self {
        Self {
            carto_key: keys.carto.trim().to_owned(),
            maptiler_key: keys.maptiler.trim().to_owned(),
            style_endpoint: CARTO_STYLE.to_owned(),
            forecast_endpoint: FORECAST_ENDPOINT.to_owned(),
            wikipedia_endpoint: WIKIPEDIA_ENDPOINT.to_owned(),
            clock: system_clock,
            domains: DomainFiles::Embedded,
        }
    }
}
