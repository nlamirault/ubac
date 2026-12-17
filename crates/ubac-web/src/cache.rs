// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The `Cache-Control` of every answer, and the cache of the Worker in front of the router.
#[cfg(target_arch = "wasm32")]
use crate::security::set_security_headers;
#[cfg(target_arch = "wasm32")]
use crate::upstream::journal;
#[cfg(target_arch = "wasm32")]
use crate::{Keys, routeur};
#[cfg(target_arch = "wasm32")]
use axum::http::{HeaderMap, StatusCode};
use axum::{
    http::{HeaderValue, Uri, header},
    response::Response,
};
use serde::Serialize;

/// `Cache-Control` of the forecasts. Open-Meteo updates most of its models "Every hour" and the
/// others every 3 to 12 hours (open-meteo.com/en/docs, "Data Sources", read on 2026-12-15): half
/// an hour keeps a bulletin close to the latest run and well under the 10 000 calls a day of the
/// free tier.
pub(crate) const CACHE_FORECAST: &str = "public, max-age=1800";

/// `Cache-Control` of the bulletins of every station, /api/stations and /api/stations/{code}.
/// One answer holds every station of the site, and Open-Meteo counts each location as a call:
/// with the 244 stations of 2026-12-17, an hour is 5 856 calls a day at most, where the half
/// hour of [`CACHE_FORECAST`] would be 11 712, above the 10 000 of the free tier.
pub(crate) const CACHE_BULLETINS: &str = "public, max-age=3600";

/// `Cache-Control` of the pages, the style sheet, the shared script and the script of each page.
/// They share one short lifetime because a page calls functions of the script: a fresh page must
/// not run long with a stale script. A page also holds the figures of the forecast: five minutes
/// in a browser, on top of the half hour of [`CACHE_FORECAST`] in the Worker, keep it close to
/// the latest run. A station page prints the time its forecast was fetched, which is stored with
/// the forecast: the time a visitor reads is true however old the page is, and is at most 35
/// minutes old. A page that lacks a block because another service failed is sent with
/// [`CACHE_NONE`] instead: the next request asks again.
pub(crate) const CACHE_SITE: &str = "public, max-age=300";

/// `Cache-Control` of what changes rarely: the logos, the piste tiles, the map style (Carto sends
/// `public, max-age=86400` with it, read on 2026-12-15), with or without its satellite source,
/// the permanent redirects and the pistes of a station, which change with a deployment only.
pub(crate) const CACHE_DAY: &str = "public, max-age=86400";

/// `Cache-Control` of the summary of a station. The introduction of a Wikipedia article changes
/// rarely: a week keeps the calls to Wikipedia to a few per station and per week, and a
/// correction made in Wikipedia shows within a week. The Worker stores the answer for the same
/// time: `cache.put` follows this `max-age`.
pub(crate) const CACHE_WEEK: &str = "public, max-age=604800";

/// `Cache-Control` of a file whose address holds its version, the fonts and MapLibre: a new version
/// has a new address, so the browser may keep the file a year without asking again.
pub(crate) const CACHE_YEAR: &str = "public, max-age=31536000, immutable";

/// `Cache-Control` of every answer that sets none: errors, unknown addresses and refused paths.
pub(crate) const CACHE_NONE: &str = "no-store";

