// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The addresses of before the languages, when the site was in French only and its paths were
//! French words. Each one answers a permanent redirect to its address of today, in French for a
//! page: existing links and search results keep working. Nothing else is served here.
//!
//! An old address that named nothing (an unknown country, measure, day or slug) still answers
//! 404, and never a redirect to an address that would.
use crate::cache::{CACHE_DAY, cached};
use crate::i18n::Lang;
use crate::pages::{Choice, country_path, localized};
use crate::upstream::Upstream;
use axum::{
    extract::Path,
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
    routing::{MethodRouter, get},
};
use ubac_core::stations::{slug_ancienne_position, station_par_slug, stations_in_country};

/// The language of the old addresses: the only one the site had.
const LANG: Lang = Lang::Fr;

/// A permanent redirect to `address`, kept a day as every permanent redirect of the site.
fn moved(address: &str) -> Response {
    cached(CACHE_DAY, Redirect::permanent(address)).into_response()
}

/// /a-propos, now /fr/about.
async fn about() -> Response {
    moved(&localized(LANG, "/about"))
}

/// The address of today of the view of a country an old path named, where the measures had
/// French names. A country page shows today only (issue #137): every view of a country leads at
/// once to its page, /pays/FR/sol/2 to /fr/country/fr, and never through the redirect of
/// /fr/country/fr/ground/2. A measure or a day the old path did not know is still not found.
fn country_view(code: &str, measure: Option<&str>, day: Option<&str>) -> Response {
    let stations = stations_in_country(code);
    match (stations.first(), Choice::parse_legacy(measure, day)) {
        (Some(first), Some(_)) => moved(&localized(LANG, &country_path(&first.pays))),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// /pays/{code}, now /fr/country/{code}.
async fn country(Path(code): Path<String>) -> Response {
    country_view(&code, None, None)
}

/// /pays/{code}/{measure}, now /fr/country/{code}.
async fn country_measure(Path((code, measure)): Path<(String, String)>) -> Response {
    country_view(&code, Some(&measure), None)
}

/// /pays/{code}/{measure}/{day}, now /fr/country/{code}.
async fn country_day(Path((code, measure, day)): Path<(String, String, String)>) -> Response {
    country_view(&code, Some(&measure), Some(&day))
}

/// /station/{slug}, now /fr/resort/{slug}. The still older numeric address, /station/{n}, leads
/// at once to the slug it named.
async fn station(Path(slug): Path<String>) -> Response {
    let known = station_par_slug(&slug)
        .map(|station| station.slug.as_str())
        .or_else(|| slug_ancienne_position(&slug));
    match known {
        Some(slug) => moved(&localized(LANG, &format!("/resort/{slug}"))),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// An old route of the API for one station, now under the English name `route`.
fn api(route: &str, slug: &str) -> Response {
    match station_par_slug(slug) {
        Some(station) => moved(&format!("/api/{route}/{}", station.slug)),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// /api/meteo/{slug}, now /api/forecast/{slug}.
async fn forecast(Path(slug): Path<String>) -> Response {
    api("forecast", &slug)
}

/// /api/pistes/{slug}, now /api/domain/{slug}.
async fn domain(Path(slug): Path<String>) -> Response {
    api("domain", &slug)
}

/// /api/resume/{slug}, now /api/summary/{slug}.
async fn summary(Path(slug): Path<String>) -> Response {
    api("summary", &slug)
}

/// /commun.js, now /common.js: a page a browser kept may still ask for the old name.
async fn common_script() -> Response {
    moved("/common.js")
}

/// Every old address of the site, with the handler that redirects it. The router serves this
/// list and nothing else of before the languages; `router_tests` holds an address of today for
/// each of its paths.
pub(crate) fn routes() -> Vec<(&'static str, MethodRouter<Upstream>)> {
    vec![
        ("/a-propos", get(about)),
        ("/pays/{code}", get(country)),
        ("/pays/{code}/{measure}", get(country_measure)),
        ("/pays/{code}/{measure}/{day}", get(country_day)),
        ("/station/{slug}", get(station)),
        ("/api/meteo/{slug}", get(forecast)),
        ("/api/pistes/{slug}", get(domain)),
        ("/api/resume/{slug}", get(summary)),
        ("/commun.js", get(common_script)),
    ]
}
