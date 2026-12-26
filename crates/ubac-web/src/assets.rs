// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The files embedded in the binary and their routes: the style sheet, the scripts, the logos, the
//! preview image of the pages, the fonts and MapLibre.
use crate::cache::{CACHE_DAY, CACHE_SITE, CACHE_YEAR};
use axum::{
    extract::Path,
    http::{StatusCode, header},
};

/// Script shared by the pages that show a map, as it is served.
pub(crate) const SCRIPT_COMMON: &str = include_str!("../../../web/common.js");

/// A text file embedded in the binary, with its `Content-Type` and `Cache-Control` headers.
pub(crate) type Text = ([(header::HeaderName, &'static str); 2], &'static str);

pub(crate) async fn style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_SITE),
        ],
        include_str!("../../../web/style.css"),
    )
}

pub(crate) type Svg = Text;

fn svg(image: &'static str) -> Svg {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, CACHE_DAY),
        ],
        image,
    )
}

/// Logo du bandeau : la variante pour fond sombre.
pub(crate) async fn logo() -> Svg {
    svg(include_str!("../../../assets/logo/ubac-dark.svg"))
}

/// Icône d'onglet ; elle suit seule le thème clair ou sombre du navigateur.
pub(crate) async fn favicon() -> Svg {
    svg(include_str!("../../../assets/logo/favicon.svg"))
}

/// The preview image of the pages, as `hack/preview-image.sh` writes it: the mark of the logo on
/// the ground of the band, 1200 x 630. Link previews show a PNG or a JPEG, never an SVG.
pub(crate) const PREVIEW_IMAGE: &[u8] = include_bytes!("../../../assets/logo/ubac-preview.png");

/// Address of [`PREVIEW_IMAGE`], which every page names in its `og:image`.
pub(crate) const PREVIEW_IMAGE_PATH: &str = "/ubac-preview.png";

/// Width of [`PREVIEW_IMAGE`] in pixels, given in `og:image:width`: the size link previews ask
/// for, with [`PREVIEW_IMAGE_HEIGHT`].
pub(crate) const PREVIEW_IMAGE_WIDTH: u32 = 1200;

/// Height of [`PREVIEW_IMAGE`] in pixels, given in `og:image:height`.
pub(crate) const PREVIEW_IMAGE_HEIGHT: u32 = 630;

/// A binary file embedded in the binary, with its `Content-Type` and `Cache-Control` headers.
pub(crate) type Bytes = ([(header::HeaderName, &'static str); 2], &'static [u8]);

/// The preview image of the pages: [`PREVIEW_IMAGE`]. It changes with a deployment only, as the
/// logos do.
pub(crate) async fn preview_image() -> Bytes {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, CACHE_DAY),
        ],
        PREVIEW_IMAGE,
    )
}

pub(crate) type Police = Bytes;

/// Polices des pages, servies par le site : le navigateur n'appelle plus Google Fonts. Le nom
/// du fichier porte la version de la police ; une nouvelle version change donc d'adresse, et le
/// navigateur peut garder le fichier un an sans le redemander.
pub(crate) async fn police(Path(fichier): Path<String>) -> Result<Police, StatusCode> {
    let octets: &'static [u8] = match fichier.as_str() {
        "bricolage-grotesque-1.001-latin.woff2" => {
            include_bytes!("../../../assets/fonts/bricolage-grotesque-1.001-latin.woff2")
        }
        "bricolage-grotesque-1.001-latin-ext.woff2" => {
            include_bytes!("../../../assets/fonts/bricolage-grotesque-1.001-latin-ext.woff2")
        }
        "dm-sans-4.004-latin.woff2" => {
            include_bytes!("../../../assets/fonts/dm-sans-4.004-latin.woff2")
        }
        "dm-sans-4.004-latin-ext.woff2" => {
            include_bytes!("../../../assets/fonts/dm-sans-4.004-latin-ext.woff2")
        }
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok((
        [
            (header::CONTENT_TYPE, "font/woff2"),
            (header::CACHE_CONTROL, CACHE_YEAR),
        ],
        octets,
    ))
}

/// A script embedded in the binary, sent with `cache_control`.
fn script(cache_control: &'static str, source: &'static str) -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache_control),
        ],
        source,
    )
}

