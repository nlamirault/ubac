// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The HTML pages: the home page, the page of a country and the page of a station, with the
//! metadata the server writes into their head.
use crate::cache::{CACHE_DAY, CACHE_SITE, Cached, cached};
use crate::stations::{STATIONS, Station, nom_pays, slug_ancienne_position, station_par_slug};
use axum::{
    extract::Path,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{Html, IntoResponse, Redirect, Response},
};

/// Texte sûr à poser dans une page HTML.
fn echappe(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Nombre écrit à la française, comme `toLocaleString('fr-FR')` : une espace fine insécable
/// sépare les milliers.
fn milliers(n: u32) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{}\u{202f}{:03}", n / 1000, n % 1000)
    }
}

pub(crate) async fn accueil() -> Cached<Html<&'static str>> {
    cached(CACHE_SITE, Html(include_str!("../web/index.html")))
}

/// Tells whether `host` is a plain `host` or `host:port`. It comes from the request, so anything
/// else (user info, path, spaces, markup) is refused before it is written into a page.
fn host_is_sound(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// Origin of the request, such as `https://ubac.example`, for the absolute URLs of the head:
/// Open Graph only accepts `http://` or `https://` URLs in `og:url`. On Cloudflare the request
/// URI is absolute and gives the origin. The local server only receives a path and speaks plain
/// HTTP: the origin is then `http://` and the `Host` header. `None` when no sound host is found.
fn origin(uri: &Uri, headers: &HeaderMap) -> Option<String> {
    let (scheme, host) = match (uri.scheme_str(), uri.authority()) {
        (Some(scheme), Some(authority)) => (scheme, authority.as_str()),
        _ => ("http", headers.get(header::HOST)?.to_str().ok()?),
    };
    host_is_sound(host).then(|| format!("{scheme}://{host}"))
}

/// Page du bulletin d'un pays, si une station au moins s'y trouve. Le nom du pays est écrit ici,
/// côté serveur : le titre est lisible avant que les prévisions n'arrivent.
/// `origin` starts the canonical URL, /pays/{code} in lowercase; empty, the URL is the path alone.
pub(crate) fn page_pays(code: &str, origin: &str) -> Option<String> {
    let station = STATIONS
        .iter()
        .find(|s| s.pays.eq_ignore_ascii_case(code))?;
    let url = format!("{origin}/pays/{}", station.pays.to_ascii_lowercase());
    Some(
        include_str!("../web/pays.html")
            .replace("__PAYS__", &echappe(nom_pays(&station.pays)))
            .replace("__URL__", &echappe(&url)),
    )
}

/// Page d'une station. Nom, pays et altitude sont connus sans appel réseau : ils sont écrits ici,
/// et seuls les chiffres de la météo arrivent ensuite dans le navigateur.
/// `origin` starts the canonical URL, /station/{slug}; empty, the URL is the path alone.
pub(crate) fn page_station(slug: &str, origin: &str) -> Option<String> {
    station_par_slug(slug).map(|station| station_html(station, origin))
}

/// HTML of the page of `station`. Every value written into it is escaped, in the head (title,
/// description, Open Graph tags, canonical URL) as in the body.
fn station_html(station: &Station, origin: &str) -> String {
    let url = format!("{origin}/station/{}", station.slug);
    include_str!("../web/station.html")
        .replace("__NOM__", &echappe(&station.nom))
        .replace("__CODE__", &station.pays.to_ascii_lowercase())
        .replace("__PAYS__", &echappe(nom_pays(&station.pays)))
        .replace("__ALT__", &milliers(station.alt))
        .replace("__URL__", &echappe(&url))
}

/// Bulletin d'un pays : /pays/{code}, code à deux lettres, sans égard à la casse.
/// The page holds the origin of the request: it may be kept by a cache whose key holds the host,
/// as a browser or a proxy does, and it is never stored in the cache of the Worker.
pub(crate) async fn pays(
    Path(code): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Cached<Html<String>>, StatusCode> {
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_pays(&code, &origin)
        .map(|page| cached(CACHE_SITE, Html(page)))
        .ok_or(StatusCode::NOT_FOUND)
}

/// Page d'une station : /station/{slug}. Une ancienne adresse numérique, /station/{n}, est
/// redirigée pour de bon vers l'adresse par slug.
pub(crate) async fn fiche(Path(slug): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let origin = origin(&uri, &headers).unwrap_or_default();
    if let Some(page) = page_station(&slug, &origin) {
        return cached(CACHE_SITE, Html(page)).into_response();
    }
    match slug_ancienne_position(&slug) {
        Some(slug) => {
            cached(CACHE_DAY, Redirect::permanent(&format!("/station/{slug}"))).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::{echappe, host_is_sound, milliers, origin, page_pays, page_station, station_html};
    use crate::stations::Station;
    use axum::http::{HeaderMap, HeaderValue, Uri, header};

    #[test]
    fn page_station_ecrit_le_nom_le_pays_et_l_altitude() {
        let page = page_station("la-pierre-saint-martin", "").expect("station du fichier");
        assert!(page.contains("<h1 class=\"mot\">La Pierre Saint-Martin</h1>"));
        assert!(page.contains("<title>Ubac : La Pierre Saint-Martin, météo et pistes</title>"));
        assert!(page.contains("href=\"/pays/fr\">← France : toutes les stations</a>"));
        assert!(page.contains("Prévisions vers 1\u{202f}850 m"));
        assert!(!page.contains("__"), "il reste un repère non remplacé");
    }

    #[test]
    fn page_station_inconnue() {
        assert!(page_station("inconnue", "").is_none());
        assert!(
            page_station("0", "").is_none(),
            "une position n'est pas un slug"
        );
    }

    #[test]
    fn page_pays_ecrit_le_nom_sans_egard_a_la_casse() {
        for code in ["es", "ES"] {
            let page = page_pays(code, "").expect("pays suivi");
            assert!(page.contains("<title>Ubac : bulletin neige, Espagne</title>"));
            assert!(page.contains("Espagne : le bulletin neige, <em>jour par jour.</em>"));
            assert!(!page.contains("__"), "il reste un repère non remplacé");
        }
        assert!(page_pays("xx", "").is_none());
    }

    /// Value of the `content` attribute of the first tag that carries `marker`.
    fn head_content<'a>(page: &'a str, marker: &str) -> &'a str {
        let tag = page.split_once(marker).expect("should find the tag").1;
        let value = tag
            .split_once("content=\"")
            .expect("should carry a content attribute")
            .1;
        value.split_once('"').expect("should close the attribute").0
    }

    #[test]
    fn station_pages_have_their_own_title_and_description() {
        let gourette = page_station("gourette", "https://ubac.example").expect("known station");
        let baqueira =
            page_station("baqueira-beret", "https://ubac.example").expect("known station");

        assert!(gourette.contains("<title>Ubac : Gourette, météo et pistes</title>"));
        assert!(baqueira.contains("<title>Ubac : Baqueira Beret, météo et pistes</title>"));
        assert_eq!(
            head_content(&gourette, "name=\"description\""),
            "Gourette (France) : neige prévue et météo sur 7 jours vers 1\u{202f}800 m \
             d’altitude, avec la carte des pistes de la station."
        );
        assert_ne!(
            head_content(&gourette, "name=\"description\""),
            head_content(&baqueira, "name=\"description\""),
            "two stations share a description"
        );
        for page in [&gourette, &baqueira] {
            assert_eq!(
                head_content(page, "property=\"og:description\""),
                head_content(page, "name=\"description\""),
                "og:description differs from the description"
            );
        }
        assert_eq!(
            head_content(&baqueira, "property=\"og:title\""),
            "Ubac : Baqueira Beret, météo et pistes"
        );
    }

    #[test]
    fn station_page_points_to_its_canonical_url() {
        let page = page_station("gourette", "https://ubac.example").expect("known station");

        assert!(
            page.contains(
                "<link rel=\"canonical\" href=\"https://ubac.example/station/gourette\">"
            )
        );
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "https://ubac.example/station/gourette"
        );
        assert_eq!(head_content(&page, "property=\"og:type\""), "website");
    }

    #[test]
    fn country_page_has_its_own_head_and_a_lowercase_canonical_url() {
        let spain = page_pays("ES", "https://ubac.example").expect("known country");
        let france = page_pays("fr", "https://ubac.example").expect("known country");

        assert!(spain.contains("<link rel=\"canonical\" href=\"https://ubac.example/pays/es\">"));
        assert_eq!(
            head_content(&spain, "property=\"og:url\""),
            "https://ubac.example/pays/es"
        );
        assert_eq!(
            head_content(&spain, "property=\"og:title\""),
            "Ubac : bulletin neige, Espagne"
        );
        assert!(head_content(&spain, "name=\"description\"").contains("Espagne"));
        assert_ne!(
            head_content(&spain, "name=\"description\""),
            head_content(&france, "name=\"description\""),
            "two countries share a description"
        );
    }

    #[test]
    fn station_name_with_html_characters_is_escaped() {
        let station = Station {
            slug: "roc".to_owned(),
            nom: "Roc <b>\"d'Or\" & Cie</b>".to_owned(),
            pays: "FR".to_owned(),
            lat: 42.0,
            lon: 0.0,
            alt: 1500,
        };
        let escaped = "Roc &lt;b&gt;&quot;d'Or&quot; &amp; Cie&lt;/b&gt;";

        let page = station_html(&station, "https://ubac.example");

        assert!(
            !page.contains("<h1 class=\"mot\">Roc <b>"),
            "the name is written raw in the station heading"
        );
        assert!(!page.contains("\"d'Or\""), "a quote of the name is left");
        assert!(page.contains(&format!("<title>Ubac : {escaped}, météo et pistes</title>")));
        assert!(page.contains(&format!("<h1 class=\"mot\">{escaped}</h1>")));
        assert_eq!(
            head_content(&page, "property=\"og:title\""),
            format!("Ubac : {escaped}, météo et pistes")
        );
        for marker in ["name=\"description\"", "property=\"og:description\""] {
            assert!(
                head_content(&page, marker).starts_with(&format!("{escaped} (France)")),
                "{marker} does not carry the escaped name"
            );
        }
    }

    #[test]
    fn page_url_is_escaped() {
        let page = page_station("gourette", "http://a\"><script>&").expect("known station");

        assert!(!page.contains("<script>&"), "the origin is written raw");
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "http://a&quot;&gt;&lt;script&gt;&amp;/station/gourette"
        );
    }

    #[test]
    fn origin_comes_from_an_absolute_uri_or_from_the_host_header() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:3000"));
        let absolute = Uri::from_static("https://ubac.example/station/gourette");
        let path = Uri::from_static("/station/gourette");

        assert_eq!(
            origin(&absolute, &headers).as_deref(),
            Some("https://ubac.example"),
            "the absolute URI wins over the Host header"
        );
        assert_eq!(
            origin(&path, &headers).as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(origin(&path, &HeaderMap::new()), None, "no Host header");
    }

    #[test]
    fn origin_refuses_an_unsound_host() {
        let path = Uri::from_static("/");
        for host in [
            "",
            "a b",
            "a/b",
            "user@host",
            "a\"><script>",
            "a?b",
            "é.example",
        ] {
            let mut headers = HeaderMap::new();
            if let Ok(value) = HeaderValue::from_str(host) {
                headers.insert(header::HOST, value);
            }

            assert_eq!(origin(&path, &headers), None, "host {host:?}");
            assert!(!host_is_sound(host), "host {host:?}");
        }
        for host in ["ubac.example", "localhost:3000", "[::1]:3000"] {
            assert!(host_is_sound(host), "host {host:?}");
        }
    }

    #[test]
    fn echappe_neutralise_le_html() {
        assert_eq!(echappe("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }

    #[test]
    fn milliers_separe_par_une_espace_fine() {
        assert_eq!(milliers(950), "950");
        assert_eq!(milliers(2000), "2\u{202f}000");
        assert_eq!(milliers(1850), "1\u{202f}850");
    }
}
