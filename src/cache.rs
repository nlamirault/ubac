// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The `Cache-Control` of every answer, and the cache of the Worker in front of the router.
#[cfg(target_arch = "wasm32")]
use crate::routeur;
#[cfg(target_arch = "wasm32")]
use crate::security::set_security_headers;
#[cfg(target_arch = "wasm32")]
use crate::upstream::journal;
#[cfg(any(target_arch = "wasm32", test))]
use axum::http::Uri;
#[cfg(target_arch = "wasm32")]
use axum::http::{HeaderMap, StatusCode};
use axum::{
    http::{HeaderValue, header},
    response::Response,
};

/// `Cache-Control` of the forecasts. Open-Meteo updates most of its models "Every hour" and the
/// others every 3 to 12 hours (open-meteo.com/en/docs, "Data Sources", read on 2026-12-15): half
/// an hour keeps a bulletin close to the latest run and well under the 10 000 calls a day of the
/// free tier.
pub(crate) const CACHE_FORECAST: &str = "public, max-age=1800";

/// `Cache-Control` of what only changes with a deployment and has no version in its address: the
/// pages, the style sheet, the shared script and the script of each page. They share one short lifetime because a page
/// calls functions of the script: a fresh page must not run long with a stale script.
pub(crate) const CACHE_SITE: &str = "public, max-age=300";

/// `Cache-Control` of what changes rarely: the logos, the piste tiles, the map style (Carto sends
/// `public, max-age=86400` with it, read on 2026-12-15) and the permanent redirects.
pub(crate) const CACHE_DAY: &str = "public, max-age=86400";

/// `Cache-Control` of the pistes and of the summary of a station. Pistes change about once a
/// season and the introduction of a Wikipedia article rarely: a week keeps the calls to Overpass
/// and Wikipedia to a few per station and per week, and a correction made in OpenStreetMap or in
/// Wikipedia shows within a week. The Worker stores the answer for the same time: `cache.put`
/// follows this `max-age`.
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
/// forecasts, the pistes and the summary of a station, the piste tiles and the map style, the
/// routes that call another service. A station is named by its slug, in the path: nothing the
/// answer depends on is in a query string. The
/// pages and the embedded files are not stored: building them costs less than a cache lookup, and
/// a page holds the origin of its request.
///
/// The key is the public address without its query string. No route reads a query string, so
/// `?n=1`, `?n=2`… cannot be used to go around the cache and spend the Open-Meteo quota or the
/// patience of Overpass. The key holds the host, so two domains of the Worker never share an
/// entry, and it never holds the Carto key, which only appears in the upstream URL of the map
/// style.
/// `None` for the other routes and for a URI without scheme and host.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn cache_key(uri: &Uri) -> Option<String> {
    let path = uri.path();
    let stored =
        path.starts_with("/api/") || path.starts_with("/pistes/") || path == "/map/style.json";
    if !stored {
        return None;
    }
    Some(format!(
        "{}://{}{path}",
        uri.scheme_str()?,
        uri.authority()?
    ))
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
    carto_key: &str,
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
    let response = routeur(carto_key).call(requete).await?;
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
    use super::{CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK, cache_key, cached};
    use crate::routeur;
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
        let response = routeur("")
            .oneshot(request)
            .await
            .expect("should answer the request");
        let value = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().expect("should be ASCII").to_owned());
        (response.status(), value)
    }

    #[tokio::test]
    async fn pages_style_and_script_share_a_short_lifetime() {
        for path in [
            "/",
            "/pays/fr",
            "/station/gourette",
            "/style.css",
            "/commun.js",
            "/home.js",
            "/country.js",
            "/station.js",
        ] {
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
            "/maplibre-gl-csp-4.7.1.js",
            "/maplibre-gl-csp-worker-4.7.1.js",
            "/maplibre-gl-4.7.1.css",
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
        assert_eq!(
            cache_control("/station/1").await,
            (StatusCode::PERMANENT_REDIRECT, Some(CACHE_DAY.to_owned()))
        );
    }

    #[tokio::test]
    async fn an_answer_that_is_not_a_success_is_never_stored() {
        let no_store = Some(CACHE_NONE.to_owned());
        for (path, status) in [
            ("/unknown", StatusCode::NOT_FOUND),
            ("/pays/zz", StatusCode::NOT_FOUND),
            ("/station/unknown", StatusCode::NOT_FOUND),
            ("/fonts/unknown.woff2", StatusCode::NOT_FOUND),
            ("/api/stations/zz", StatusCode::NOT_FOUND),
            ("/api/meteo/unknown", StatusCode::NOT_FOUND),
            ("/api/pistes/unknown", StatusCode::NOT_FOUND),
            ("/api/resume/unknown", StatusCode::NOT_FOUND),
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

        let response = routeur("")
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
    fn pistes_and_summary_are_kept_a_week() {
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
            "/api/meteo/gourette",
            "/api/pistes/gourette",
            "/api/resume/gourette",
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
            "/pays/fr",
            "/station/gourette",
            "/style.css",
            "/commun.js",
            "/station.js",
            "/maplibre-gl-csp-4.7.1.js",
            "/logo.svg",
            "/fonts/dm-sans-4.004-latin.woff2",
            "/map/style.json/other",
            "/apiary",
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
        for path in ["/api/pistes/gourette", "/api/resume/gourette"] {
            assert_eq!(
                key(&format!("https://ubac.example{path}?lat=1&lon=2")),
                Some(format!("https://ubac.example{path}")),
                "{path}"
            );
        }
    }

    #[test]
    fn two_stations_never_share_a_cache_entry() {
        for route in ["/api/pistes/", "/api/resume/"] {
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
}
