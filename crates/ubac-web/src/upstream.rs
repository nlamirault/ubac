// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What the server needs to call another service or to read what was stored for it: the
//! addresses and the places kept in the state of the router, the HTTP client and the server log.
use crate::domain::DomainFiles;
use crate::forecast::ForecastFiles;
use crate::map::CARTO_STYLE;
use crate::summary::{COMMONS_ENDPOINT, WIKIPEDIA_ENDPOINT};
#[cfg(not(target_arch = "wasm32"))]
use core::time::Duration;
use std::sync::LazyLock;
use ubac_core::USER_AGENT;

pub(crate) static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let client = reqwest::Client::builder().user_agent(USER_AGENT);
    // Sur Workers, c'est la plateforme qui borne la durée des sous-requêtes.
    // The Wikipedia and Commons requests set their own timeout, on both targets.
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
    /// Address of the MediaWiki Action API of Wikipedia, where `{lang}` stands for the code of
    /// the language asked.
    pub(crate) wikipedia_endpoint: String,
    /// Address of the MediaWiki Action API of Wikimedia Commons, where the photo of the article
    /// of a summary is described.
    pub(crate) commons_endpoint: String,
    /// Where the domain file of a station without an embedded file is read from.
    pub(crate) domains: DomainFiles,
    /// Where the forecasts a scheduled pass stored are read from.
    pub(crate) forecasts: ForecastFiles,
}

/// An address where nothing listens: a call fails at once and never leaves the machine.
const NOWHERE: &str = "http://127.0.0.1:1/not-called";

impl Upstream {
    /// No service at all: every call to another service fails at once, and no forecast is
    /// stored. For the tests, which must not reach another host.
    pub(crate) fn offline() -> Self {
        Self {
            carto_key: String::new(),
            maptiler_key: String::new(),
            style_endpoint: NOWHERE.to_owned(),
            wikipedia_endpoint: NOWHERE.to_owned(),
            commons_endpoint: NOWHERE.to_owned(),
            domains: DomainFiles::Embedded,
            forecasts: ForecastFiles::Nowhere,
        }
    }

    /// The public services the site calls, with `keys` for the map style. The domain files and
    /// the forecasts are read from nowhere: the caller says where they are kept.
    pub(crate) fn public(keys: &Keys) -> Self {
        Self {
            carto_key: keys.carto.trim().to_owned(),
            maptiler_key: keys.maptiler.trim().to_owned(),
            style_endpoint: CARTO_STYLE.to_owned(),
            wikipedia_endpoint: WIKIPEDIA_ENDPOINT.to_owned(),
            commons_endpoint: COMMONS_ENDPOINT.to_owned(),
            domains: DomainFiles::Embedded,
            forecasts: ForecastFiles::Nowhere,
        }
    }
}
