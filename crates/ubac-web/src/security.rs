// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The security headers of every answer and the Content-Security-Policy of the site.
use crate::map::SATELLITE_TILES;
use crate::summary::PHOTO_THUMBNAILS;
use axum::{
    http::{HeaderMap, HeaderValue, header},
    response::Response,
};
use std::sync::LazyLock;

/// Host of everything the Carto style names: vector tiles, sprite and glyphs. Read in the style
/// that /map/style.json relays, on 2026-12-15. A style that names another host needs it here.
const CARTO_TILES: &str = "https://tiles.basemaps.cartocdn.com";

/// Host of the Mapterhorn terrain tiles: the 3D view and the flat relief of `common.js`. Its
/// TileJSON (tiles.mapterhorn.com/tilejson.json, read on 2026-12-16) puts the tiles at the root
/// of the host, `/{z}/{x}/{y}.webp`: there is no path to keep the policy to. The host serves
/// tiles and nothing else, and no request to it carries a key.
const TERRAIN_TILES: &str = "https://tiles.mapterhorn.com";

/// Host of the Winter style of Maptoolkit, the second basemap of the maps: `winter.json` and its
/// language versions (`winter-fr.json`, `winter-en.json`, `winter-es.json`), at the root of the
/// host. The browser reads the style there itself (`basemapUrl` in `common.js`): the community
/// terms of Maptoolkit (maptoolkit.org/tos, read on 2026-12-17) grant a browser that use, and
/// the server neither relays nor stores the style. A JSON document: `connect-src` alone.
const MAPTOOLKIT_STYLES: &str = "https://styles.maptoolkit.org";

/// Host of what the sources of the Winter style name (styles.maptoolkit.org/winter.json, read on
/// 2026-12-17): the TileJSON documents `mtk-contours.json`, `raster_bathymetry.json`,
/// `terrainrgb.json`, `naturalearth.json` and `rocks.json`, and the tiles they list, vector
/// (`.mvt`) and raster (`.webp`, `.png`), each under a path with a version of its own. The
/// TileJSON of the terrain lists the tiles of [`TERRAIN_TILES`], already allowed.
const MAPTOOLKIT_TILES: &str = "https://tiles.maptoolkit.org";

/// Host of the glyphs of the Winter style, its `glyphs` address: `/{fontstack}/{range}.pbf`.
/// MapLibre fetches them and never loads one as an image: `connect-src` alone.
const MAPTOOLKIT_GLYPHS: &str = "https://fonts.maptoolkit.org";

/// Host of the two sprites of the Winter style, its `sprite` addresses: `/sprite` and
/// `/nature~hsl_185_40_91`, each a JSON index and an image.
const MAPTOOLKIT_SPRITES: &str = "https://icons.maptoolkit.org";

/// What the map loads from another origin. MapLibre fetches a tile or loads it as an image,
/// depending on the browser and on the tile: these sources are allowed for both.
/// [`SATELLITE_TILES`] is the `satellite` source the style relay adds with a MapTiler key. Its
/// path keeps the policy to the satellite tiles: the host alone would allow the whole MapTiler
/// API, with a key any visitor can read.
const MAP_SOURCES: [&str; 5] = [
    CARTO_TILES,
    TERRAIN_TILES,
    SATELLITE_TILES,
    MAPTOOLKIT_TILES,
    MAPTOOLKIT_SPRITES,
];

/// What the map only fetches from another origin, and never loads as an image: the Winter style
/// and its glyphs.
const MAP_DOCUMENTS: [&str; 2] = [MAPTOOLKIT_STYLES, MAPTOOLKIT_GLYPHS];

/// The MapTiler logo, which the free plan of MapTiler requires on a map that shows its tiles.
/// The address is the one of its documentation
/// (docs.maptiler.com/guides/map-design/attribution/add-attribution, read on 2026-12-16), the
/// same as in the `<template>` of `resort.html`. It is an image and nothing fetches it.
const MAPTILER_LOGO: &str = "https://api.maptiler.com/resources/logo.svg";

/// The Maptoolkit logo, which the community terms of Maptoolkit require on every map that shows
/// its tiles. The address is the one of its documentation (docs.maptoolkit.org/attribution, read
/// on 2026-12-17), the same as in the `<template>` of the three pages with a map. It is an image
/// and nothing fetches it.
const MAPTOOLKIT_LOGO: &str = "https://www.maptoolkit.org/assets/maptoolkit-attribution.png";

