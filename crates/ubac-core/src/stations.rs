// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stations and the countries: the embedded data files, the slugs and the country names.
use crate::lang::Lang;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Station de ski, telle que décrite dans `stations.json`. Les valeurs sont approximatives.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Station {
    /// Adresse stable de la station, /{lang}/resort/{slug} : minuscules ASCII, chiffres et tirets,
    /// tirée du nom sans accents. Elle ne change plus une fois publiée.
    pub slug: String,
    /// Name of the station, as the pages show it.
    pub nom: String,
    /// Code du pays, à deux lettres.
    pub pays: String,
    /// Latitude, en degrés.
    pub lat: f64,
    /// Longitude, en degrés.
    pub lon: f64,
    /// Altitude de référence, en mètres.
    pub alt: u32,
    /// The OpenSkiData ski area of the station, named by one of its sources:
    /// `openstreetmap:relation/4631854` or `skimap.org:863`. The identifier of a ski area in
    /// OpenSkiData is a hash that changes with every build, and OpenSkiData says to join on a
    /// source identifier instead (openskidata.org, "What's in the data", read on 2026-12-16). Only
    /// the generator of the domain files reads it (`ubac-openskidata`), and it refuses
    /// a station without one. It is never written: a station is a part of the answers of
    /// /api/stations, which keep their shape.
    #[serde(default, skip_serializing)]
    pub ski_area: Option<String>,
}

/// Fichier des stations, embarqué à la compilation : ajouter une station ne demande aucun
/// changement de code. L'ordre ne compte pas pour les adresses : une station est désignée par son
/// slug, /{lang}/resort/{slug}.
/// Les Pyrénées servent de premier jeu de données, avant d'autres massifs et pays.
const DONNEES_STATIONS: &str = include_str!("../../../data/stations.json");

/// Lit la liste des stations à partir de son texte JSON.
pub fn lire_stations(texte: &str) -> serde_json::Result<Vec<Station>> {
    serde_json::from_str(texte)
}

/// Stations suivies, lues une seule fois, au premier accès.
///
/// La lecture ne peut pas échouer à l'exécution : le texte est figé dans le binaire à la
/// compilation, et le test `le_fichier_des_stations_est_lisible_et_sans_doublon` le lit en entier.
pub static STATIONS: LazyLock<Vec<Station>> = LazyLock::new(|| {
    lire_stations(DONNEES_STATIONS).expect("should parse the embedded stations.json")
});

/// Station désignée par son slug, s'il existe.
pub fn station_par_slug(slug: &str) -> Option<&'static Station> {
    STATIONS.iter().find(|s| s.slug == slug)
}

/// Slugs des stations aux anciennes adresses /station/{n}, n étant la position dans la liste
/// d'alors. Ces adresses ont été publiques : elles renvoient à l'adresse par slug. La liste est
/// figée, elle ne suit ni l'ordre ni les ajouts de `stations.json`.
const ANCIENNES_POSITIONS: [&str; 11] = [
    "la-pierre-saint-martin",
    "gourette",
    "cauterets",
    "luz-ardiden",
    "grand-tourmalet",
    "piau-engaly",
    "saint-lary",
    "peyragudes",
    "baqueira-beret",
    "ax-3-domaines",
    "les-angles",
];

/// Slug de la station qu'une ancienne adresse numérique désignait. Seule l'écriture d'origine
/// compte : « 3 », pas « 03 » ni « +3 ».
pub fn slug_ancienne_position(adresse: &str) -> Option<&'static str> {
    let n: usize = adresse.parse().ok()?;
    let slug = ANCIENNES_POSITIONS.get(n)?;
    (n.to_string() == adresse).then_some(slug)
}

/// Noms français des pays, par code à deux lettres, embarqués à la compilation. `pays.json` vient
/// du CLDR d'Unicode : cldr-json 49.0.0, `cldr-localenames-full/main/fr/territories.json`, sans les
/// variantes ni les codes qui ne désignent pas un pays. La table couvre tous les pays : une station
/// dans un pays nouveau ne demande aucun changement de code.
const DONNEES_PAYS: &str = include_str!("../../../data/pays.json");

/// English names of the same countries: `main/en/territories.json` of the same cldr-json 49.0.0,
/// kept to the codes of `pays.json`.
const COUNTRIES_EN: &str = include_str!("../../../data/countries-en.json");