/// Script shared by the country page and the station page: the MapLibre map. It holds no key: the
/// map loads its style from /map/style.json.
pub(crate) async fn common_script() -> Text {
    script(CACHE_SITE, SCRIPT_COMMON)
}

/// Script of a country page: the search box and the map of its stations. The script of each page
/// is a file and not a `<script>` block of the page, so that the Content-Security-Policy can
/// refuse every inline script. The home page and the About page have no script.
pub(crate) async fn country_script() -> Text {
    script(CACHE_SITE, include_str!("../../../web/country.js"))
}

/// Script of the map of every station: its markers, their groups, the card of a station and the
/// position of the visitor.
pub(crate) async fn map_script() -> Text {
    script(CACHE_SITE, include_str!("../../../web/map.js"))
}

/// Script of a station page: its map, the 3D view and the pistes.
pub(crate) async fn station_script() -> Text {
    script(CACHE_SITE, include_str!("../../../web/station.js"))
}

/// MapLibre GL JS, served by the site: the browser no longer calls a CDN, and the policy names no
/// third-party origin for scripts. The files are the ones of the release, unchanged; see
/// `assets/maplibre/README.md`. This is the "CSP" build of MapLibre: its worker is a file of the
/// site, where the default build starts it from a `blob:` URL that the policy would have to allow.
/// The version is part of each address, as for the fonts.
pub(crate) async fn maplibre_script() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../../../assets/maplibre/maplibre-gl-csp-5.24.2.js"),
    )
}

/// Worker of MapLibre, started by `carteStation` in `common.js`.
pub(crate) async fn maplibre_worker() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../../../assets/maplibre/maplibre-gl-csp-worker-5.24.2.js"),
    )
}

/// maplibre-contour, which draws the contour lines of the map of a station from the elevation
/// tiles, in the browser. The file is the one of the release, unchanged; see
/// `assets/maplibre-contour/README.md`. `common.js` keeps it on the main thread: its own worker
/// starts from a `blob:` URL, which the policy refuses.
pub(crate) async fn contour_script() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../../../assets/maplibre-contour/maplibre-contour-0.2.0.js"),
    )
}

/// Style sheet of MapLibre.
pub(crate) async fn maplibre_style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_YEAR),
        ],
        include_str!("../../../assets/maplibre/maplibre-gl-5.24.2.css"),
    )
}

#[cfg(test)]
mod tests {
    use super::{PREVIEW_IMAGE, PREVIEW_IMAGE_HEIGHT, PREVIEW_IMAGE_WIDTH, common_script};

    /// The eight bytes every PNG file opens with.
    const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

    /// A big-endian number of four bytes of `bytes`, from `start`.
    fn four_bytes(bytes: &[u8], start: usize) -> u32 {
        let read: [u8; 4] = bytes[start..start + 4]
            .try_into()
            .expect("should hold four bytes there");
        u32::from_be_bytes(read)
    }

    // The head of a page gives the size of the image: it must be the size of the file. A PNG
    // opens with its signature, then its IHDR chunk: length, type, width, height.
    #[test]
    fn preview_image_is_a_png_of_the_size_the_pages_give() {
        assert_eq!(PREVIEW_IMAGE[..8], PNG_SIGNATURE, "not a PNG file");
        assert_eq!(&PREVIEW_IMAGE[12..16], b"IHDR", "first chunk");

        let size = (four_bytes(PREVIEW_IMAGE, 16), four_bytes(PREVIEW_IMAGE, 20));

        assert_eq!(size, (PREVIEW_IMAGE_WIDTH, PREVIEW_IMAGE_HEIGHT));
        assert_eq!(size, (1200, 630), "the size link previews ask for");
    }

    #[tokio::test]
    async fn shared_script_holds_no_key_and_no_placeholder() {
        let (_, script) = common_script().await;

        assert!(!script.contains("__"), "a placeholder was left in place");
        assert!(!script.contains("CLE_CARTO"), "the key constant is back");
        assert!(!script.contains("key="), "a key parameter is left");
        assert!(
            !script.contains("cartocdn.com"),
            "the browser would call Carto without the relay"
        );
        assert!(script.contains("'/map/style.json'"), "style relay");
    }

    // The server writes the names of the countries into the pages: no script holds a list.
    #[tokio::test]
    async fn shared_script_holds_no_list_of_countries() {
        let (_, script) = common_script().await;

        assert!(
            !script.contains("const PAYS"),
            "the list of countries is back"
        );
    }
}
