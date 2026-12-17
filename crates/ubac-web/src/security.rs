// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The security headers of every answer and the Content-Security-Policy of the site.
use crate::map::SATELLITE_TILES;
use axum::{
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use std::sync::LazyLock;

/// Host of everything the Carto style names: vector tiles, sprite and glyphs. Read in the style
/// that /map/style.json relays, on 2026-12-15. A style that names another host needs it here.
const CARTO_TILES: &str = "https://tiles.basemaps.cartocdn.com";

/// Host of the Mapterhorn terrain tiles of the 3D view, the `relief` source of `common.js`. Its
/// TileJSON (tiles.mapterhorn.com/tilejson.json, read on 2026-12-16) puts the tiles at the root
/// of the host, `/{z}/{x}/{y}.webp`: there is no path to keep the policy to. The host serves
/// tiles and nothing else, and no request to it carries a key.
const TERRAIN_TILES: &str = "https://tiles.mapterhorn.com";

/// What the map loads from another origin. MapLibre fetches a tile or loads it as an image,
/// depending on the browser and on the tile: these sources are allowed for both.
/// [`SATELLITE_TILES`] is the `satellite` source the style relay adds with a MapTiler key. Its
/// path keeps the policy to the satellite tiles: the host alone would allow the whole MapTiler
/// API, with a key any visitor can read.
const MAP_SOURCES: [&str; 3] = [CARTO_TILES, TERRAIN_TILES, SATELLITE_TILES];

/// The MapTiler logo, which the free plan of MapTiler requires on a map that shows its tiles.
/// The address is the one of its documentation
/// (docs.maptiler.com/guides/map-design/attribution/add-attribution, read on 2026-12-16), the
/// same as in the `<template>` of `resort.html`. It is an image and nothing fetches it.
const MAPTILER_LOGO: &str = "https://api.maptiler.com/resources/logo.svg";

/// The Content-Security-Policy of the site, one directive per line below.
///
/// Scripts and style sheets only come from the site: no inline script, no inline style, no
/// `eval`, no third-party origin. The pages therefore hold no `<script>` block, no `style`
/// attribute and no `on…` attribute; the scripts set styles and handlers through the DOM, which
/// the policy does not restrict.
fn content_security_policy() -> String {
    let map = MAP_SOURCES.join(" ");
    [
        // Whatever has no directive below (media, frames, manifests…) only comes from the site.
        "default-src 'self'".to_owned(),
        "script-src 'self'".to_owned(),
        "style-src 'self'".to_owned(),
        // `data:`: the icons of the MapLibre style sheet. `blob:`: MapLibre turns a fetched tile
        // into an image through a `blob:` URL where `createImageBitmap` is missing.
        format!("img-src 'self' data: blob: {map} {MAPTILER_LOGO}"),
        // The forecasts, the pistes and the summary of a station come from the site, which asks
        // Open-Meteo and Wikipedia itself: the browser only fetches the map elsewhere.
        format!("connect-src 'self' {map}"),
        "font-src 'self'".to_owned(),
        "worker-src 'self'".to_owned(),
        "object-src 'none'".to_owned(),
        // No page has a `<base>` or a form: neither can be added to send a visitor elsewhere.
        "base-uri 'none'".to_owned(),
        "form-action 'none'".to_owned(),
        // No other site may show these pages in a frame (clickjacking).
        "frame-ancestors 'none'".to_owned(),
    ]
    .join("; ")
}

/// The policy as a header value, built once. The same value goes with every answer, the worker
/// script of MapLibre included: a browser applies to a worker the policy sent with its script, so
/// the tiles the worker fetches are allowed by `connect-src` there too.
static CONTENT_SECURITY_POLICY: LazyLock<HeaderValue> = LazyLock::new(|| {
    HeaderValue::from_str(&content_security_policy())
        .expect("should be a valid header value: the policy is visible ASCII")
});

/// `Strict-Transport-Security`: a browser that reached the site over HTTPS keeps to HTTPS for a
/// year. No `includeSubDomains` and no `preload`: both commit the whole domain the Worker is
/// attached to, which is not for this site to decide. Browsers ignore the header over plain
/// HTTP, so the local server sends it without effect.
const STRICT_TRANSPORT_SECURITY: &str = "max-age=31536000";

/// `Referrer-Policy`: another site (the tile hosts, a followed link) learns the origin of the
/// page and never its path; nothing is sent from HTTPS to HTTP.
const REFERRER_POLICY: &str = "strict-origin-when-cross-origin";

/// `Permissions-Policy`: the pages use none of these features, so no script, even one that
/// should not be there, can ask the visitor for them.
const PERMISSIONS_POLICY: &str = "accelerometer=(), camera=(), geolocation=(), gyroscope=(), \
    magnetometer=(), microphone=(), payment=(), usb=()";

/// `Permissions-Policy` of the map of every station, the one page with a "near me" button: the
/// same refusals, but for the position, which the page itself may ask the visitor for. No other
/// origin may, and no other page of the site.
const PERMISSIONS_POLICY_WITH_POSITION: &str = "accelerometer=(), camera=(), \
    geolocation=(self), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()";

/// Marks the answer of a page that may ask the visitor for their position: the handler of the
/// page puts it in the extensions of its answer, and [`security_headers`] reads it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AsksPosition;

/// Sets the security headers of an answer, over any value already there.
pub(crate) fn set_security_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        CONTENT_SECURITY_POLICY.clone(),
    );
    // The browser keeps to the `Content-Type` of the answer and never guesses another one.
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static(REFERRER_POLICY),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static(STRICT_TRANSPORT_SECURITY),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static(PERMISSIONS_POLICY),
    );
    // Same rule as `frame-ancestors 'none'`, for the browsers that do not read it.
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
}

