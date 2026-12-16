// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The map: the relay of the Carto style, which keeps the Carto key on the server and adds the
//! MapTiler satellite imagery, and the relay of the OpenSnowMap piste tiles.
use crate::cache::CACHE_DAY;
use crate::upstream::{CLIENT, Upstream, journal};
use axum::{
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
};
use core::fmt;
use serde_json::{Value, json};

/// Basemap style, hosted by Carto.
pub(crate) const CARTO_STYLE: &str = "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json";

/// Upstream URL of the Carto style at `endpoint`. With no key there is no `key` parameter at all;
/// with a key, `Url` percent-encodes it, so none of its characters can change the meaning of the
/// URL. `None` when `endpoint` is not a URL.
fn carto_style_url(endpoint: &str, key: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(endpoint).ok()?;
    if !key.is_empty() {
        url.query_pairs_mut().append_pair("key", key);
    }
    Some(url)
}

/// Where the MapTiler satellite tiles are, the dataset `satellite-v2`: JPEG tiles from zoom 0 to
/// 22 (docs.maptiler.com/schema-raster/satellite, read on 2026-12-16). The
/// Content-Security-Policy allows this address and nothing else of MapTiler but its logo.
pub(crate) const SATELLITE_TILES: &str = "https://api.maptiler.com/tiles/satellite-v2/";

/// Finest zoom of the satellite tiles: "Max zoom: 22" in the dataset definition.
const SATELLITE_MAX_ZOOM: u8 = 22;

/// Width of a satellite tile, in pixels. The dataset definition does not give it, and the
/// TileJSON that does needs a key: 512 is what MapTiler calls its standard for raster tiles
/// (docs.maptiler.com/guides/map-reference/raster-tile-sizes, read on 2026-12-16). Were the
/// tiles 256 pixels wide, the imagery would only be less sharp, with fewer tiles asked for.
const SATELLITE_TILE_SIZE: u16 = 512;

/// The credit MapTiler requires on every map that shows its tiles, with its two links
/// (docs.maptiler.com/guides/map-design/attribution/add-attribution, read on 2026-12-16).
/// MapLibre writes it under the map while a layer of the source is visible.
const SATELLITE_ATTRIBUTION: &str = "<a href=\"https://www.maptiler.com/copyright/\" \
    target=\"_blank\" rel=\"noopener\">&copy; MapTiler</a> \
    <a href=\"https://www.openstreetmap.org/copyright\" target=\"_blank\" \
    rel=\"noopener\">&copy; OpenStreetMap contributors</a>";

/// Name of the satellite source in the style: `commun.js` looks for it to draw the imagery.
const SATELLITE_SOURCE: &str = "satellite";

/// URL template of the satellite tiles, with `key`. `{z}/{x}/{y}` is written as is for MapLibre
/// to fill in; the key goes through `Url`, which percent-encodes it, so none of its characters
/// can change the meaning of the URL.
fn satellite_tiles_url(key: &str) -> String {
    let mut url = reqwest::Url::parse(SATELLITE_TILES).expect("should parse the tiles URL");
    url.query_pairs_mut().append_pair("key", key);
    let query = url.query().unwrap_or_default();
    format!("{SATELLITE_TILES}{{z}}/{{x}}/{{y}}.jpg?{query}")
}

/// Why a style did not get its satellite source.
#[derive(Debug)]
enum StyleError {
    /// The style is not JSON.
    NotJson(serde_json::Error),
    /// The style is JSON without a `sources` object.
    NoSources,
}

impl fmt::Display for StyleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotJson(e) => write!(f, "not JSON: {e}"),
            Self::NoSources => f.write_str("no `sources` object"),
        }
    }
}

/// `style` with the MapTiler satellite imagery as one more source, a raster source named
/// `satellite`. The style gets no layer here: the browser adds one, hidden, and a hidden layer
/// downloads no tile.
fn with_satellite(style: &[u8], key: &str) -> Result<Vec<u8>, StyleError> {
    let mut style: Value = serde_json::from_slice(style).map_err(StyleError::NotJson)?;
    let sources = style
        .get_mut("sources")
        .and_then(Value::as_object_mut)
        .ok_or(StyleError::NoSources)?;
    sources.insert(
        SATELLITE_SOURCE.to_owned(),
        json!({
            "type": "raster",
            "tiles": [satellite_tiles_url(key)],
            "tileSize": SATELLITE_TILE_SIZE,
            "maxzoom": SATELLITE_MAX_ZOOM,
            "attribution": SATELLITE_ATTRIBUTION,
        }),
    );
    serde_json::to_vec(&style).map_err(StyleError::NotJson)
}