/// An answer and its `Cache-Control` header.
pub(crate) type Cached<T> = ([(header::HeaderName, &'static str); 1], T);

/// `answer`, sent with `cache_control` as its `Cache-Control` header.
pub(crate) fn cached<T>(cache_control: &'static str, answer: T) -> Cached<T> {
    ([(header::CACHE_CONTROL, cache_control)], answer)
}

/// Gives `Cache-Control: no-store` to an answer that has no `Cache-Control` header: every handler
/// sets its own on success, so what is left is an error, an unknown address or a refused path.
/// None of those may be kept, least of all a 502 that the next request can turn into an answer.
pub(crate) async fn no_store_by_default(mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static(CACHE_NONE));
    response
}

/// Header that tells whether the Worker answered from its cache (`hit`) or asked upstream
/// (`miss`). It is absent from the routes the Worker does not cache and from the local server.
#[cfg(target_arch = "wasm32")]
const CACHE_STATUS: &str = "x-ubac-cache";

/// Key of a request in the cache of the Worker, when its answer is one the Worker stores: the
/// forecasts and the summary of a station, the piste tiles and the map style, the routes that
/// call another service. A station is named by its slug, in the path: nothing the answer depends
/// on is in a query string. The pages and the embedded files are not stored, and so neither are
/// the pistes of a station (/api/domain/), which the Worker reads from an embedded file. A
/// page is written from the stored answers of these routes ([`stored_text`]), which costs little
/// more than reading a stored page would, and it holds the origin of its request; the day and
/// the measure of a country page are in its path, never in a query string.
///
/// The key is the public address without its query string. No route reads a query string, so
/// `?n=1`, `?n=2`… cannot be used to go around the cache and spend the Open-Meteo quota or the
/// patience of Wikipedia. The key holds the host, so two domains of the Worker never share an
/// entry, and it never holds the Carto key, which only appears in the upstream URL of the map
/// style.
///
/// The stored map style holds the MapTiler key when there is one. That key is public, and the same
/// for every visitor of a host, so one entry serves them all. A new `MAPTILER_KEY` only reaches a
/// visitor once the stored style is a day old, and then once the copy of their browser is: the old
/// key has to stay valid for two days after a rotation.
/// `None` for the other routes and for a URI without scheme and host.
///
/// A page is in one language, and its path starts with it: the browsers and the proxies that
/// keep a page do so under its whole address, so two languages never share an entry. The one
/// stored answer that is written in a language, the summary of a station, has it in its path
/// too (/api/summary/{slug}/{lang}).
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn cache_key(uri: &Uri) -> Option<String> {
    let path = uri.path();
    let upstream_api = path.starts_with("/api/")
        && !EMBEDDED_OR_MOVED
            .iter()
            .any(|route| path.starts_with(route));
    let stored = upstream_api || path.starts_with("/pistes/") || path == "/map/style.json";
    if !stored {
        return None;
    }
    route_key(uri, path)
}

/// The /api/ routes the Worker does not store: the pistes of a station, read from an embedded
/// file, and the routes of before the English paths, which only redirect.
#[cfg(any(target_arch = "wasm32", test))]
const EMBEDDED_OR_MOVED: [&str; 4] = [
    "/api/domain/",
    "/api/meteo/",
    "/api/pistes/",
    "/api/resume/",
];

/// Key of the route `path` in the cache of the Worker, on the site `uri` was asked from: the
/// public address of the route, as [`cache_key`] writes it. A page handler names with it the
/// /api/ route whose stored answer holds its data. `None` for a URI without scheme and host, as
/// on the local server, which has no cache.
pub(crate) fn route_key(uri: &Uri, path: &str) -> Option<String> {
    Some(format!(
        "{}://{}{path}",
        uri.scheme_str()?,
        uri.authority()?
    ))
}

/// Body of the answer the Worker stores under `key`, if there is one. The pages read their data
/// here: the forecasts and the summary they show are the stored answers of the /api/ routes, so a
/// page view asks no other service while those answers are fresh. `None` without a key, on a
/// miss and when the cache fails, which is logged: the caller then asks the service itself.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn stored_text(key: Option<&str>) -> Option<String> {
    let key = key?;
    let stored = match worker::Cache::default().get(key, false).await {
        Ok(stored) => stored,
        Err(e) => {
            journal(&format!("cache read {key}: {e}"));
            None
        }
    };
    match stored?.text().await {
        Ok(text) => Some(text),
        Err(e) => {
            journal(&format!("cache read {key}: {e}"));
            None
        }
    }
}

/// The local server has no cache: nothing is ever stored.
#[cfg(not(any(target_arch = "wasm32", test)))]
pub(crate) async fn stored_text(_key: Option<&str>) -> Option<String> {
    None
}

/// What the tests store in place of the cache of the Worker, by key. A request sent to the
/// router has no scheme and no host, so no key: only a test that names a key of its own reads
/// or writes here, and two tests never share a key.
#[cfg(test)]
static TEST_STORE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, String>>,
> = std::sync::LazyLock::new(Default::default);

/// In the tests, the body [`store_json`] kept under `key`, so a test can read a value "later"
/// as the Worker would, without a Worker.
#[cfg(test)]
pub(crate) async fn stored_text(key: Option<&str>) -> Option<String> {
    TEST_STORE
        .lock()
        .expect("should lock the test store")
        .get(key?)
        .cloned()
}

/// Stores `value` under `key` as the JSON answer of an /api/ route, for the lifetime
/// `cache_control` gives: the entry is the one [`through_cache`] writes for that route, with its
/// `Content-Type` and its `Cache-Control`, so the route and the pages share it. The entry is
/// written before the page leaves, which a page only pays on a miss. A failure is logged and
/// nothing else happens: the cache is never needed to answer.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn store_json<T: Serialize>(
    key: Option<&str>,
    cache_control: &'static str,
    value: &T,
) {
    let Some(key) = key else {
        return;
    };
    let written = async {
        let body = serde_json::to_string(value)
            .map_err(|e| worker::Error::RustError(format!("answer body: {e}")))?;
        let headers = worker::Headers::new();
        headers.set(header::CONTENT_TYPE.as_str(), "application/json")?;
        headers.set(header::CACHE_CONTROL.as_str(), cache_control)?;
        let copy = worker::Response::ok(body)?.with_headers(headers);
        worker::Cache::default().put(key, copy).await
    };
    if let Err(e) = written.await {
        journal(&format!("cache write {key}: {e}"));
    }
}

