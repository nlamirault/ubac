// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The files embedded in the binary and their routes: the style sheet, the scripts, the logos, the
//! fonts and MapLibre.
use crate::cache::{CACHE_DAY, CACHE_SITE, CACHE_YEAR};
use crate::stations::{STATIONS, Station, nom_pays};
use axum::{
    extract::Path,
    http::{StatusCode, header},
};
use serde_json::Value;
use std::sync::LazyLock;

/// Ligne `const PAYS = {…};` du script partagé : les pays des stations, dans l'ordre du fichier,
/// avec les noms de `nom_pays`. Le navigateur n'a pas d'autre liste : il ne peut pas afficher un
/// autre nom que le serveur.
fn script_pays(stations: &[Station]) -> String {
    let mut codes: Vec<&str> = Vec::new();
    for s in stations {
        if !codes.contains(&s.pays.as_str()) {
            codes.push(&s.pays);
        }
    }
    let noms: Vec<String> = codes
        .iter()
        .map(|code| format!("{}:{}", Value::from(*code), Value::from(nom_pays(code))))
        .collect();
    format!("const PAYS = {{{}}};\n", noms.join(","))
}

/// Script partagé tel qu'il est servi : la ligne des pays, puis `commun.js`.
pub(crate) static SCRIPT_COMMUN: LazyLock<String> =
    LazyLock::new(|| script_pays(&STATIONS) + include_str!("../web/commun.js"));

/// A text file embedded in the binary, with its `Content-Type` and `Cache-Control` headers.
pub(crate) type Text = ([(header::HeaderName, &'static str); 2], &'static str);

pub(crate) async fn style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_SITE),
        ],
        include_str!("../web/style.css"),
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
    svg(include_str!("../assets/logo/ubac-dark.svg"))
}

/// Icône d'onglet ; elle suit seule le thème clair ou sombre du navigateur.
pub(crate) async fn favicon() -> Svg {
    svg(include_str!("../assets/logo/favicon.svg"))
}

pub(crate) type Police = ([(header::HeaderName, &'static str); 2], &'static [u8]);

/// Polices des pages, servies par le site : le navigateur n'appelle plus Google Fonts. Le nom
/// du fichier porte la version de la police ; une nouvelle version change donc d'adresse, et le
/// navigateur peut garder le fichier un an sans le redemander.
pub(crate) async fn police(Path(fichier): Path<String>) -> Result<Police, StatusCode> {
    let octets: &'static [u8] = match fichier.as_str() {
        "bricolage-grotesque-1.001-latin.woff2" => {
            include_bytes!("../assets/fonts/bricolage-grotesque-1.001-latin.woff2")
        }
        "bricolage-grotesque-1.001-latin-ext.woff2" => {
            include_bytes!("../assets/fonts/bricolage-grotesque-1.001-latin-ext.woff2")
        }
        "dm-sans-4.004-latin.woff2" => include_bytes!("../assets/fonts/dm-sans-4.004-latin.woff2"),
        "dm-sans-4.004-latin-ext.woff2" => {
            include_bytes!("../assets/fonts/dm-sans-4.004-latin-ext.woff2")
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

/// Script shared by the pages. It holds no key: the map loads its style from /map/style.json.
pub(crate) async fn commun() -> Text {
    script(CACHE_SITE, SCRIPT_COMMUN.as_str())
}

/// Script of the home page. The script of each page is a file and not a `<script>` block of the
/// page, so that the Content-Security-Policy can refuse every inline script.
pub(crate) async fn home_script() -> Text {
    script(CACHE_SITE, include_str!("../web/home.js"))
}

/// Script of a country page.
pub(crate) async fn country_script() -> Text {
    script(CACHE_SITE, include_str!("../web/country.js"))
}

/// Script of a station page.
pub(crate) async fn station_script() -> Text {
    script(CACHE_SITE, include_str!("../web/station.js"))
}

/// MapLibre GL JS, served by the site: the browser no longer calls a CDN, and the policy names no
/// third-party origin for scripts. The files are the ones of the release, unchanged; see
/// `assets/maplibre/README.md`. This is the "CSP" build of MapLibre: its worker is a file of the
/// site, where the default build starts it from a `blob:` URL that the policy would have to allow.
/// The version is part of each address, as for the fonts.
pub(crate) async fn maplibre_script() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../assets/maplibre/maplibre-gl-csp-4.7.1.js"),
    )
}

/// Worker of MapLibre, started by `carteStation` in `commun.js`.
pub(crate) async fn maplibre_worker() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../assets/maplibre/maplibre-gl-csp-worker-4.7.1.js"),
    )
}

/// Style sheet of MapLibre.
pub(crate) async fn maplibre_style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_YEAR),
        ],
        include_str!("../assets/maplibre/maplibre-gl-4.7.1.css"),
    )
}

#[cfg(test)]
mod tests {
    use super::{commun, script_pays};
    use crate::stations::{STATIONS, lire_stations, nom_pays};
    use serde_json::json;

    #[test]
    fn un_pays_absent_du_fichier_a_un_nom_sans_changement_de_code() {
        let stations = lire_stations(
            r#"[
                {"slug": "grandvalira", "nom": "Grandvalira", "pays": "AD", "lat": 42.54, "lon": 1.73, "alt": 2100},
                {"slug": "verbier", "nom": "Verbier", "pays": "CH", "lat": 46.1, "lon": 7.23, "alt": 2200},
                {"slug": "pal-arinsal", "nom": "Pal Arinsal", "pays": "AD", "lat": 42.57, "lon": 1.48, "alt": 1900}
            ]"#,
        )
        .expect("should parse the test stations");
        for s in &stations {
            assert!(
                STATIONS.iter().all(|suivie| suivie.pays != s.pays),
                "{} est déjà dans stations.json : prendre un autre pays",
                s.pays
            );
        }

        let script = script_pays(&stations);

        assert_eq!(nom_pays("AD"), "Andorre");
        assert_eq!(nom_pays("CH"), "Suisse");
        assert_eq!(
            script,
            "const PAYS = {\"AD\":\"Andorre\",\"CH\":\"Suisse\"};\n"
        );
    }

    #[tokio::test]
    async fn le_script_partage_tient_ses_pays_du_serveur() {
        let (_, script) = commun().await;

        assert!(
            script.starts_with(&script_pays(&STATIONS)),
            "la ligne des pays ouvre le script"
        );
        assert_eq!(
            script.matches("const PAYS").count(),
            1,
            "une seule liste de pays"
        );
        for s in STATIONS.iter() {
            let entree = format!("{}:{}", json!(s.pays), json!(nom_pays(&s.pays)));
            assert!(script.contains(&entree), "pays absent du script : {entree}");
        }
    }

    #[tokio::test]
    async fn shared_script_holds_no_key_and_no_placeholder() {
        let (_, script) = commun().await;

        assert!(!script.contains("__"), "a placeholder was left in place");
        assert!(!script.contains("CLE_CARTO"), "the key constant is back");
        assert!(!script.contains("key="), "a key parameter is left");
        assert!(
            !script.contains("cartocdn.com"),
            "the browser would call Carto without the relay"
        );
        assert!(script.contains("'/map/style.json'"), "style relay");
    }
}