/// Relay of the Carto style: the Carto key stays on the server, the browser only receives the
/// JSON. Carto serves the tiles, sprite and fonts of the style without a key, so the browser
/// loads them directly.
///
/// With a MapTiler key the style gets the satellite source, whose tile URL holds that key: the
/// browser loads the tiles itself and MapTiler restricts the key by HTTP origin, so it is public
/// by design. The answer never holds the Carto key and is the same for every visitor, so it can
/// be cached under its public address. Without a MapTiler key the style is relayed as Carto sent
/// it.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn map_style(
    State(upstream): State<Upstream>,
) -> Result<([(header::HeaderName, HeaderValue); 2], Vec<u8>), StatusCode> {
    let url = carto_style_url(&upstream.style_endpoint, &upstream.carto_key).ok_or_else(|| {
        journal("Carto style: its address is not a URL");
        StatusCode::BAD_GATEWAY
    })?;
    let style = async {
        let response = CLIENT.get(url).send().await?.error_for_status()?;
        let content_type = response.headers().get(header::CONTENT_TYPE).cloned();
        Ok::<_, reqwest::Error>((content_type, response.bytes().await?))
    };
    // `without_url`: the upstream URL holds the key, which must not end up in the log.
    let (content_type, style) = style.await.map_err(|e| {
        journal(&format!("Carto style: {}", e.without_url()));
        StatusCode::BAD_GATEWAY
    })?;
    let style = if upstream.maptiler_key.is_empty() {
        style.to_vec()
    } else {
        // A style the source cannot be added to is not a style MapLibre can draw either: a 502,
        // which nothing stores, and the next request asks Carto again.
        with_satellite(&style, &upstream.maptiler_key).map_err(|e| {
            journal(&format!("Carto style: {e}"));
            StatusCode::BAD_GATEWAY
        })?
    };
    let content_type =
        content_type.unwrap_or(HeaderValue::from_static("application/json; charset=utf-8"));
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, HeaderValue::from_static(CACHE_DAY)),
        ],
        style,
    ))
}

/// Zoom le plus fin des tuiles de pistes, le même que le `maxzoom` de la carte dans `commun.js`.
const ZOOM_MAX: u8 = 18;

/// Dit si `z`, `x`, `y` désignent une tuile qui existe : au zoom `z`, la grille compte 2^z tuiles
/// de côté.
fn tuile_existe(z: u8, x: u32, y: u32) -> bool {
    if z > ZOOM_MAX {
        return false;
    }
    let cote = 1u32 << z;
    x < cote && y < cote
}