/// The local server has no cache: nothing is ever stored.
#[cfg(not(any(target_arch = "wasm32", test)))]
pub(crate) async fn store_json<T: Serialize>(
    _key: Option<&str>,
    _cache_control: &'static str,
    _value: &T,
) {
}

/// In the tests, keeps the JSON of `value` under `key`, as the Worker stores its body.
#[cfg(test)]
pub(crate) async fn store_json<T: Serialize>(
    key: Option<&str>,
    _cache_control: &'static str,
    value: &T,
) {
    let Some(key) = key else {
        return;
    };
    let body = serde_json::to_string(value).expect("should serialize the stored value");
    TEST_STORE
        .lock()
        .expect("should lock the test store")
        .insert(key.to_owned(), body);
}

/// Copy of an answer for the cache of the Worker: the same headers and body, with the status 200.
#[cfg(target_arch = "wasm32")]
fn cache_copy(headers: &HeaderMap, body: &[u8]) -> worker::Result<worker::Response> {
    let copy = worker::Headers::new();
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            copy.append(name.as_str(), value)?;
        }
    }
    Ok(worker::Response::from_bytes(body.to_vec())?.with_headers(copy))
}

/// Answers through the cache of the Worker (`caches.default`), under `key`.
///
/// The cache sits here, around the router, and not around each upstream call: one lookup answers
/// the request without parsing a forecast again, the key is a public address (the upstream URL of
/// the map style holds the Carto key), and a bulletin made of several Open-Meteo batches is stored
/// whole or not at all.
///
/// Only a 200 is stored, for the lifetime its `Cache-Control` gives: `cache.put` follows the
/// `max-age` of the answer it receives. The lookup uses the key alone, without the headers of the
/// request, so the cache always gives back the whole answer, never a 206 or a 304. A failure of
/// the cache is logged and the request goes on to the router: the cache is never needed to answer.
/// Where `caches.default` stores nothing (the dashboard editor, the previews), every request is a
/// miss and the site still works.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn through_cache(
    key: String,
    requete: worker::HttpRequest,
    keys: &Keys,
    ctx: &worker::Context,
) -> worker::Result<Response> {
    use tower_service::Service;
    let status = header::HeaderName::from_static(CACHE_STATUS);
    let cache = worker::Cache::default();
    match cache.get(key.as_str(), false).await {
        Ok(Some(stored)) => {
            let mut response: Response = stored.into();
            // The copy did not go through the router: it gets the security headers of today, not
            // the ones it was stored with, which a deployment may have changed since.
            set_security_headers(response.headers_mut());
            response
                .headers_mut()
                .insert(status, HeaderValue::from_static("hit"));
            return Ok(response);
        }
        Ok(None) => {}
        Err(e) => journal(&format!("cache read {key}: {e}")),
    }
    let response = routeur(keys).call(requete).await?;
    if response.status() != StatusCode::OK {
        return Ok(response);
    }
    let (mut parts, body) = response.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .map_err(|e| worker::Error::RustError(format!("answer body: {e}")))?;
    match cache_copy(&parts.headers, &body) {
        // `wait_until`: the answer leaves now, the Worker stays alive until the copy is stored.
        Ok(copy) => ctx.wait_until(async move {
            if let Err(e) = cache.put(key.as_str(), copy).await {
                journal(&format!("cache write {key}: {e}"));
            }
        }),
        Err(e) => journal(&format!("cache copy {key}: {e}")),
    }
    parts
        .headers
        .insert(status, HeaderValue::from_static("miss"));
    Ok(Response::from_parts(parts, axum::body::Body::from(body)))
}