/// Gives the security headers to every answer of the router: pages, files, API answers, errors
/// and unknown addresses alike. A header that only matters for a page is harmless elsewhere, and
/// one rule for all leaves no route to forget.
pub(crate) async fn security_headers(mut response: Response) -> Response {
    set_security_headers(response.headers_mut());
    if response.extensions().get::<AsksPosition>().is_some() {
        response.headers_mut().insert(
            header::HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static(PERMISSIONS_POLICY_WITH_POSITION),
        );
    }
    response
}

/// Security headers and Content-Security-Policy, asked without a network: no test here reaches a
/// route that calls another service with a valid address.
#[cfg(test)]
pub(crate) mod security_tests {
    use super::{
        CARTO_TILES, CONTENT_SECURITY_POLICY, MAP_SOURCES, MAPTILER_LOGO, TERRAIN_TILES,
        content_security_policy,
    };
    use crate::assets::SCRIPT_COMMON;
    use crate::forecast::tests_support::{gourette_bulletin, three_bulletins};
    use crate::i18n::{Lang, messages};
    use crate::map::SATELLITE_TILES;
    use crate::pages::{Choice, page_about, page_accueil, page_map, page_pays, page_station};
    use crate::router_with;
    use crate::summary::Summary;
    use crate::upstream::Upstream;
    use axum::body::Body;
    use axum::http::{HeaderMap, Request, StatusCode, header};
    use axum::response::Response;
    use tower::ServiceExt as _;

    /// Checks that `headers` holds every security header, with the value the site sends.
    /// `context` names the answer in the message of a failure.
    pub(crate) fn assert_security_headers(headers: &HeaderMap, context: &str) {
        assert_headers(headers, context, "geolocation=()");
    }

    /// The same check for the map of every station, the one page that may ask for the position
    /// of the visitor: every other header is the one of the other answers.
    pub(crate) fn assert_security_headers_with_position(headers: &HeaderMap, context: &str) {
        assert_headers(headers, context, "geolocation=(self)");
    }