/// Spanish names of the same countries: `main/es/territories.json` of the same cldr-json 49.0.0,
/// kept to the codes of `pays.json`.
const COUNTRIES_ES: &str = include_str!("../../../data/countries-es.json");

/// Lit la table des noms de pays à partir de son texte JSON.
fn lire_pays(texte: &str) -> serde_json::Result<BTreeMap<String, String>> {
    serde_json::from_str(texte)
}

/// The embedded table of country names of `lang`, as its JSON text.
const fn country_data(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => DONNEES_PAYS,
        Lang::En => COUNTRIES_EN,
        Lang::Es => COUNTRIES_ES,
    }
}

/// Noms des pays, lus une seule fois, au premier accès : one table per language, in the order
/// of [`Lang::ALL`].
///
/// La lecture ne peut pas échouer à l'exécution : le texte est figé dans le binaire à la
/// compilation, et le test `la_table_des_pays_est_lisible` le lit en entier.
static PAYS: LazyLock<Vec<(Lang, BTreeMap<String, String>)>> = LazyLock::new(|| {
    Lang::ALL
        .into_iter()
        .map(|lang| {
            let names =
                lire_pays(country_data(lang)).expect("should parse the embedded country names");
            (lang, names)
        })
        .collect()
});

/// Name of a country in `lang` from its two-letter code, whatever its case; the code itself when
/// no country has it.
pub fn country_name(lang: Lang, code: &str) -> &str {
    PAYS.iter()
        .find(|(table, _)| *table == lang)
        .and_then(|(_, names)| names.get(&code.to_ascii_uppercase()))
        .map_or(code, String::as_str)
}

/// Nom français d'un pays à partir de son code à deux lettres, sans égard à la casse ; à défaut,
/// le code lui-même.
pub fn nom_pays(code: &str) -> &str {
    country_name(Lang::Fr, code)
}

