// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ubac : stations de ski, cartes des pistes et bulletin neige à partir de données ouvertes.
//!
//! Le même routeur sert deux cibles : le binaire local (`src/main.rs`) et le Worker Cloudflare,
//! compilé en WebAssembly (point d'entrée `fetch` dans `src/worker.rs`).
//!
//! This file holds the router, the only public item of the crate besides its offline twin for the
//! tests and the generator of the domain files (`openskidata`), which the Worker does not hold.
//! Each concern of the site has its module: the handlers of a route live with the code they serve.
mod assets;
mod cache;
mod domain;
mod forecast;
mod format;
mod map;
/// The generator of the domain files, for `examples/generate_domains.rs`: not a part of the site.
#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod openskidata;
mod pages;
mod security;
mod summary;
mod upstream;
#[cfg(target_arch = "wasm32")]
mod worker;

#[cfg(test)]
mod router_tests;

use crate::assets::{
    commun, country_script, favicon, logo, maplibre_script, maplibre_style, maplibre_worker,
    police, station_script, style,
};
use crate::cache::no_store_by_default;
use crate::domain::ski_domain;
use crate::forecast::{api, api_country, meteo};
use crate::map::{map_style, pistes};
use crate::pages::{about, accueil, fiche, pays, pays_jour, pays_mesure};
use crate::security::security_headers;
use crate::summary::summary;
pub use crate::upstream::Keys;
use crate::upstream::{Upstream, journal};
use axum::{Router, routing::get};
use std::sync::Once;

/// Routes of the site. `keys` come from `CARTO_KEY` and `MAPTILER_KEY`: environment variables
/// locally, Worker secrets on Cloudflare. Both are optional and only the /map/style.json relay
/// uses them. The Carto key never leaves the server; the MapTiler key is written into the style,
/// because the browser loads the satellite tiles with it.
pub fn routeur(keys: &Keys) -> Router {
    router_with(Upstream::public(keys))
}

/// The routes of [`routeur`] with every other service at an address where nothing listens: a
/// page is then written without its forecast, and no request leaves the machine. For the tests
/// of `tests/`, which read the pages and must not reach Open-Meteo or Wikipedia.
#[doc(hidden)]
pub fn offline_router() -> Router {
    router_with(Upstream::offline())
}

/// Makes sure the missing Carto key is logged only once.
static CARTO_KEY_MISSING: Once = Once::new();

/// Makes sure the missing MapTiler key is logged only once.
static MAPTILER_KEY_MISSING: Once = Once::new();

/// The routes of [`routeur`], which call the services of `upstream`: the public ones for the
/// site, local stand-ins for the tests.
fn router_with(upstream: Upstream) -> Router {
    if upstream.carto_key.is_empty() {
        CARTO_KEY_MISSING.call_once(|| {
            journal("CARTO_KEY is missing or empty: the Carto style is requested without a key");
        });
    }
    if upstream.maptiler_key.is_empty() {
        MAPTILER_KEY_MISSING.call_once(|| {
            journal("MAPTILER_KEY is missing or empty: the map has no satellite imagery");
        });
    }
    Router::new()
        .route("/", get(accueil))
        .route("/a-propos", get(about))
        .route("/pays/{code}", get(pays))
        .route("/pays/{code}/{measure}", get(pays_mesure))
        .route("/pays/{code}/{measure}/{day}", get(pays_jour))
        .route("/station/{slug}", get(fiche))
        .route("/style.css", get(style))
        .route("/commun.js", get(commun))
        .route("/country.js", get(country_script))
        .route("/station.js", get(station_script))
        .route("/maplibre-gl-csp-4.7.1.js", get(maplibre_script))
        .route("/maplibre-gl-csp-worker-4.7.1.js", get(maplibre_worker))
        .route("/maplibre-gl-4.7.1.css", get(maplibre_style))
        .route("/logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/fonts/{fichier}", get(police))
        .route("/api/stations", get(api))
        .route("/api/stations/{code}", get(api_country))
        .route("/api/meteo/{slug}", get(meteo))
        .route("/api/pistes/{slug}", get(ski_domain))
        .route("/api/resume/{slug}", get(summary))
        .route("/pistes/{z}/{x}/{y}", get(pistes))
        .route("/map/style.json", get(map_style))
        .layer(axum::middleware::map_response(no_store_by_default))
        .layer(axum::middleware::map_response(security_headers))
        .with_state(upstream)
}
