// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The map: the relay of the Carto style, which keeps the key on the server, and the relay of the
//! OpenSnowMap piste tiles.
use crate::cache::CACHE_DAY;
use crate::upstream::{CLIENT, Upstream, journal};
use axum::{
    extract::{Path, State},
    http::{HeaderValue, StatusCode, header},
};

/// Basemap style, hosted by Carto.
const CARTO_STYLE: &str = "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json";

/// Upstream URL of the Carto style. With no key there is no `key` parameter at all; with a key,
/// `Url` percent-encodes it, so none of its characters can change the meaning of the URL.
fn carto_style_url(key: &str) -> reqwest::Url {
    let mut url = reqwest::Url::parse(CARTO_STYLE).expect("should parse the Carto style URL");
    if !key.is_empty() {
        url.query_pairs_mut().append_pair("key", key);
    }
    url
}

/// Relay of the Carto style: the key stays on the server, the browser only receives the JSON.
/// Carto serves the tiles, sprite and fonts of the style without a key, so the browser loads them
/// directly. The answer holds no key either, so it can be cached under its public address.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn map_style(
    State(upstream): State<Upstream>,
) -> Result<([(header::HeaderName, HeaderValue); 2], Vec<u8>), StatusCode> {
    let style = async {
        let response = CLIENT
            .get(carto_style_url(&upstream.carto_key))
            .send()
            .await?
            .error_for_status()?;
        let content_type = response.headers().get(header::CONTENT_TYPE).cloned();
        Ok::<_, reqwest::Error>((content_type, response.bytes().await?))
    };
    // `without_url`: the upstream URL holds the key, which must not end up in the log.
    let (content_type, style) = style.await.map_err(|e| {
        journal(&format!("Carto style: {}", e.without_url()));
        StatusCode::BAD_GATEWAY
    })?;
    let content_type =
        content_type.unwrap_or(HeaderValue::from_static("application/json; charset=utf-8"));
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, HeaderValue::from_static(CACHE_DAY)),
        ],
        style.to_vec(),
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
    use super::{ZOOM_MAX, carto_style_url, tuile_existe};

    #[test]
    fn carto_style_url_without_key_has_no_parameter() {
        let url = carto_style_url("");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json"
        );
        assert_eq!(url.query(), None, "no parameter expected without a key");
    }

    #[test]
    fn carto_style_url_holds_the_key() {
        let url = carto_style_url("abc-123_X.y");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json?key=abc-123_X.y"
        );
    }

    #[test]
    fn carto_style_url_encodes_the_key() {
        let key = "a&b=c#d é/?";

        let url = carto_style_url(key);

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