/// Relais des tuiles OpenSnowMap : la carte 3D les charge ainsi depuis la même origine.
/// Une tuile qui n'existe pas reçoit un 404 sans appel à OpenSnowMap.
/// OpenSnowMap sends its tiles with a `max-age` that varies from one answer to the next
/// (`Cache-Control: max-age=26297` and an `ETag`, read on 2026-12-15): the relay sets its own.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn pistes(
    Path((z, x, y)): Path<(u8, u32, u32)>,
) -> Result<([(header::HeaderName, &'static str); 2], Vec<u8>), StatusCode> {
    if !tuile_existe(z, x, y) {
        return Err(StatusCode::NOT_FOUND);
    }
    let url = format!("https://tiles.opensnowmap.org/pistes/{z}/{x}/{y}.png");
    let image = async {
        CLIENT
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await
    };
    let image = image.await.map_err(|e| {
        journal(&format!("tuile {z}/{x}/{y} : {e}"));
        StatusCode::BAD_GATEWAY
    })?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, CACHE_DAY),
        ],
        image.to_vec(),
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        CARTO_STYLE, SATELLITE_TILES, StyleError, ZOOM_MAX, carto_style_url, satellite_tiles_url,
        tuile_existe, with_satellite,
    };
    use serde_json::{Value, json};

    /// The Carto style URL with `key`.
    fn style_url(key: &str) -> reqwest::Url {
        carto_style_url(CARTO_STYLE, key).expect("should parse the Carto style URL")
    }

    #[test]
    fn carto_style_url_refuses_an_address_that_is_not_a_url() {
        assert_eq!(carto_style_url("not a url", "key"), None);
    }

    #[test]
    fn satellite_tiles_url_keeps_the_template_and_holds_the_key() {
        assert_eq!(
            satellite_tiles_url("abc-123_X.y"),
            "https://api.maptiler.com/tiles/satellite-v2/{z}/{x}/{y}.jpg?key=abc-123_X.y"
        );
    }

    #[test]
    fn satellite_tiles_url_encodes_the_key() {
        let url = satellite_tiles_url("a&b=c#d é/?");

        assert_eq!(
            url,
            format!("{SATELLITE_TILES}{{z}}/{{x}}/{{y}}.jpg?key=a%26b%3Dc%23d+%C3%A9%2F%3F")
        );
    }

    #[test]
    fn style_gets_a_satellite_source_and_keeps_the_rest() {
        let carto = json!({
            "version": 8,
            "sources": {"carto": {"type": "vector", "url": "https://tiles.example/carto.json"}},
            "layers": [{"id": "background", "type": "background"}],
        });
        let bytes = serde_json::to_vec(&carto).expect("should write the style");

        let style = with_satellite(&bytes, "public-key").expect("should add the source");

        let style: Value = serde_json::from_slice(&style).expect("should be JSON");
        assert_eq!(
            style["sources"]["satellite"],
            json!({
                "type": "raster",
                "tiles": ["https://api.maptiler.com/tiles/satellite-v2/{z}/{x}/{y}.jpg?key=public-key"],
                "tileSize": 512,
                "maxzoom": 22,
                "attribution": "<a href=\"https://www.maptiler.com/copyright/\" target=\"_blank\" \
                    rel=\"noopener\">&copy; MapTiler</a> \
                    <a href=\"https://www.openstreetmap.org/copyright\" target=\"_blank\" \
                    rel=\"noopener\">&copy; OpenStreetMap contributors</a>",
            })
        );
        assert_eq!(style["sources"]["carto"], carto["sources"]["carto"]);
        assert_eq!(style["version"], carto["version"]);
        // No layer: the browser adds it hidden, so no tile is asked before a visitor wants one.
        assert_eq!(style["layers"], carto["layers"]);
    }

    #[test]
    fn style_that_is_not_json_or_has_no_sources_is_refused() {
        assert!(matches!(
            with_satellite(b"<html>", "key"),
            Err(StyleError::NotJson(_))
        ));
        for style in [r#"{"version": 8}"#, r#"{"sources": []}"#, "[]"] {
            assert!(
                matches!(
                    with_satellite(style.as_bytes(), "key"),
                    Err(StyleError::NoSources)
                ),
                "{style}"
            );
        }
    }

    #[test]
    fn carto_style_url_without_key_has_no_parameter() {
        let url = style_url("");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json"
        );
        assert_eq!(url.query(), None, "no parameter expected without a key");
    }

    #[test]
    fn carto_style_url_holds_the_key() {
        let url = style_url("abc-123_X.y");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json?key=abc-123_X.y"
        );
    }

    #[test]
    fn carto_style_url_encodes_the_key() {
        let key = "a&b=c#d é/?";

        let url = style_url(key);

        assert_eq!(url.query(), Some("key=a%26b%3Dc%23d+%C3%A9%2F%3F"));
        assert_eq!(url.fragment(), None, "the key must not open a fragment");
        assert_eq!(
            url.host_str(),
            Some("basemaps.cartocdn.com"),
            "the key must not change the host"
        );
        let parameters: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(parameters, [("key".to_owned(), key.to_owned())]);
    }

    #[test]
    fn la_tuile_unique_du_zoom_zero_existe() {
        assert!(tuile_existe(0, 0, 0), "la tuile 0/0/0 couvre le monde");
        assert!(!tuile_existe(0, 1, 0), "x = 2^0 sort de la grille");
        assert!(!tuile_existe(0, 0, 1), "y = 2^0 sort de la grille");
    }

    #[test]
    fn le_zoom_est_borne_a_dix_huit() {
        assert_eq!(ZOOM_MAX, 18);
        assert!(tuile_existe(18, 0, 0), "le zoom 18 est servi");
        assert!(!tuile_existe(19, 0, 0), "le zoom 19 n'est pas servi");
        assert!(!tuile_existe(u8::MAX, 0, 0), "un zoom énorme est refusé");
    }

    #[test]
    fn la_grille_compte_deux_puissance_z_tuiles_de_cote() {
        for z in 0..=ZOOM_MAX {
            let cote = 1u32 << z;

            assert!(
                tuile_existe(z, cote - 1, cote - 1),
                "dernière tuile, zoom {z}"
            );
            assert!(!tuile_existe(z, cote, 0), "x = 2^z au zoom {z}");
            assert!(!tuile_existe(z, 0, cote), "y = 2^z au zoom {z}");
        }
        assert!(!tuile_existe(18, u32::MAX, u32::MAX), "x et y énormes");
    }

    #[test]
    fn une_tuile_des_pyrenees_existe() {
        // Tuile qui contient La Pierre Saint-Martin au zoom 14.
        assert!(tuile_existe(14, 8157, 6021));
    }
}
