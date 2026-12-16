// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What the server needs to call another service: the addresses kept in the state of the router,
//! the HTTP client and the server log.
use crate::forecast::FORECAST_ENDPOINT;
use crate::map::CARTO_STYLE;
use crate::summary::WIKIPEDIA_ENDPOINT;
#[cfg(not(target_arch = "wasm32"))]
use core::time::Duration;
use std::sync::LazyLock;

/// `User-Agent` of every request to another service: the name and version of the project, then
/// its address as the contact, `<client name>/<version> (<contact information>)`. The Wikimedia
/// User-Agent policy asks for this form and refuses a generic agent (read on 2026-12-15). The
/// generator of the domain files sends it to OpenSkiData too.
pub(crate) const USER_AGENT: &str = concat!(
    "ubac/",
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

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
    /// Address of the MediaWiki Action API of Wikipedia.
    pub(crate) wikipedia_endpoint: String,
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
        }
    }
}
