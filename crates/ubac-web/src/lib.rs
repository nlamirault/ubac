// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ubac : stations de ski, cartes des pistes et bulletin neige à partir de données ouvertes.
//!
//! Le même routeur sert deux cibles : le binaire local (`src/main.rs`) et le Worker Cloudflare,
//! compilé en WebAssembly (point d'entrée `fetch` dans `src/worker.rs`). The Worker also has a
//! `scheduled` entry point, which fetches the forecasts the routes read.
//!
//! This file holds the router, the only public item of the crate besides its offline twin for the
//! tests.
//! Each concern of the site has its module: the handlers of a route live with the code they serve.
mod assets;
mod avalanche;
mod cache;
mod domain;
mod forecast;
mod format;
mod i18n;
mod legacy;
mod map;
// The measure pass the scheduled handler of the Worker runs after the forecast pass.
#[cfg(target_arch = "wasm32")]
mod measure_pass;
mod pages;
mod security;
mod summary;
// The Cron Triggers: read by the scheduled handler of the Worker, and checked by the tests.
#[cfg(any(target_arch = "wasm32", test))]
mod triggers;
mod upstream;
#[cfg(target_arch = "wasm32")]
mod worker;

#[cfg(test)]
mod router_tests;

use crate::assets::{
    PREVIEW_IMAGE_PATH, common_script, contour_script, country_script, favicon, logo, map_script,
    maplibre_script, maplibre_style, maplibre_worker, police, preview_image, station_script, style,
};
use crate::cache::no_store_by_default;
pub use crate::domain::DomainFiles;
use crate::domain::ski_domain;
pub use crate::forecast::ForecastFiles;
use crate::forecast::{api, api_country, meteo};
use crate::map::{map_style, pistes};
use crate::pages::{
    about, accueil, fiche, full_map, full_map_day, full_map_measure, language_root, pays,
    pays_jour, pays_mesure, root, search, sitemap,
};
use crate::security::security_headers;
use crate::summary::{summary, summary_in};
pub use crate::upstream::Keys;
use crate::upstream::{Upstream, journal};
use axum::{Router, routing::get};
use std::sync::Once;

/// Routes of the site, without a stored forecast and with the embedded domain files alone:
/// see [`router_with_files`]. `keys` come from `CARTO_KEY` and `MAPTILER_KEY`: environment variables
/// locally, Worker secrets on Cloudflare. Both are optional and only the /map/style.json relay
/// uses them. The Carto key never leaves the server; the MapTiler key is written into the style,
/// because the browser loads the satellite tiles with it.
pub fn routeur(keys: &Keys) -> Router {
    router_with(Upstream::public(keys))
}

/// The routes of [`routeur`], which read what is kept out of the binary from an R2 bucket of
/// the Worker, or from a directory for the local server: `domains` holds the domain file of a
/// station without an embedded one, which only /api/domain/{slug} reads for the map, and
/// `forecasts` what the last forecast pass stored.
pub fn router_with_files(keys: &Keys, domains: DomainFiles, forecasts: ForecastFiles) -> Router {
    router_with(Upstream {
        domains,
        forecasts,
        ..Upstream::public(keys)
    })
}

/// The routes of [`routeur`] with every other service at an address where nothing listens and
/// no stored forecast: a page is then written without its forecast, and no request leaves the
/// machine. For the tests of `tests/`, which read the pages and must not reach Wikipedia.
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
    // The pages are under their language, /{lang}/…, with English paths. The API and the files
    // have no language: their answers are the same for every visitor, but for the summary of a
    // station, whose language is the last segment of its path.
    let site = Router::new()
        .route("/", get(root))
        .route("/{lang}", get(language_root))
        .route("/{lang}/", get(accueil))
        .route("/{lang}/about", get(about))
        .route("/{lang}/search", get(search))
        .route("/{lang}/country/{code}", get(pays))
        .route("/{lang}/country/{code}/{measure}", get(pays_mesure))
        .route("/{lang}/country/{code}/{measure}/{day}", get(pays_jour))
        .route("/{lang}/resort/{slug}", get(fiche))
        .route("/{lang}/map", get(full_map))
        .route("/{lang}/map/{measure}", get(full_map_measure))
        .route("/{lang}/map/{measure}/{day}", get(full_map_day))
        .route("/style.css", get(style))
        .route("/common.js", get(common_script))
        .route("/country.js", get(country_script))
        .route("/station.js", get(station_script))
        .route("/map.js", get(map_script))
        .route("/maplibre-gl-csp-5.24.2.js", get(maplibre_script))
        .route("/maplibre-gl-csp-worker-5.24.2.js", get(maplibre_worker))
        .route("/maplibre-contour-0.2.0.js", get(contour_script))
        .route("/maplibre-gl-5.24.2.css", get(maplibre_style))
        .route("/logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route(PREVIEW_IMAGE_PATH, get(preview_image))
        // For search engines. /robots.txt is left to Cloudflare, which answers it with its
        // Content Signals Policy while the site serves none: see docs/reference/routes.md.
        .route("/sitemap.xml", get(sitemap))
        .route("/fonts/{fichier}", get(police))
        .route("/api/stations", get(api))
        .route("/api/stations/{code}", get(api_country))
        .route("/api/forecast/{slug}", get(meteo))
        .route("/api/domain/{slug}", get(ski_domain))
        .route("/api/summary/{slug}", get(summary))
        .route("/api/summary/{slug}/{lang}", get(summary_in))
        .route("/pistes/{z}/{x}/{y}", get(pistes))
        .route("/map/style.json", get(map_style));
    // The addresses of before the languages: each one redirects for good.
    legacy::routes()
        .into_iter()
        .fold(site, |site, (path, route)| site.route(path, route))
        .layer(axum::middleware::map_response(no_store_by_default))
        .layer(axum::middleware::map_response(security_headers))
        .with_state(upstream)
}