// The photo of a station page (issue #128) is a thumbnail of a file of Wikimedia Commons, under
// [`PHOTO_THUMBNAILS`]: `img-src` allows that path of upload.wikimedia.org and nothing else of
// Wikimedia. The answer of Commons named another host for the same thumbnails on 2026-12-23,
// thumb.wikimedia.org; upload.wikimedia.org served the same bytes at the same path that day, and
// the server writes that address, so the policy names one host. An image, which nothing fetches:
// `connect-src` stays without it.

/// The Content-Security-Policy of the site, one directive per line below.
///
/// Scripts and style sheets only come from the site: no inline script, no inline style, no
/// `eval`, no third-party origin. The pages therefore hold no `<script>` block, no `style`
/// attribute and no `on…` attribute; the scripts set styles and handlers through the DOM, which
/// the policy does not restrict. The one `<script>` element with a body is the structured data
/// of a station page, `type="application/ld+json"`: a data block, which a browser never runs,
/// so `script-src` does not apply to it.
fn content_security_policy() -> String {
    let map = MAP_SOURCES.join(" ");
    let documents = MAP_DOCUMENTS.join(" ");
    [
        // Whatever has no directive below (media, frames, manifests…) only comes from the site.
        "default-src 'self'".to_owned(),
        "script-src 'self'".to_owned(),
        "style-src 'self'".to_owned(),
        // `data:`: the icons of the MapLibre style sheet. `blob:`: MapLibre turns a fetched tile
        // into an image through a `blob:` URL where `createImageBitmap` is missing.
        // The last source is the photo of a station page.
        format!(
            "img-src 'self' data: blob: {map} {MAPTILER_LOGO} {MAPTOOLKIT_LOGO} {PHOTO_THUMBNAILS}"
        ),
        // The forecasts, the pistes and the summary of a station come from the site, which reads
        // the stored forecasts and asks Wikipedia itself: the browser only fetches the map elsewhere.
        format!("connect-src 'self' {map} {documents}"),
        "font-src 'self'".to_owned(),
        "worker-src 'self'".to_owned(),
        "object-src 'none'".to_owned(),
        // No page has a `<base>`: none can be added to send a visitor elsewhere. The one form
        // of the site is the search, which sends its query to the site itself.
        "base-uri 'none'".to_owned(),
        "form-action 'self'".to_owned(),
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
        CARTO_TILES, CONTENT_SECURITY_POLICY, MAP_DOCUMENTS, MAP_SOURCES, MAPTILER_LOGO,
        MAPTOOLKIT_GLYPHS, MAPTOOLKIT_LOGO, MAPTOOLKIT_SPRITES, MAPTOOLKIT_STYLES,
        MAPTOOLKIT_TILES, TERRAIN_TILES, content_security_policy,
    };
    use crate::assets::SCRIPT_COMMON;
    use crate::forecast::tests_support::{gourette_bulletin, three_bulletins};
    use crate::i18n::{Lang, messages};
    use crate::map::SATELLITE_TILES;
    use crate::pages::{Choice, page_about, page_accueil, page_map, page_pays, page_station};
    use crate::router_with;
    use crate::summary::{PHOTO_THUMBNAILS, Photo, Summary};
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
            photo: Some(gourette_photo()),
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

    /// The photo of the article about Gourette, as the server stores it with its summary.
    fn gourette_photo() -> Photo {
        Photo {
            src: format!(
                "{PHOTO_THUMBNAILS}2/22/Cirque_de_Gourette_Pic_de_Ger.jpg/\
                 500px-Cirque_de_Gourette_Pic_de_Ger.jpg"
            ),
            width: 500,
            height: 338,
            page: "https://commons.wikimedia.org/wiki/File:Cirque_de_Gourette_Pic_de_Ger.jpg"
                .to_owned(),
            author: Some("Myrabella".to_owned()),
            licence: "cc-by-sa-3.0".to_owned(),
            licence_url: Some("https://creativecommons.org/licenses/by-sa/3.0".to_owned()),
        }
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
            ("GET", "/maplibre-contour-0.2.0.js", ok),
            ("GET", "/maplibre-gl-5.24.2.css", ok),
            ("GET", "/logo.svg", ok),
            ("GET", "/favicon.svg", ok),
            ("GET", "/ubac-preview.png", ok),
            ("GET", "/sitemap.xml", ok),
            ("GET", "/robots.txt", not_found),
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
        for directive in ["object-src", "base-uri", "frame-ancestors"] {
            assert_eq!(sources(&policy, directive), ["'none'"], "{directive}");
        }
        assert_eq!(sources(&policy, "form-action"), ["'self'"]);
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

        assert_eq!(
            MAP_SOURCES,
            [
                CARTO_TILES,
                TERRAIN_TILES,
                SATELLITE_TILES,
                MAPTOOLKIT_TILES,
                MAPTOOLKIT_SPRITES
            ]
        );
        for directive in ["connect-src", "img-src"] {
            let allowed = sources(&policy, directive);
            for source in MAP_SOURCES {
                assert!(allowed.contains(&source), "{directive} lacks {source}");
            }
        }
    }

    // Issue #86: the Winter basemap. Every address below was read in
    // styles.maptoolkit.org/winter.json and in the TileJSON documents it names, on 2026-12-17.
    #[test]
    fn maptoolkit_is_allowed_the_hosts_of_its_winter_style_and_its_logo_only() {
        let policy = content_security_policy();
        let connect = sources(&policy, "connect-src");
        let images = sources(&policy, "img-src");

        assert_eq!(MAPTOOLKIT_STYLES, "https://styles.maptoolkit.org");
        assert_eq!(MAPTOOLKIT_TILES, "https://tiles.maptoolkit.org");
        assert_eq!(MAPTOOLKIT_GLYPHS, "https://fonts.maptoolkit.org");
        assert_eq!(MAPTOOLKIT_SPRITES, "https://icons.maptoolkit.org");
        assert_eq!(MAP_DOCUMENTS, [MAPTOOLKIT_STYLES, MAPTOOLKIT_GLYPHS]);
        for url in [
            "https://styles.maptoolkit.org/winter.json",
            "https://styles.maptoolkit.org/winter-fr.json",
            "https://styles.maptoolkit.org/winter-en.json",
            "https://styles.maptoolkit.org/winter-es.json",
            "https://tiles.maptoolkit.org/mtk-contours.json",
            "https://tiles.maptoolkit.org/raster_bathymetry.json",
            "https://tiles.maptoolkit.org/terrainrgb.json",
            "https://tiles.maptoolkit.org/naturalearth.json",
            "https://tiles.maptoolkit.org/rocks.json",
            "https://tiles.maptoolkit.org/v71553a6bebf9/mtk-contours/14/8157/6021.mvt",
            "https://tiles.maptoolkit.org/v01072026/raster_bathymetry/9/254/188.webp",
            "https://tiles.maptoolkit.org/v30042026/naturalearth/6/31/23.webp",
            "https://tiles.maptoolkit.org/v01072026/rocks/14/8157/6021.png",
            "https://tiles.mapterhorn.com/12/2039/1505.webp",
            "https://fonts.maptoolkit.org/Alegreya%20Regular/0-255.pbf",
            "https://icons.maptoolkit.org/sprite.json",
            "https://icons.maptoolkit.org/nature~hsl_185_40_91@2x.png",
        ] {
            assert!(allowed_by(&connect, url), "connect-src refuses {url}");
        }
        // A tile or a sprite may be loaded as an image; a style and a glyph never are.
        for url in [
            "https://tiles.maptoolkit.org/v01072026/rocks/14/8157/6021.png",
            "https://icons.maptoolkit.org/sprite@2x.png",
            MAPTOOLKIT_LOGO,
        ] {
            assert!(
                allowed_by(&images, url) || images.contains(&url),
                "img-src refuses {url}"
            );
        }
        for url in [
            "https://styles.maptoolkit.org/winter.json",
            "https://fonts.maptoolkit.org/Alegreya%20Regular/0-255.pbf",
        ] {
            assert!(!allowed_by(&images, url), "img-src allows {url}");
        }
        // Nothing else of Maptoolkit: neither its site, its other hosts nor the fonts of its
        // legend control, which the style names and the site does not use.
        for url in [
            "https://www.maptoolkit.org/tos",
            "https://www.maptoolkit.org/assets/maptoolkit-attribution.png",
            "https://maptoolkit.org/",
            "https://static.maptoolkit.net/webfonts/webfonts.css",
            "https://routing.maptoolkit.net/route",
            "https://tiles.maptoolkit.org.example.org/rocks.json",
        ] {
            assert!(!allowed_by(&connect, url), "connect-src allows {url}");
        }
        let maptoolkit: Vec<&str> = policy
            .split([' ', ';'])
            .filter(|word| word.contains("maptoolkit"))
            .collect();
        assert_eq!(
            maptoolkit,
            [
                MAPTOOLKIT_TILES,
                MAPTOOLKIT_SPRITES,
                MAPTOOLKIT_LOGO,
                MAPTOOLKIT_TILES,
                MAPTOOLKIT_SPRITES,
                MAPTOOLKIT_STYLES,
                MAPTOOLKIT_GLYPHS
            ],
            "img-src: tiles, sprites and the logo; connect-src: tiles, sprites, styles, glyphs"
        );
        // Each page with a map holds the logo in a `<template>`, at the address the policy
        // allows, with the link the attribution rules ask for and no height under 24 px.
        for (name, page) in [
            ("resort.html", include_str!("../../../web/resort.html")),
            ("country.html", include_str!("../../../web/country.html")),
            ("map.html", include_str!("../../../web/map.html")),
        ] {
            assert!(
                page.contains(&format!(
                    "<template id=\"maptoolkit-logo\"><a class=\"maptoolkit\" \
                     href=\"https://www.maptoolkit.org/\" target=\"_blank\" rel=\"noopener\">\
                     <img src=\"{MAPTOOLKIT_LOGO}\" alt=\"Maptoolkit\" height=\"24\"></a></template>"
                )),
                "{name} lost the Maptoolkit logo"
            );
        }
        assert!(
            include_str!("../../../web/style.css")
                .contains(".maptoolkit img{height:24px;width:auto}"),
            "style.css lets the Maptoolkit logo go under 24 px"
        );
    }

    // The basemap choice is written once, in the shared script: the address of each basemap,
    // a text credit that never folds under Maptoolkit, and a choice kept in the browser alone.
    #[test]
    fn shared_script_reads_both_basemaps_and_keeps_the_credit_of_maptoolkit_open() {
        for expected in [
            "'https://styles.maptoolkit.org/winter' + (WINTER_LANGS.includes(LANG) ? '-' + LANG : '') + '.json'",
            ": location.origin + '/map/style.json';",
            "new maplibregl.AttributionControl({compact: shown !== WINTER, customAttribution: MAPLIBRE_CREDIT})",
            "carte.addControl(winterLogo, 'bottom-left')",
            "const winterLogo = logoControl('#maptoolkit-logo');",
            "localStorage.getItem(BASEMAP_KEY) === WINTER ? WINTER : CARTO",
            "status.textContent = T.basemap_failed",
        ] {
            assert!(
                SCRIPT_COMMON.contains(expected),
                "common.js lost: {expected}"
            );
        }
        // The site has three languages, and Maptoolkit has a Winter style in each.
        for lang in Lang::ALL {
            assert!(
                SCRIPT_COMMON.contains(&format!("'{}'", lang.code())),
                "common.js lost the Winter style in {lang}"
            );
        }
        for (name, script) in [
            ("common.js", SCRIPT_COMMON),
            ("country.js", include_str!("../../../web/country.js")),
            ("station.js", include_str!("../../../web/station.js")),
            ("map.js", include_str!("../../../web/map.js")),
        ] {
            for storage in ["document.cookie", "sessionStorage", "indexedDB"] {
                assert!(!script.contains(storage), "{name} uses {storage}");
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
            "type: 'raster-dem', encoding: 'terrarium', tileSize: 512, maxzoom: 16,",
            "const TERRAIN_TILES = 'https://tiles.mapterhorn.com/{z}/{x}/{y}.webp';",
            "tiles: [TERRAIN_TILES], attribution: terrainCredit()",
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

    // The library of the contour lines starts its own worker from a `blob:` URL, which
    // `worker-src 'self'` refuses: the script must keep it on the main thread. Its tiles go
    // through a protocol of the page and are fetched from Mapterhorn, already allowed.
    #[test]
    fn contour_lines_start_no_worker_the_policy_refuses() {
        assert_eq!(
            sources(&content_security_policy(), "worker-src"),
            ["'self'"]
        );
        assert!(SCRIPT_COMMON.contains("url: TERRAIN_TILES, encoding: 'terrarium', maxzoom: 14,"));
        assert!(SCRIPT_COMMON.contains("sparse: true, worker: false}"));
    }

    // Issue #128: the photo of a station page is the one image of Wikimedia the policy allows,
    // a thumbnail of Commons, and the page writes it at an address the policy allows.
    #[test]
    fn photo_is_allowed_from_the_thumbnails_of_commons_only() {
        let policy = content_security_policy();
        let images = sources(&policy, "img-src");

        assert_eq!(
            PHOTO_THUMBNAILS,
            "https://upload.wikimedia.org/wikipedia/commons/thumb/"
        );
        assert!(images.contains(&PHOTO_THUMBNAILS), "img-src: {images:?}");
        for url in [
            "https://upload.wikimedia.org/wikipedia/commons/2/22/A.jpg",
            "https://upload.wikimedia.org/wikipedia/en/thumb/2/22/A.jpg/500px-A.jpg",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/2/22/A.jpg/500px-A.jpg",
            "https://commons.wikimedia.org/wiki/File:A.jpg",
            "https://upload.wikimedia.org.example.org/wikipedia/commons/thumb/A.jpg",
        ] {
            assert!(!allowed_by(&images, url), "img-src allows {url}");
        }
        let wikimedia: Vec<&str> = policy
            .split([' ', ';'])
            .filter(|word| word.contains("wikimedia") || word.contains("wikipedia"))
            .collect();
        assert_eq!(wikimedia, [PHOTO_THUMBNAILS], "img-src alone, one source");

        let (_, page) = pages()
            .into_iter()
            .find(|(name, _)| *name == "resort.html")
            .expect("should write the station page");
        let photos: Vec<&str> = attribute_values(&page, "src")
            .into_iter()
            .filter(|address| address.contains("wikimedia"))
            .collect();
        assert_eq!(photos.len(), 1, "photos of the page: {photos:?}");
        for photo in photos {
            assert!(allowed_by(&images, photo), "img-src refuses {photo}");
        }
    }

    // Issue #16: the server asks Open-Meteo and Wikipedia, the browser asks the site.
    #[test]
    fn browser_is_allowed_its_own_origin_and_the_map_sources_only() {
        let policy = content_security_policy();

        assert_eq!(
            sources(&policy, "connect-src"),
            [
                "'self'",
                CARTO_TILES,
                TERRAIN_TILES,
                SATELLITE_TILES,
                MAPTOOLKIT_TILES,
                MAPTOOLKIT_SPRITES,
                MAPTOOLKIT_STYLES,
                MAPTOOLKIT_GLYPHS
            ]
        );
        let connect = sources(&policy, "connect-src").join(" ");
        for host in ["overpass", "wikipedia", "wikimedia", "open-meteo"] {
            assert!(
                !connect.contains(host),
                "connect-src names {host}: {connect}"
            );
        }
        // The path of the thumbnails of Commons holds `/wikipedia/`: the hosts are checked.
        for host in [
            "overpass",
            "wikipedia.org",
            "open-meteo",
            "commons.wikimedia",
        ] {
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
        // The server writes the table of the domain: a failed load leaves it as it is, and the
        // link to the piste maps hidden.
        assert!(
            script.contains("plan.hidden = false;"),
            "station.js lost the link to the piste maps"
        );
        assert!(
            !script.contains("replaceChildren("),
            "station.js writes over the page"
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
        // The shared script reads one thing: the style of a basemap, whose address is the relay
        // of the site or the Winter style of Maptoolkit.
        assert_eq!(SCRIPT_COMMON.matches("fetch(").count(), 1);
        assert!(SCRIPT_COMMON.contains("await fetch(basemapUrl(name))"));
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
        assert_eq!(
            found, 2,
            "addresses the scripts call: Winter style, terrain"
        );
        for url in [
            "https://overpass-api.de/api/interpreter",
            "https://fr.wikipedia.org/w/api.php",
        ] {
            assert!(!allowed_by(&connect, url), "connect-src allows {url}");
        }
    }

    /// Opening of a block of structured data.
    const JSON_LD: &str = "<script type=\"application/ld+json\">";

    /// `page` without its blocks of structured data, and the bodies of those blocks.
    fn without_structured_data(page: &str) -> (String, Vec<&str>) {
        let mut parts = page.split(JSON_LD);
        let mut rest = parts.next().unwrap_or_default().to_owned();
        let mut bodies = Vec::new();
        for part in parts {
            let (body, after) = part
                .split_once("</script>")
                .expect("should close the block of structured data");
            bodies.push(body);
            rest.push_str(after);
        }
        (rest, bodies)
    }

    #[test]
    fn pages_hold_no_inline_script_style_or_handler() {
        for (name, page) in pages() {
            // The structured data of a station page is a data block: no browser runs it, and
            // its body holds no `<`, so no text in it can close the element and start markup.
            let (page, blocks) = without_structured_data(&page);
            let expected = if name.starts_with("resort.html") {
                2
            } else {
                0
            };
            assert_eq!(blocks.len(), expected, "{name}: blocks of structured data");
            for block in blocks {
                assert!(!block.contains('<'), "{name}: a block holds a <: {block}");
                serde_json::from_str::<serde_json::Value>(block)
                    .expect("should be a JSON document");
            }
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
            // The station page alone draws contour lines: it has one script more.
            let expected = match (without_script, name.starts_with("resort.html")) {
                (true, _) => 1,
                (false, true) => 6,
                (false, false) => 5,
            };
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