/// Cache headers of the router, asked without a network: no test here reaches a route that calls
/// another service with a valid address.
#[cfg(test)]
mod cache_tests {
    use super::{
        CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK, cache_key, cached, route_key,
    };
    use crate::i18n::Lang;
    use crate::router_with;
    use crate::summary::summary_path;
    use crate::upstream::Upstream;
    use axum::body::Body;
    use axum::http::{Request, StatusCode, Uri, header};
    use axum::response::IntoResponse;
    use tower::ServiceExt;

    /// Status and `Cache-Control` header of the answer of the router to a GET on `path`.
    async fn cache_control(path: &str) -> (StatusCode, Option<String>) {
        let request = Request::builder()
            .uri(path)
            .header(header::HOST, "ubac.example")
            .body(Body::empty())
            .expect("should build the request");
        let response = router_with(Upstream::offline())
            .oneshot(request)
            .await
            .expect("should answer the request");
        let value = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().expect("should be ASCII").to_owned());
        (response.status(), value)
    }

    // The pages share it too, when they hold their forecast: `router_tests` reads them with a
    // stand-in for Open-Meteo.
    #[tokio::test]
    async fn style_and_scripts_share_a_short_lifetime() {
        for path in ["/style.css", "/common.js", "/country.js", "/station.js"] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::OK, Some(CACHE_SITE.to_owned())),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn logos_are_kept_a_day_and_versioned_files_a_year() {
        for path in ["/logo.svg", "/favicon.svg"] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::OK, Some(CACHE_DAY.to_owned())),
                "{path}"
            );
        }
        for path in [
            "/fonts/dm-sans-4.004-latin.woff2",
            "/maplibre-gl-csp-5.24.2.js",
            "/maplibre-gl-csp-worker-5.24.2.js",
            "/maplibre-gl-5.24.2.css",
        ] {
            assert_eq!(
                cache_control(path).await,
                (
                    StatusCode::OK,
                    Some("public, max-age=31536000, immutable".to_owned())
                ),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn permanent_redirect_is_kept_a_day() {
        for path in [
            "/fr",
            "/fr/country/fr/fresh",
            "/es/country/FR/ground/0",
            "/station/1",
            "/station/gourette",
            "/pays/fr/sol",
            "/a-propos",
            "/api/meteo/gourette",
            "/commun.js",
        ] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::PERMANENT_REDIRECT, Some(CACHE_DAY.to_owned())),
                "{path}"
            );
        }
    }

    // No service answers here: the pages are written without their forecast.
    #[tokio::test]
    async fn a_page_that_lacks_its_forecast_is_never_stored() {
        for path in [
            "/fr/",
            "/en/",
            "/fr/country/fr",
            "/fr/country/fr/ground/2",
            "/fr/resort/gourette",
        ] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::OK, Some(CACHE_NONE.to_owned())),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn an_answer_that_is_not_a_success_is_never_stored() {
        let no_store = Some(CACHE_NONE.to_owned());
        for (path, status) in [
            ("/unknown", StatusCode::NOT_FOUND),
            ("/fr/country/zz", StatusCode::NOT_FOUND),
            ("/fr/country/zz/ground", StatusCode::NOT_FOUND),
            ("/fr/country/fr/wind", StatusCode::NOT_FOUND),
            ("/fr/country/fr/ground/7", StatusCode::NOT_FOUND),
            ("/fr/country/fr/ground/2/more", StatusCode::NOT_FOUND),
            ("/home.js", StatusCode::NOT_FOUND),
            ("/fr/resort/unknown", StatusCode::NOT_FOUND),
            ("/fonts/unknown.woff2", StatusCode::NOT_FOUND),
            ("/api/stations/zz", StatusCode::NOT_FOUND),
            ("/api/forecast/unknown", StatusCode::NOT_FOUND),
            ("/api/domain/unknown", StatusCode::NOT_FOUND),
            ("/api/summary/unknown", StatusCode::NOT_FOUND),
            ("/pistes/19/0/0", StatusCode::NOT_FOUND),
            ("/pistes/a/0/0", StatusCode::BAD_REQUEST),
        ] {
            assert_eq!(
                cache_control(path).await,
                (status, no_store.clone()),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn a_request_that_is_not_a_get_has_a_cache_control_too() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/stations")
            .body(Body::empty())
            .expect("should build the request");

        let response = router_with(Upstream::offline())
            .oneshot(request)
            .await
            .expect("should answer the request");

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            CACHE_NONE
        );
    }

    #[test]
    fn forecasts_are_kept_half_an_hour() {
        let response = cached(CACHE_FORECAST, "{}").into_response();

        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            "public, max-age=1800"
        );
    }

    #[test]
    fn summary_is_kept_a_week() {
        let response = cached(CACHE_WEEK, "{}").into_response();

        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            "public, max-age=604800"
        );
    }

    fn key(uri: &str) -> Option<String> {
        cache_key(&uri.parse::<Uri>().expect("should parse the URI"))
    }

    #[test]
    fn worker_stores_the_routes_that_call_another_service() {
        for path in [
            "/api/stations",
            "/api/stations/fr",
            "/api/forecast/gourette",
            "/api/summary/gourette",
            "/pistes/10/510/374",
            "/map/style.json",
        ] {
            let uri = format!("https://ubac.example{path}");
            assert_eq!(key(&uri), Some(uri.clone()), "{path}");
        }
    }

    #[test]
    fn worker_does_not_store_pages_and_embedded_files() {
        for path in [
            "/",
            "/fr/country/fr",
            "/fr/country/fr/ground",
            "/fr/country/fr/ground/2",
            "/fr/resort/gourette",
            "/api/domain/gourette",
            "/style.css",
            "/common.js",
            "/station.js",
            "/maplibre-gl-csp-5.24.2.js",
            "/logo.svg",
            "/fonts/dm-sans-4.004-latin.woff2",
            "/map/style.json/other",
            "/apiary",
        ] {
            assert_eq!(key(&format!("https://ubac.example{path}")), None, "{path}");
        }
    }

    // The one stored answer that is written in a language has it in its path: the summary of
    // a page in English never comes out of the entry of the French one.
    #[test]
    fn stored_summary_has_one_entry_per_language() {
        let keys: Vec<Option<String>> = Lang::ALL
            .into_iter()
            .map(|lang| {
                key(&format!(
                    "https://ubac.example{}",
                    summary_path("gourette", lang)
                ))
            })
            .collect();

        for (index, entry) in keys.iter().enumerate() {
            assert!(entry.is_some(), "a summary is stored");
            assert!(
                !keys[..index].contains(entry),
                "two languages share {entry:?}"
            );
        }
        // A page reads the entry of its own language, the one the route of that language fills.
        let page = "https://ubac.example/en/resort/gourette"
            .parse::<Uri>()
            .expect("should parse the URI");
        assert_eq!(
            route_key(&page, &summary_path("gourette", Lang::En)),
            key("https://ubac.example/api/summary/gourette/en")
        );
    }

    // A page is never stored by the Worker, in any language: nothing can serve the page of one
    // language to the visitor of another. The forecast a page reads has no language in it.
    #[test]
    fn worker_stores_no_page_of_any_language() {
        for lang in Lang::ALL {
            for suffix in [
                "",
                "/",
                "/about",
                "/country/fr",
                "/country/fr/ground/2",
                "/resort/gourette",
            ] {
                let path = format!("/{lang}{suffix}");
                assert_eq!(key(&format!("https://ubac.example{path}")), None, "{path}");
            }
        }
    }

    // The routes of before the English paths only redirect: their answers are not stored.
    #[test]
    fn worker_does_not_store_the_old_routes() {
        for path in [
            "/api/meteo/gourette",
            "/api/pistes/gourette",
            "/api/resume/gourette",
            "/a-propos",
            "/pays/fr",
            "/station/gourette",
            "/commun.js",
        ] {
            assert_eq!(key(&format!("https://ubac.example{path}")), None, "{path}");
        }
    }

    #[test]
    fn cache_key_drops_the_query_string() {
        assert_eq!(
            key("https://ubac.example/api/stations?n=1&key=secret"),
            Some("https://ubac.example/api/stations".to_owned())
        );
        assert_eq!(
            key("https://ubac.example/map/style.json?key=secret"),
            Some("https://ubac.example/map/style.json".to_owned())
        );
        assert_eq!(
            key("https://ubac.example/api/summary/gourette?lat=1&lon=2"),
            Some("https://ubac.example/api/summary/gourette".to_owned())
        );
    }

    #[test]
    fn two_stations_never_share_a_cache_entry() {
        for route in ["/api/forecast/", "/api/summary/"] {
            assert_ne!(
                key(&format!("https://ubac.example{route}gourette")),
                key(&format!("https://ubac.example{route}cauterets")),
                "{route}"
            );
        }
    }

    #[test]
    fn cache_key_holds_the_host() {
        assert_ne!(
            key("https://ubac.example/api/stations"),
            key("https://other.example/api/stations")
        );
        assert_ne!(
            key("https://ubac.example/api/stations"),
            key("http://ubac.example/api/stations")
        );
    }

    #[test]
    fn a_uri_without_a_host_has_no_cache_key() {
        assert_eq!(key("/api/stations"), None);
    }

    // A page reads its data under the key the Worker gives to the answer of the /api/ route.
    #[test]
    fn page_names_the_stored_answer_of_a_route_by_the_key_of_that_route() {
        let page: Uri = "https://ubac.example/fr/country/fr/ground/2?x=1"
            .parse()
            .expect("should parse the URI");
        let local: Uri = "/fr/country/fr".parse().expect("should parse the URI");

        for route in [
            "/api/stations",
            "/api/stations/fr",
            "/api/forecast/gourette",
            "/api/summary/gourette",
        ] {
            assert_eq!(
                route_key(&page, route),
                key(&format!("https://ubac.example{route}")),
                "{route}"
            );
            assert_eq!(
                route_key(&local, route),
                None,
                "the local server has no cache"
            );
        }
        assert_ne!(
            route_key(&page, "/api/stations"),
            route_key(
                &"https://other.example/".parse().expect("should parse"),
                "/api/stations"
            ),
            "two sites of the Worker never share an entry"
        );
    }
}