    /// Checks the security headers of `headers`, with `geolocation` in its `Permissions-Policy`.
    fn assert_headers(headers: &HeaderMap, context: &str, geolocation: &str) {
        let policy = content_security_policy();
        let permissions = format!(
            "accelerometer=(), camera=(), {geolocation}, gyroscope=(), magnetometer=(), \
             microphone=(), payment=(), usb=()"
        );
        for (name, expected) in [
            ("content-security-policy", policy.as_str()),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "strict-origin-when-cross-origin"),
            ("strict-transport-security", "max-age=31536000"),
            ("permissions-policy", permissions.as_str()),
            ("x-frame-options", "DENY"),
        ] {
            let values: Vec<&str> = headers
                .get_all(name)
                .iter()
                .map(|value| value.to_str().expect("should be ASCII"))
                .collect();
            assert_eq!(values, [expected], "{name} of {context}");
        }
    }

    /// Answer of the router to a request with `method` on `path`.
    async fn answer(method: &str, path: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "ubac.example")
            .body(Body::empty())
            .expect("should build the request");
        // No service: a page is written without its forecast, and nothing leaves the machine.
        router_with(Upstream::offline())
            .oneshot(request)
            .await
            .expect("should answer the request")
    }

    /// Body of `response`, as text.
    async fn text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("should read the body");
        String::from_utf8(bytes.to_vec()).expect("should be UTF-8")
    }

    /// Sources of the directive `name` in `policy`; empty when the policy has no such directive.
    fn sources<'a>(policy: &'a str, name: &str) -> Vec<&'a str> {
        policy
            .split(';')
            .map(|directive| directive.split_whitespace().collect::<Vec<&str>>())
            .find(|words| words.first() == Some(&name))
            .map(|words| words[1..].to_vec())
            .unwrap_or_default()
    }

    /// Values of the attribute `name` in `html`, in the order of the text.
    fn attribute_values<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
        html.split(&format!(" {name}=\""))
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    /// The pages as the router writes them, with the name of each: every one with its forecast
    /// and without it, since the two are not the same markup.
    fn pages() -> Vec<(&'static str, String)> {
        let origin = "https://ubac.example";
        let all = three_bulletins();
        let mut french = three_bulletins();
        french.stations.retain(|b| b.station.pays == "FR");
        let gourette = gourette_bulletin();
        let summary = Summary {
            title: "Gourette".to_owned(),
            extract: "Gourette est une station de sports d'hiver.".to_owned(),
            url: "https://fr.wikipedia.org/wiki/Gourette".to_owned(),
            lang: Lang::Fr,
        };
        let (ground, _) = Choice::parse(Some("ground"), Some("3")).expect("should be a view");
        [
            ("index.html", page_accueil(Lang::Fr, "", Some(&all))),
            (
                "index.html without forecast",
                page_accueil(Lang::Fr, "", None),
            ),
            (
                "country.html",
                page_pays(Lang::Fr, "fr", origin, Choice::default(), Some(&french)),
            ),
            (
                "country.html, another view",
                page_pays(Lang::Fr, "fr", origin, ground, Some(&french)),
            ),
            (
                "country.html without forecast",
                page_pays(Lang::Fr, "fr", origin, Choice::default(), None),
            ),
            (
                "resort.html",
                page_station(
                    Lang::Fr,
                    "gourette",
                    origin,
                    Some(&gourette),
                    Some(&summary),
                ),
            ),
            (
                "resort.html without forecast",
                page_station(Lang::Fr, "gourette", origin, None, None),
            ),
            ("about.html", page_about(Lang::Fr, origin)),
            ("map.html", page_map(Lang::Fr, origin, ground, Some(&all))),
            (
                "map.html without forecast",
                page_map(Lang::Fr, origin, Choice::default(), None),
            ),
        ]
        .into_iter()
        .map(|(name, page)| (name, page.expect("should write the page")))
        .collect()
    }

    // The routes left out call another service: the forecasts, the pistes and the summary of a
    // station are read with a stand-in in `router_tests`, and a valid piste tile and the map
    // style would reach OpenSnowMap and Carto.
    // The layer that sets the headers is on the whole router, so it covers them as well.
    #[tokio::test]
    async fn every_answer_of_the_router_carries_the_security_headers() {
        let ok = StatusCode::OK;
        let not_found = StatusCode::NOT_FOUND;

        for (method, path, status) in [
            ("GET", "/", StatusCode::TEMPORARY_REDIRECT),
            ("GET", "/fr/", ok),
            ("GET", "/en/", ok),
            ("GET", "/es/about", ok),
            ("GET", "/de/", not_found),
            ("GET", "/a-propos", StatusCode::PERMANENT_REDIRECT),
            ("GET", "/fr/about", ok),
            ("GET", "/fr/about/autre", not_found),
            ("GET", "/fr/country/fr", ok),
            ("GET", "/fr/resort/gourette", ok),
            ("GET", "/style.css", ok),
            ("GET", "/common.js", ok),
            ("GET", "/fr/country/fr/ground", ok),
            ("GET", "/fr/country/fr/fresh/3", ok),
            (
                "GET",
                "/fr/country/fr/fresh",
                StatusCode::PERMANENT_REDIRECT,
            ),
            ("GET", "/fr/country/fr/wind", not_found),
            ("GET", "/fr/country/fr/ground/7", not_found),
            ("GET", "/home.js", not_found),
            ("GET", "/country.js", ok),
            ("GET", "/station.js", ok),
            ("GET", "/map.js", ok),
            ("GET", "/fr/map/fresh", StatusCode::PERMANENT_REDIRECT),
            ("GET", "/fr/map/wind", not_found),
            ("GET", "/de/map", not_found),
            ("GET", "/maplibre-gl-csp-5.24.2.js", ok),
            ("GET", "/maplibre-gl-csp-worker-5.24.2.js", ok),
            ("GET", "/maplibre-gl-5.24.2.css", ok),
            ("GET", "/logo.svg", ok),
            ("GET", "/favicon.svg", ok),
            ("GET", "/fonts/dm-sans-4.004-latin.woff2", ok),
            ("GET", "/station/1", StatusCode::PERMANENT_REDIRECT),
            ("GET", "/unknown", not_found),
            ("GET", "/fr/country/zz", not_found),
            ("GET", "/fr/resort/unknown", not_found),
            ("GET", "/fonts/unknown.woff2", not_found),
            ("GET", "/api/stations/zz", not_found),
            ("GET", "/api/forecast/unknown", not_found),
            ("GET", "/api/domain/unknown", not_found),
            ("GET", "/api/summary/unknown", not_found),
            ("GET", "/pistes/19/0/0", not_found),
            ("GET", "/pistes/a/0/0", StatusCode::BAD_REQUEST),
            ("GET", "/map/style.json/other", not_found),
            ("POST", "/api/stations", StatusCode::METHOD_NOT_ALLOWED),
            ("POST", "/fr/", StatusCode::METHOD_NOT_ALLOWED),
            ("HEAD", "/fr/", ok),
        ] {
            let response = answer(method, path).await;

            assert_eq!(response.status(), status, "status of {method} {path}");
            assert_security_headers(response.headers(), &format!("{method} {path}"));
        }
    }

    #[test]
    fn policy_is_a_valid_header_value_with_one_directive_of_each_name() {
        let policy = content_security_policy();

        assert_eq!(
            CONTENT_SECURITY_POLICY
                .to_str()
                .expect("should be visible ASCII"),
            policy
        );
        let mut names: Vec<&str> = policy
            .split(';')
            .filter_map(|directive| directive.split_whitespace().next())
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "a directive is written twice: {policy}");
    }

    #[test]
    fn scripts_and_styles_only_come_from_the_site() {
        let policy = content_security_policy();

        for directive in [
            "default-src",
            "script-src",
            "style-src",
            "font-src",
            "worker-src",
        ] {
            assert_eq!(sources(&policy, directive), ["'self'"], "{directive}");
        }
        for directive in ["object-src", "base-uri", "form-action", "frame-ancestors"] {
            assert_eq!(sources(&policy, directive), ["'none'"], "{directive}");
        }
        for refused in ["'unsafe-inline'", "'unsafe-eval'", "*", "http:", "https:"] {
            assert!(
                !policy.split([' ', ';']).any(|word| word == refused),
                "the policy holds {refused}: {policy}"
            );
        }
        assert!(
            !policy.contains("cdn.jsdelivr.net"),
            "the CDN is still allowed: {policy}"
        );
    }

    #[test]
    fn map_sources_are_allowed_as_requests_and_as_images() {
        let policy = content_security_policy();

        assert_eq!(MAP_SOURCES, [CARTO_TILES, TERRAIN_TILES, SATELLITE_TILES]);
        for directive in ["connect-src", "img-src"] {
            let allowed = sources(&policy, directive);
            for source in MAP_SOURCES {
                assert!(allowed.contains(&source), "{directive} lacks {source}");
            }
        }
    }

    // The MapTiler key is public: the policy must not let it reach the rest of the MapTiler API.
    #[test]
    fn maptiler_is_allowed_its_satellite_tiles_and_its_logo_only() {
        let policy = content_security_policy();
        let connect = sources(&policy, "connect-src");

        assert_eq!(
            SATELLITE_TILES,
            "https://api.maptiler.com/tiles/satellite-v2/"
        );
        assert!(allowed_by(
            &connect,
            "https://api.maptiler.com/tiles/satellite-v2/14/8157/6021.jpg?key=public-key"
        ));
        for url in [
            "https://api.maptiler.com/geocoding/gourette.json?key=public-key",
            "https://api.maptiler.com/maps/streets-v4/style.json?key=public-key",
            "https://api.maptiler.com/tiles/terrain-rgb-v2/14/8157/6021.webp?key=public-key",
            "https://api.maptiler.com/resources/logo.svg",
        ] {
            assert!(!allowed_by(&connect, url), "connect-src allows {url}");
        }
        let maptiler: Vec<&str> = policy
            .split([' ', ';'])
            .filter(|word| word.contains("maptiler"))
            .collect();
        assert_eq!(
            maptiler,
            [SATELLITE_TILES, MAPTILER_LOGO, SATELLITE_TILES],
            "img-src: the tiles and the logo; connect-src: the tiles"
        );
        // The page holds the logo in a `<template>`, at the address the policy allows.
        let page = include_str!("../../../web/resort.html");
        assert!(
            page.contains(&format!(
                "<img src=\"{MAPTILER_LOGO}\" alt=\"MapTiler logo\""
            )),
            "resort.html lost the MapTiler logo"
        );
    }

    // Issue #54: the terrain comes from Mapterhorn, and the former S3 bucket is allowed no more.
    #[test]
    fn terrain_comes_from_mapterhorn_and_no_longer_from_s3() {
        let policy = content_security_policy();
        let terrain_tile = "https://tiles.mapterhorn.com/14/8176/6022.webp";

        assert_eq!(TERRAIN_TILES, "https://tiles.mapterhorn.com");
        for directive in ["connect-src", "img-src"] {
            let allowed = sources(&policy, directive);
            assert!(
                allowed_by(&allowed, terrain_tile),
                "{directive} refuses {terrain_tile}"
            );
            for url in [
                "https://s3.amazonaws.com/elevation-tiles-prod/terrarium/15/16353/12045.png",
                "https://s3.amazonaws.com/other-bucket/0/0/0.png",
                "https://mapterhorn.com/attribution",
                "https://download.mapterhorn.com/planet.pmtiles",
                "https://tiles.mapterhorn.com.example.org/14/8176/6022.webp",
            ] {
                assert!(!allowed_by(&allowed, url), "{directive} allows {url}");
            }
        }
        for former in ["amazonaws", "elevation-tiles-prod"] {
            assert!(
                !policy.contains(former),
                "the policy names {former}: {policy}"
            );
        }
    }

    // The `relief` source follows the TileJSON of Mapterhorn, and the map credits Mapterhorn
    // with a link to the elevation models it is built from.
    #[test]
    fn relief_source_reads_mapterhorn_tiles_and_credits_them() {
        for expected in [
            "type: 'raster-dem', encoding: 'terrarium', tileSize: 512, maxzoom: 14,",
            "tiles: ['https://tiles.mapterhorn.com/{z}/{x}/{y}.webp'],",
            "<a href=\"https://mapterhorn.com/attribution\" target=\"_blank\" \
             rel=\"noopener\">© Mapterhorn</a>",
        ] {
            assert!(
                SCRIPT_COMMON.contains(expected),
                "common.js lost: {expected}"
            );
        }
        for former in ["amazonaws", "Terrain Tiles", "tileSize: 256, maxzoom: 15"] {
            assert!(
                !SCRIPT_COMMON.contains(former),
                "common.js still holds {former}"
            );
        }
    }

    // Issue #16: the server asks Open-Meteo and Wikipedia, the browser asks the site.
    #[test]
    fn browser_is_allowed_its_own_origin_and_the_map_sources_only() {
        let policy = content_security_policy();

        assert_eq!(
            sources(&policy, "connect-src"),
            ["'self'", CARTO_TILES, TERRAIN_TILES, SATELLITE_TILES]
        );
        for host in ["overpass", "wikipedia", "wikimedia", "open-meteo"] {
            assert!(!policy.contains(host), "the policy names {host}: {policy}");
        }
    }

    #[test]
    fn station_script_asks_the_site_for_pistes_and_summary() {
        let script = include_str!("../../../web/station.js");

        assert!(
            script.contains("fetch('/api/domain/' + slug)"),
            "station.js does not ask the site for the pistes"
        );
        for host in ["overpass", "wikipedia.org", "http://", "https://"] {
            assert!(!script.contains(host), "station.js still names {host}");
        }
        // The summary is written by the server: the script asks for nothing else.
        assert_eq!(
            script.matches("fetch(").count(),
            1,
            "requests of station.js"
        );
        assert!(
            script.contains("ligne(T.runs_unavailable)"),
            "station.js lost the message of a failed load"
        );
        // The message of a missing summary, and the credit of the text (CC BY-SA), in every
        // language of the site.
        let template = include_str!("../../../web/resort.html");
        for text in [
            "<p>{{ t.summary_unavailable }}</p>",
            "<a href=\"{{ summary.url }}\" hreflang=\"{{ summary.lang }}\">{{ summary.source }}</a>",
        ] {
            assert!(template.contains(text), "resort.html lost: {text}");
        }
        for lang in Lang::ALL {
            let credit = messages(lang).summary_source;
            assert!(
                credit.contains("Wikip")
                    && credit.contains("{title}")
                    && credit.contains("CC BY-SA"),
                "{lang}: the credit of the summary lost a part: {credit}"
            );
        }
    }

    // What is left to the browser is the map: no script writes a figure, a date or a sentence
    // of the forecast, and none asks the site for one.
    #[test]
    fn scripts_ask_for_no_forecast_and_format_no_figure() {
        for (name, script) in [
            ("common.js", SCRIPT_COMMON),
            ("country.js", include_str!("../../../web/country.js")),
            ("station.js", include_str!("../../../web/station.js")),
            ("map.js", include_str!("../../../web/map.js")),
        ] {
            for call in [
                "/api/stations",
                "/api/forecast",
                "/api/summary",
                "toLocaleDateString",
                ".style.cssText",
            ] {
                assert!(!script.contains(call), "{name} holds {call}");
            }
        }
        assert!(!include_str!("../../../web/common.js").contains("fetch("));
        assert!(!include_str!("../../../web/country.js").contains("fetch("));
        assert!(!include_str!("../../../web/map.js").contains("fetch("));
    }

    /// Whether `connect-src` allows a request to `url`: a source that ends with `/` allows what
    /// is under its path, a source without a path allows its whole origin.
    fn allowed_by(connect: &[&str], url: &str) -> bool {
        connect.iter().any(|source| {
            source.starts_with("https://")
                && url.starts_with(source)
                && (source.ends_with('/') || url[source.len()..].starts_with('/'))
        })
    }

    // A script that calls a new host fails here before it fails in a browser.
    #[test]
    fn every_address_a_script_calls_is_allowed_by_connect_src() {
        let policy = content_security_policy();
        let connect = sources(&policy, "connect-src");

        let mut found = 0;
        for (name, script) in [
            ("common.js", SCRIPT_COMMON),
            ("country.js", include_str!("../../../web/country.js")),
            ("station.js", include_str!("../../../web/station.js")),
            ("map.js", include_str!("../../../web/map.js")),
        ] {
            for rest in script.split("'https://").skip(1) {
                let url = format!("https://{}", rest.split('\'').next().unwrap_or_default());
                found += 1;
                assert!(
                    allowed_by(&connect, &url),
                    "{name} calls {url}, which connect-src refuses: {connect:?}"
                );
            }
        }
        assert_eq!(found, 1, "addresses the scripts call: terrain");
        for url in [
            "https://overpass-api.de/api/interpreter",
            "https://fr.wikipedia.org/w/api.php",
        ] {
            assert!(!allowed_by(&connect, url), "connect-src allows {url}");
        }
    }

    #[test]
    fn pages_hold_no_inline_script_style_or_handler() {
        for (name, page) in pages() {
            let scripts = page.matches("<script").count();
            assert_eq!(
                scripts,
                page.matches("<script src=\"/").count(),
                "{name} holds an inline script or a script of another origin"
            );
            assert_eq!(
                scripts,
                page.matches("\"></script>").count(),
                "{name} holds a script element with a body"
            );
            assert!(!page.contains("<style"), "{name} holds a style element");
            assert!(!page.contains(" style="), "{name} holds a style attribute");
            assert!(
                !page.contains("javascript:"),
                "{name} holds a javascript: URL"
            );
            // An attribute such as onclick= or onload=: a space, "on", letters, then "=".
            let handler = page.split(" on").skip(1).any(|rest| {
                let letters = rest.chars().take_while(char::is_ascii_lowercase).count();
                letters > 0 && rest[letters..].starts_with('=')
            });
            assert!(!handler, "{name} holds an inline event handler");
        }
    }

    #[tokio::test]
    async fn every_script_and_style_sheet_of_a_page_is_served_by_the_site() {
        for (name, page) in pages() {
            let scripts = attribute_values(&page, "src")
                .into_iter()
                .filter(|address| address.ends_with(".js"));
            let sheets = page
                .split("<link rel=\"stylesheet\"")
                .skip(1)
                .filter_map(|rest| attribute_values(rest, "href").into_iter().next());
            let mut count = 0;
            for (address, content_type) in scripts
                .map(|address| (address, "text/javascript; charset=utf-8"))
                .chain(sheets.map(|address| (address, "text/css; charset=utf-8")))
            {
                let response = answer("GET", address).await;

                count += 1;
                assert_eq!(response.status(), StatusCode::OK, "{name} loads {address}");
                assert_eq!(
                    response.headers().get(header::CONTENT_TYPE),
                    Some(&header::HeaderValue::from_static(content_type)),
                    "{name} loads {address}"
                );
            }
            // The home page and the About page have no script: their style sheet alone.
            let without_script = name.starts_with("index.html") || name == "about.html";
            let expected = if without_script { 1 } else { 5 };
            assert_eq!(count, expected, "scripts and style sheets of {name}");
        }
    }

    // The worker of MapLibre is not named by a page: the shared script gives its address.
    #[tokio::test]
    async fn shared_script_starts_the_map_worker_from_a_file_of_the_site() {
        let worker = "/maplibre-gl-csp-worker-5.24.2.js";

        assert!(
            SCRIPT_COMMON.contains(&format!("maplibregl.setWorkerUrl('{worker}')")),
            "common.js does not set the address of the worker"
        );
        let response = answer("GET", worker).await;
        assert_eq!(response.status(), StatusCode::OK);
        let script = text(response).await;
        let library = text(answer("GET", "/maplibre-gl-csp-5.24.2.js").await).await;
        for (file, source) in [("worker", &script), ("library", &library)] {
            assert!(
                source.contains("github.com/maplibre/maplibre-gl-js/blob/v5.24.2/LICENSE.txt"),
                "the {file} is not MapLibre GL JS 5.24.2"
            );
        }
    }
}