/// Stations of a country, by its two-letter code, whatever its case.
pub fn stations_in_country(code: &str) -> Vec<&'static Station> {
    STATIONS
        .iter()
        .filter(|station| station.pays.eq_ignore_ascii_case(code))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ANCIENNES_POSITIONS, DONNEES_PAYS, DONNEES_STATIONS, STATIONS, country_data, country_name,
        lire_pays, lire_stations, nom_pays, slug_ancienne_position, station_par_slug,
    };
    use crate::lang::Lang;
    use std::collections::HashSet;

    #[test]
    fn le_fichier_des_stations_est_lisible_et_sans_doublon() {
        let stations = lire_stations(DONNEES_STATIONS).expect("should parse stations.json");

        assert!(!stations.is_empty(), "aucune station dans le fichier");
        let mut noms = HashSet::new();
        let mut positions = HashSet::new();
        for s in &stations {
            assert!(!s.nom.trim().is_empty(), "station sans nom");
            assert!(
                (-90.0..=90.0).contains(&s.lat) && (-180.0..=180.0).contains(&s.lon),
                "coordonnées hors bornes : {}",
                s.nom
            );
            assert!(
                noms.insert((s.nom.to_lowercase(), s.pays.to_uppercase())),
                "station en double : {} ({})",
                s.nom,
                s.pays
            );
            assert!(
                positions.insert((s.lat.to_bits(), s.lon.to_bits())),
                "coordonnées en double : {}",
                s.nom
            );
        }
    }

    #[test]
    fn les_slugs_sont_uniques_et_bien_formes() {
        let stations = lire_stations(DONNEES_STATIONS).expect("should parse stations.json");

        let mut slugs = HashSet::new();
        for s in &stations {
            assert!(!s.slug.is_empty(), "station sans slug : {}", s.nom);
            assert!(
                s.slug
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "slug hors minuscules ASCII, chiffres et tirets : {}",
                s.slug
            );
            assert!(
                !s.slug.starts_with('-') && !s.slug.ends_with('-') && !s.slug.contains("--"),
                "tiret en trop dans le slug : {}",
                s.slug
            );
            assert!(
                slug_ancienne_position(&s.slug).is_none(),
                "slug pris pour une ancienne adresse numérique : {}",
                s.slug
            );
            assert!(slugs.insert(s.slug.as_str()), "slug en double : {}", s.slug);
        }
    }

    #[test]
    fn every_station_names_its_ski_area_by_a_source() {
        let stations = lire_stations(DONNEES_STATIONS).expect("should parse stations.json");

        let mut references = HashSet::new();
        for station in &stations {
            let reference = station
                .ski_area
                .as_deref()
                .unwrap_or_else(|| panic!("no ski area for {}", station.slug));
            let (source, id) = reference
                .split_once(':')
                .unwrap_or_else(|| panic!("ski area without a source: {reference}"));
            assert!(
                matches!(source, "openstreetmap" | "skimap.org"),
                "unknown source of a ski area: {reference}"
            );
            assert!(
                !id.is_empty(),
                "ski area without an identifier: {reference}"
            );
            assert!(
                references.insert(reference),
                "two stations share the ski area {reference}"
            );
        }
    }

    #[test]
    fn station_par_slug_ne_depend_pas_de_l_ordre() {
        for s in STATIONS.iter().rev() {
            let trouvee = station_par_slug(&s.slug).expect("station du fichier");
            assert_eq!(trouvee.nom, s.nom, "mauvaise station pour {}", s.slug);
        }
        assert!(station_par_slug("inconnue").is_none());
        assert!(station_par_slug("Gourette").is_none(), "la casse compte");
        assert!(
            station_par_slug("3").is_none(),
            "une position n'est pas un slug"
        );
    }

    #[test]
    fn les_anciennes_positions_menent_a_une_station() {
        for (n, slug) in ANCIENNES_POSITIONS.iter().enumerate() {
            assert_eq!(slug_ancienne_position(&n.to_string()), Some(*slug));
            assert!(
                station_par_slug(slug).is_some(),
                "ancienne adresse {n} sans station : {slug}"
            );
        }
        assert_eq!(slug_ancienne_position("1"), Some("gourette"));
        assert_eq!(slug_ancienne_position("8"), Some("baqueira-beret"));
        for adresse in ["11", "01", "+1", "-1", "", "gourette"] {
            assert_eq!(slug_ancienne_position(adresse), None, "adresse {adresse:?}");
        }
    }

    #[test]
    fn lire_stations_refuse_un_fichier_mal_forme() {
        assert!(lire_stations("").is_err(), "texte vide");
        assert!(
            lire_stations(r#"[{"nom": "Gourette"}]"#).is_err(),
            "champs absents"
        );
        assert!(
            lire_stations(
                r#"[{"nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800}]"#
            )
            .is_err(),
            "slug absent"
        );
        assert!(
            lire_stations(
                r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "massif": "x"}]"#
            )
            .is_err(),
            "champ inconnu"
        );
    }

    #[test]
    fn chaque_station_a_un_pays_nomme() {
        for s in STATIONS.iter() {
            assert_ne!(nom_pays(&s.pays), s.pays, "pays sans nom : {}", s.pays);
        }
    }

    #[test]
    fn la_table_des_pays_est_lisible() {
        let pays = lire_pays(DONNEES_PAYS).expect("should parse pays.json");

        assert!(pays.len() > 200, "table des pays incomplète");
        for (code, nom) in &pays {
            assert!(
                code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()),
                "code hors deux majuscules ASCII : {code}"
            );
            assert!(!nom.trim().is_empty(), "pays sans nom : {code}");
        }
    }

    #[test]
    fn nom_pays_ignore_la_casse_et_rend_le_code_inconnu() {
        assert_eq!(nom_pays("FR"), "France");
        assert_eq!(nom_pays("es"), "Espagne");
        assert_eq!(nom_pays("QQ"), "QQ", "code sans pays");
        assert_eq!(nom_pays(""), "", "code vide");
    }

    #[test]
    fn every_language_names_the_same_countries() {
        let french = lire_pays(DONNEES_PAYS).expect("should parse pays.json");

        for lang in Lang::ALL {
            let names = lire_pays(country_data(lang)).expect("should parse the country names");

            assert_eq!(
                names.keys().collect::<Vec<_>>(),
                french.keys().collect::<Vec<_>>(),
                "{lang}"
            );
            for (code, name) in &names {
                assert!(!name.trim().is_empty(), "{lang}: no name for {code}");
            }
        }
    }

    #[test]
    fn country_is_named_in_the_language_asked_for() {
        assert_eq!(country_name(Lang::Fr, "ES"), "Espagne");
        assert_eq!(country_name(Lang::En, "es"), "Spain");
        assert_eq!(country_name(Lang::Es, "ES"), "España");
        assert_eq!(country_name(Lang::Es, "FR"), "Francia");
        assert_eq!(
            country_name(Lang::En, "QQ"),
            "QQ",
            "a code without a country"
        );
    }
}
