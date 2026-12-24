// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stations and the countries: the embedded data files, the slugs and the country names.
use crate::domain::{DomainFigures, DumpTime, WayCategory};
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
    /// ISO 3166-2 code of the region of the station, such as `FR-64`, for a station of the
    /// catalogue (`data/stations/{country}.json`). It is never written, as `ski_area`.
    #[serde(default, skip_serializing)]
    pub region: Option<String>,
    /// The OpenSkiData ski area of the station, named by one of its sources:
    /// `openstreetmap:relation/4631854` or `skimap.org:863`. The identifier of a ski area in
    /// OpenSkiData is a hash that changes with every build, and OpenSkiData says to join on a
    /// source identifier instead (openskidata.org, "What's in the data", read on 2026-12-16). Only
    /// the generator of the domain files reads it (`ubac-openskidata`), and it refuses
    /// a station without one. It is never written: a station is a part of the answers of
    /// /api/stations, which keep their shape.
    #[serde(default, skip_serializing)]
    pub ski_area: Option<String>,
    /// The other sources of the same ski area in the OpenSkiData dump, written as `ski_area`:
    /// `skimap.org:1808`. Two stations whose ski areas share a source are fragments of one ski
    /// area ([`Station::shares_ski_area_with`]): Canaro and GrandValira, two OpenStreetMap
    /// relations of the slopes of Grandvalira, both name the Skimap.org resort 1808. `make
    /// stations` writes them into each station of the catalogue; a station of `stations.json`
    /// takes those of its station of the catalogue (see [`STATIONS`]). Empty for a ski area with
    /// one source. Never written, as `ski_area`.
    #[serde(default, skip_serializing)]
    pub other_sources: Vec<String>,
    /// Kilometres of ways of each category of the domain of the station, the lifts among them:
    /// the `km` of its domain file. This member and the four after it are the figures of the
    /// domain a station page shows and a forecast pass reads ([`DomainFigures`]), so neither
    /// reads the domain file (issue #101). `make stations` writes them into each station of the
    /// catalogue from the same computation as its domain file; a station of `stations.json`
    /// takes those of its station of the catalogue (see [`STATIONS`]). Each one is absent when
    /// the generator could not compute it. None of them is written: a station is a part of the
    /// answers of /api/stations, which keep their shape.
    #[serde(default, skip_serializing)]
    pub km: BTreeMap<WayCategory, f64>,
    /// Altitude of the lowest point of the pistes, in metres: the `bottom_m` of the domain file.
    #[serde(default, skip_serializing)]
    pub bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres: the `top_m` of the domain file.
    #[serde(default, skip_serializing)]
    pub top_m: Option<i32>,
    /// Number of lifts in operation: the `lifts` of the domain file.
    #[serde(default, skip_serializing)]
    pub lifts: Option<u32>,
    /// When OpenSkiData finished building the dump the figures come from: the `dump_built_at`
    /// of the domain file.
    #[serde(default, skip_serializing)]
    pub dump_built_at: Option<DumpTime>,
}

impl Station {
    /// The figures of the domain of the station, `None` when it has none.
    pub fn domain_figures(&self) -> Option<DomainFigures> {
        self.has_domain_figures().then(|| DomainFigures {
            km: self.km.clone(),
            bottom_m: self.bottom_m,
            top_m: self.top_m,
            lifts: self.lifts,
            dump_built_at: self.dump_built_at.clone(),
        })
    }

    /// Whether the station holds a figure of its domain.
    fn has_domain_figures(&self) -> bool {
        !self.km.is_empty()
            || self.bottom_m.is_some()
            || self.top_m.is_some()
            || self.lifts.is_some()
            || self.dump_built_at.is_some()
    }

    /// Every source of the ski area of the station: `ski_area`, then the others.
    pub fn sources(&self) -> impl Iterator<Item = &str> {
        self.ski_area
            .iter()
            .chain(&self.other_sources)
            .map(String::as_str)
    }

    /// Whether `self` and `other` are fragments of one ski area: their ski areas in the
    /// OpenSkiData dump share a source, an OpenStreetMap relation or a Skimap.org resort. The
    /// rule compares two stations and nothing more: two stations that each share a source with a
    /// third one, and none between them, are not fragments of each other.
    pub fn shares_ski_area_with(&self, other: &Self) -> bool {
        self.sources()
            .any(|source| other.sources().any(|theirs| theirs == source))
    }

    /// Takes the figures of the domain of `twin`, a station of the same ski area, when `self`
    /// holds none of its own.
    fn inherit_domain_figures(&mut self, twin: Station) {
        if self.has_domain_figures() {
            return;
        }
        self.km = twin.km;
        self.bottom_m = twin.bottom_m;
        self.top_m = twin.top_m;
        self.lifts = twin.lifts;
        self.dump_built_at = twin.dump_built_at;
    }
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

/// The stations of `stations.json`, read once: the first stations of the site, written by hand.
/// Their domain files are in the repository (`data/domains`) and embedded in the server. They
/// hold no figure of their domain: each takes those of its station of the catalogue in
/// [`STATIONS`].
///
/// La lecture ne peut pas échouer à l'exécution : le texte est figé dans le binaire à la
/// compilation, et le test `le_fichier_des_stations_est_lisible_et_sans_doublon` le lit en entier.
pub static FIRST_STATIONS: LazyLock<Vec<Station>> = LazyLock::new(|| {
    lire_stations(DONNEES_STATIONS).expect("should parse the embedded stations.json")
});

/// The catalogue files of the countries the site covers whole, embedded at compile time.
/// `make stations` writes them from the OpenSkiData dump, one file per country: a new country is
/// one line here. Their domain files are not in the repository: the server reads them from
/// where its `DomainFiles` says.
const CATALOGUES: &[&str] = &[
    include_str!("../../../data/stations/fr.json"),
    include_str!("../../../data/stations/ad.json"),
    include_str!("../../../data/stations/es.json"),
    include_str!("../../../data/stations/ch.json"),
];

/// The stations of `first` followed by those of each text of `catalogues` the list does not hold
/// yet. A station of a catalogue is left out when a station before it has its slug or its ski
/// area: the hand-written station stays, with its own place and altitude. A hand-written station
/// without a region takes the one of the catalogue station of its ski area: the region groups
/// the stations of a country page, and `stations.json` writes none.
///
/// A station before it with the same ski area, its twin, takes the figures of its domain when
/// it has none of its own: the stations of `stations.json` hold none, and each has a twin in a
/// catalogue, whose figures `make stations` writes (issue #101). It takes the other sources of
/// its ski area the same way, which tell its fragments apart (issue #128).
fn with_catalogues(first: Vec<Station>, catalogues: &[&str]) -> serde_json::Result<Vec<Station>> {
    let mut stations = first;
    for catalogue in catalogues {
        for mut station in lire_stations(catalogue)? {
            let twin = station.ski_area.as_ref().and_then(|ski_area| {
                stations
                    .iter_mut()
                    .find(|other| other.ski_area.as_ref() == Some(ski_area))
            });
            if let Some(twin) = twin {
                if twin.region.is_none() {
                    twin.region.clone_from(&station.region);
                }
                if twin.other_sources.is_empty() {
                    twin.other_sources = core::mem::take(&mut station.other_sources);
                }
                twin.inherit_domain_figures(station);
            } else if !stations.iter().any(|other| other.slug == station.slug) {
                stations.push(station);
            }
        }
    }
    Ok(stations)
}

/// Every station of the site, read once, at the first access: the stations of `stations.json`,
/// each with the figures of the domain of its station of the catalogue, then those of the
/// catalogues.
///
/// The reading cannot fail at run time: the texts are fixed in the binary at compile time, and
/// the test `every_catalogue_is_read_and_adds_stations` reads them whole.
pub static STATIONS: LazyLock<Vec<Station>> = LazyLock::new(|| {
    let first = lire_stations(DONNEES_STATIONS).expect("should parse the embedded stations.json");
    with_catalogues(first, CATALOGUES).expect("should parse the embedded station catalogues")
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

/// English names of the regions of the countries of [`CATALOGUES`], by ISO 3166-2 code such as
/// `CH-VS`: the subdivisions of France, Andorra, Spain and Switzerland in
/// `cldr-subdivisions-full/subdivisions/en/en.json` of cldr-json 49.0.0, whose key `chvs` is
/// written `CH-VS` here. A country added to [`CATALOGUES`] adds its regions to the three files.
const REGIONS_EN: &str = include_str!("../../../data/regions-en.json");

/// French names of the same regions: `common/subdivisions/fr.xml` of CLDR, tag `release-49`.
/// cldr-json leaves them out, since CLDR holds them as provisional. The generic word that opens
/// some of them is dropped ("canton de Berne" is written "Berne", "province de Lérida" is
/// written "Lérida"), as is the `²` with which CLDR tells two subdivisions of one name apart.
const REGIONS_FR: &str = include_str!("../../../data/regions-fr.json");

/// Spanish names of the same regions: `common/subdivisions/es.xml` of the same release, read as
/// the French ones ("Provincia de Huesca" is written "Huesca").
const REGIONS_ES: &str = include_str!("../../../data/regions-es.json");

/// The embedded table of region names of `lang`, as its JSON text.
const fn region_data(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => REGIONS_FR,
        Lang::En => REGIONS_EN,
        Lang::Es => REGIONS_ES,
    }
}

/// The names of the regions, read once, at the first access: one table per language, in the
/// order of [`Lang::ALL`].
///
/// The reading cannot fail at run time: the texts are fixed in the binary at compile time, and
/// the test `every_region_of_the_catalogues_is_named_in_every_language` reads them whole.
static REGIONS: LazyLock<Vec<(Lang, BTreeMap<String, String>)>> = LazyLock::new(|| {
    Lang::ALL
        .into_iter()
        .map(|lang| {
            let names =
                lire_pays(region_data(lang)).expect("should parse the embedded region names");
            (lang, names)
        })
        .collect()
});

/// Name in `lang` of a region from its ISO 3166-2 code, such as `CH-VS`, whatever its case; the
/// code itself when no region has it.
pub fn region_name(lang: Lang, code: &str) -> &str {
    REGIONS
        .iter()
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
        ANCIENNES_POSITIONS, CATALOGUES, DONNEES_PAYS, DONNEES_STATIONS, FIRST_STATIONS, STATIONS,
        country_data, country_name, lire_pays, lire_stations, nom_pays, region_data, region_name,
        slug_ancienne_position, station_par_slug, stations_in_country, with_catalogues,
    };
    use crate::domain::DumpTime;
    use crate::lang::Lang;
    use std::collections::{BTreeMap, HashSet};

    /// The lock of the slugs, as `make stations` last wrote it.
    const LOCK: &str = include_str!("../../../data/slugs.json");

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
    fn every_catalogue_is_read_and_adds_stations() {
        for catalogue in CATALOGUES {
            let stations = lire_stations(catalogue).expect("should parse the catalogue");
            assert!(!stations.is_empty(), "a catalogue without a station");
        }

        assert!(STATIONS.len() > FIRST_STATIONS.len() + 200);
        assert!(stations_in_country("fr").len() > 200);
        for (first, station) in FIRST_STATIONS.iter().zip(STATIONS.iter()) {
            assert_eq!(
                first.slug, station.slug,
                "the first stations keep their place"
            );
            assert_eq!(first.lat.to_bits(), station.lat.to_bits(), "{}", first.slug);
            assert_eq!(first.alt, station.alt, "{}", first.slug);
        }
    }

    #[test]
    fn every_station_of_the_site_has_its_own_slug_and_ski_area() {
        let mut slugs = HashSet::new();
        let mut ski_areas = HashSet::new();
        for station in STATIONS.iter() {
            assert!(
                slugs.insert(station.slug.as_str()),
                "slug twice: {}",
                station.slug
            );
            assert!(
                slug_ancienne_position(&station.slug).is_none(),
                "slug read as an old numeric address: {}",
                station.slug
            );
            let ski_area = station.ski_area.as_deref().expect("should name a ski area");
            assert!(ski_areas.insert(ski_area), "ski area twice: {ski_area}");
            assert_ne!(nom_pays(&station.pays), station.pays, "{}", station.slug);
        }
    }

    #[test]
    fn catalogue_station_already_known_is_left_out() {
        let first = lire_stations(
            r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/1"}]"#,
        )
        .expect("should read the first stations");
        let catalogue = r#"[
            {"slug": "gourette", "nom": "Same slug", "pays": "FR", "lat": 1.0, "lon": 1.0, "alt": 1, "ski_area": "openstreetmap:relation/2"},
            {"slug": "other", "nom": "Same ski area", "pays": "FR", "region": "FR-64", "lat": 2.0, "lon": 2.0, "alt": 2, "ski_area": "openstreetmap:relation/1"},
            {"slug": "artouste", "nom": "Artouste", "pays": "FR", "region": "FR-64", "lat": 3.0, "lon": 3.0, "alt": 3, "ski_area": "openstreetmap:relation/3"}
        ]"#;

        let stations = with_catalogues(first, &[catalogue]).expect("should read the catalogue");

        let names: Vec<&str> = stations.iter().map(|s| s.nom.as_str()).collect();
        assert_eq!(names, ["Gourette", "Artouste"]);
        assert_eq!(stations[1].region.as_deref(), Some("FR-64"));
        assert!(with_catalogues(Vec::new(), &["{"]).is_err());
    }

    // Issue #101: a station written by hand takes the figures of its twin of the catalogue, the
    // station of the same ski area, as it takes its region (issue #94), and keeps its own name,
    // place and altitude. A station of
    // the same slug and another ski area is another domain: it gives nothing.
    #[test]
    fn station_written_by_hand_takes_the_figures_of_its_twin() {
        let first = lire_stations(
            r#"[
                {"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/1"},
                {"slug": "artouste", "nom": "Artouste", "pays": "FR", "lat": 42.9, "lon": -0.4, "alt": 1900, "ski_area": "openstreetmap:relation/3"}
            ]"#,
        )
        .expect("should read the first stations");
        let catalogue = r#"[
            {"slug": "gourette", "nom": "Twin", "pays": "FR", "region": "FR-64", "lat": 1.0, "lon": 1.0, "alt": 1904, "ski_area": "openstreetmap:relation/1", "km": {"easy": 9.921, "remontee": 8.276}, "bottom_m": 1353, "top_m": 2455, "lifts": 12, "dump_built_at": "2026-12-16T23:43:57.227Z"},
            {"slug": "artouste", "nom": "Same slug", "pays": "FR", "lat": 2.0, "lon": 2.0, "alt": 2, "ski_area": "openstreetmap:relation/9", "bottom_m": 1, "top_m": 2, "lifts": 3}
        ]"#;

        let stations = with_catalogues(first, &[catalogue]).expect("should read the catalogue");

        let gourette = &stations[0];
        assert_eq!(
            (
                gourette.nom.as_str(),
                gourette.alt,
                gourette.region.as_deref()
            ),
            ("Gourette", 1800, Some("FR-64")),
            "the station written by hand keeps its own name and altitude, and takes the region of its twin"
        );
        let figures = gourette
            .domain_figures()
            .expect("should take the figures of its twin");
        assert_eq!(
            (figures.bottom_m, figures.top_m, figures.lifts),
            (Some(1353), Some(2455), Some(12))
        );
        assert_eq!(figures.piste_km(), Some(9.921));
        assert_eq!(
            figures.dump_built_at.as_ref().map(DumpTime::utc_day),
            Some("2026-12-16")
        );
        assert_eq!(stations.len(), 2);
        assert_eq!(
            stations[1].domain_figures(),
            None,
            "a station of the same slug and another ski area gives nothing"
        );
    }

    // A station that holds figures of its own keeps them, whatever its twin says.
    #[test]
    fn station_with_figures_of_its_own_keeps_them() {
        let first = lire_stations(
            r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/1", "lifts": 11}]"#,
        )
        .expect("should read the first stations");
        let catalogue = r#"[{"slug": "gourette", "nom": "Twin", "pays": "FR", "lat": 1.0, "lon": 1.0, "alt": 1, "ski_area": "openstreetmap:relation/1", "bottom_m": 1353, "lifts": 12}]"#;

        let stations = with_catalogues(first, &[catalogue]).expect("should read the catalogue");

        assert_eq!((stations[0].lifts, stations[0].bottom_m), (Some(11), None));
    }

    // Issue #101, on the catalogues as `make stations` wrote them: every station written by
    // hand takes the figures of its twin, so its page and its forecast need no domain file.
    #[test]
    fn every_first_station_has_the_figures_of_its_domain() {
        for first in FIRST_STATIONS.iter() {
            assert_eq!(first.domain_figures(), None, "{}", first.slug);
            let station = station_par_slug(&first.slug).expect("should be a station");
            let figures = station
                .domain_figures()
                .unwrap_or_else(|| panic!("{} has no figure: run `make stations`", first.slug));
            assert!(
                figures.bottom_m.is_some()
                    && figures.top_m.is_some()
                    && figures.lifts.is_some()
                    && figures.piste_km().is_some()
                    && figures.dump_built_at.is_some(),
                "{}: {figures:?}",
                first.slug
            );
        }
    }

    // Issue #94: the hand-written station keeps its place, and takes the region of the
    // catalogue station of its ski area, never the one of a station that only has its slug.
    #[test]
    fn hand_written_station_takes_the_region_of_its_ski_area() {
        let first = lire_stations(
            r#"[
                {"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/1"},
                {"slug": "cauterets", "nom": "Cauterets", "pays": "FR", "lat": 42.885, "lon": -0.14, "alt": 2000, "ski_area": "openstreetmap:relation/2"}
            ]"#,
        )
        .expect("should read the first stations");
        let catalogue = r#"[
            {"slug": "gourette-catalogue", "nom": "Gourette", "pays": "FR", "region": "FR-64", "lat": 1.0, "lon": 1.0, "alt": 1, "ski_area": "openstreetmap:relation/1"},
            {"slug": "cauterets", "nom": "Same slug", "pays": "FR", "region": "FR-65", "lat": 2.0, "lon": 2.0, "alt": 2, "ski_area": "openstreetmap:relation/9"}
        ]"#;

        let stations = with_catalogues(first, &[catalogue]).expect("should read the catalogue");

        let found: Vec<(&str, f64, Option<&str>)> = stations
            .iter()
            .map(|s| (s.slug.as_str(), s.lat, s.region.as_deref()))
            .collect();
        assert_eq!(
            found,
            [
                ("gourette", 42.958, Some("FR-64")),
                ("cauterets", 42.885, None)
            ]
        );
    }

    #[test]
    fn hand_written_station_takes_the_other_sources_of_its_twin() {
        let first = lire_stations(
            r#"[
                {"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/1"}
            ]"#,
        )
        .expect("should read the first stations");
        let catalogue = r#"[
            {"slug": "gourette-catalogue", "nom": "Gourette", "pays": "FR", "lat": 1.0, "lon": 1.0, "alt": 1, "ski_area": "openstreetmap:relation/1", "other_sources": ["skimap.org:863"]},
            {"slug": "alone", "nom": "Alone", "pays": "FR", "lat": 2.0, "lon": 2.0, "alt": 2, "ski_area": "openstreetmap:relation/2"}
        ]"#;

        let stations = with_catalogues(first, &[catalogue]).expect("should read the catalogue");

        let found: Vec<(&str, Vec<&str>)> = stations
            .iter()
            .map(|s| (s.slug.as_str(), s.sources().collect()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "gourette",
                    vec!["openstreetmap:relation/1", "skimap.org:863"]
                ),
                ("alone", vec!["openstreetmap:relation/2"]),
            ]
        );
    }

    // Issue #128: two stations are fragments of one ski area when their ski areas share a
    // source. Canaro and GrandValira are two OpenStreetMap relations of the slopes of
    // Grandvalira, and both name the Skimap.org resort 1808.
    #[test]
    fn canaro_and_grandvalira_are_fragments_of_one_ski_area() {
        let station = |slug| station_par_slug(slug).expect("should know the station");
        let canaro = station("canaro");
        let grandvalira = station("grandvalira");

        assert_eq!(canaro.other_sources, ["skimap.org:1808"]);
        assert!(canaro.shares_ski_area_with(grandvalira));
        assert!(grandvalira.shares_ski_area_with(canaro));
        assert!(canaro.shares_ski_area_with(canaro), "a station with itself");
        for (one, other) in [
            ("canaro", "pal-arinsal"),
            ("grandvalira", "ordino-arcalis"),
            ("val-thorens", "les-menuires"),
            ("gourette", "cauterets"),
        ] {
            assert!(
                !station(one).shares_ski_area_with(station(other)),
                "{one} and {other}"
            );
        }
    }

    #[test]
    fn stations_without_a_ski_area_share_none() {
        let stations = lire_stations(
            r#"[
                {"slug": "a", "nom": "A", "pays": "FR", "lat": 1.0, "lon": 1.0, "alt": 1},
                {"slug": "b", "nom": "B", "pays": "FR", "lat": 2.0, "lon": 2.0, "alt": 2}
            ]"#,
        )
        .expect("should read the stations");

        assert!(!stations[0].shares_ski_area_with(&stations[1]));
        assert!(!stations[0].shares_ski_area_with(&stations[0]));
    }

    // Issue #93: the Andorran catalogue is embedded whole, each station with the slug the lock
    // `data/slugs.json` keeps for its ski area.
    #[test]
    fn andorra_catalogue_adds_its_four_stations() {
        let expected = [
            ("canaro", "openstreetmap:relation/5381952"),
            ("grandvalira", "openstreetmap:relation/3445954"),
            ("ordino-arcalis", "openstreetmap:relation/4638282"),
            ("pal-arinsal", "openstreetmap:relation/4638280"),
        ];

        let andorran = stations_in_country("ad");

        let found: Vec<(&str, &str)> = andorran
            .iter()
            .map(|station| {
                let ski_area = station.ski_area.as_deref().unwrap_or_default();
                (station.slug.as_str(), ski_area)
            })
            .collect();
        assert_eq!(found, expected);
        for station in &andorran {
            assert_eq!(station.pays, "AD", "{}", station.slug);
            assert!(
                station
                    .region
                    .as_deref()
                    .is_some_and(|region| region.starts_with("AD-")),
                "should be in an Andorran parish: {}",
                station.slug
            );
            assert!(
                station_par_slug(&station.slug).is_some_and(|found| found.nom == station.nom),
                "should be reached by its slug: {}",
                station.slug
            );
        }
        assert_eq!(country_name(Lang::Fr, "ad"), "Andorre");
        assert_eq!(country_name(Lang::En, "AD"), "Andorra");
        assert_eq!(country_name(Lang::Es, "AD"), "Andorra");
    }

    // Issue #92: the Spanish catalogue is embedded whole, each station with the slug the lock
    // `data/slugs.json` keeps for its ski area. Baqueira Beret comes first: the station written
    // by hand stays, and its copy in the catalogue, which has the same slug and ski area, is
    // left out but gives it its province (issue #94).
    #[test]
    fn spain_catalogue_adds_its_stations() {
        let expected = [
            ("baqueira-beret", "openstreetmap:relation/2924735"),
            ("alto-campoo", "openstreetmap:relation/2641663"),
            ("astun", "openstreetmap:relation/4631874"),
            ("boi-taull", "openstreetmap:relation/2928027"),
            ("candanchu", "openstreetmap:relation/4631868"),
            ("cerler", "openstreetmap:relation/2927134"),
            ("espot", "openstreetmap:relation/4638630"),
            (
                "estacion-invernal-y-de-montana-san-isidro-sector-cebolledo-y-requejines",
                "openstreetmap:way/178706604",
            ),
            (
                "estacion-invernal-y-de-montana-san-isidro-sector-riopinos",
                "openstreetmap:way/808834228",
            ),
            (
                "estacion-invernal-y-de-montana-san-isidro-sector-saliencias",
                "openstreetmap:way/194973300",
            ),
            ("formigal", "openstreetmap:relation/2946764"),
            ("fuentes-de-invierno", "openstreetmap:way/13424356"),
            ("javalambre", "openstreetmap:relation/8534686"),
            ("la-covatilla", "openstreetmap:relation/6416280"),
            ("la-molina", "openstreetmap:relation/19938694"),
            ("la-pinilla", "openstreetmap:relation/3545058"),
            ("leitariegos", "openstreetmap:relation/5583740"),
            ("manzaneda", "openstreetmap:way/200619909"),
            ("masella", "openstreetmap:relation/19938775"),
            ("panticosa", "openstreetmap:relation/3545063"),
            ("port-aine", "openstreetmap:relation/4638625"),
            ("port-del-comte", "openstreetmap:way/738136889"),
            ("rasos-de-peguera", "openstreetmap:relation/3947705"),
            ("santa-ines", "openstreetmap:relation/3545062"),
            ("sierra-nevada", "openstreetmap:way/654498540"),
            ("tavascan", "openstreetmap:relation/5596421"),
            ("valdelinares", "openstreetmap:relation/8534693"),
            ("valdesqui", "openstreetmap:relation/6134892"),
            ("valdezcaray", "openstreetmap:way/843625525"),
            ("valgrande-pajares", "openstreetmap:relation/1462651"),
            ("vall-de-nuria", "openstreetmap:relation/3949536"),
            ("vallter-2000", "openstreetmap:relation/7811657"),
        ];

        let spanish = stations_in_country("es");

        let found: Vec<(&str, &str)> = spanish
            .iter()
            .map(|station| {
                let ski_area = station.ski_area.as_deref().unwrap_or_default();
                (station.slug.as_str(), ski_area)
            })
            .collect();
        assert_eq!(found, expected);
        let baqueira = station_par_slug("baqueira-beret").expect("should be a station");
        assert_eq!(
            (
                baqueira.nom.as_str(),
                baqueira.alt,
                baqueira.region.as_deref()
            ),
            ("Baqueira Beret", 2000, Some("ES-L")),
            "Baqueira Beret should be the station written by hand, in the province of Lleida"
        );
        for station in &spanish {
            assert_eq!(station.pays, "ES", "{}", station.slug);
            assert!(
                station
                    .region
                    .as_deref()
                    .is_some_and(|region| region.starts_with("ES-")),
                "should be in a Spanish province: {}",
                station.slug
            );
            assert!(
                station_par_slug(&station.slug).is_some_and(|found| found.nom == station.nom),
                "should be reached by its slug: {}",
                station.slug
            );
        }
        assert_eq!(country_name(Lang::Fr, "es"), "Espagne");
        assert_eq!(country_name(Lang::En, "ES"), "Spain");
        assert_eq!(country_name(Lang::Es, "ES"), "España");
    }

    // Issue #94: the Swiss catalogue is embedded whole: the 302 ski areas of the dump of
    // 2026-12-21 but the 4 of the exclusions of the generator, in the 23 cantons the dump gives.
    // The slugs and names reviewed before they became public are pinned to their ski area, and
    // Wägital to the way that OpenStreetMap drew in place of its relation.
    #[test]
    fn switzerland_catalogue_adds_its_stations() {
        let reviewed = [
            ("4-vallees", "4 Vallées", "openstreetmap:way/660203241"),
            ("blumenstein", "Blumenstein", "skimap.org:18253"),
            ("dicki", "Dicki", "openstreetmap:way/1583719960"),
            ("disentis", "Disentis", "openstreetmap:way/1210030245"),
            (
                "friherrenberg",
                "Friherrenberg",
                "openstreetmap:way/1227308251",
            ),
            (
                "gantrisch-selital",
                "Gantrisch - Selital",
                "openstreetmap:relation/9176888",
            ),
            (
                "grindelwald-wengen",
                "Grindelwald-Wengen",
                "openstreetmap:relation/3412584",
            ),
            (
                "gurnigel-bad",
                "Gurnigel-Bad",
                "openstreetmap:way/1445288682",
            ),
            ("hallau", "Hallau", "openstreetmap:way/324441745"),
            ("ibergeregg", "Ibergeregg", "openstreetmap:way/1456249367"),
            (
                "jaun-gastlosen",
                "Jaun-Gastlosen",
                "openstreetmap:relation/4772764",
            ),
            (
                "les-crosets-champoussin",
                "Les Crosets - Champoussin",
                "openstreetmap:relation/23134248",
            ),
            (
                "les-pleiades",
                "Les Pléiades",
                "openstreetmap:way/1227363750",
            ),
            ("mastrils", "Mastrils", "openstreetmap:way/1446968230"),
            ("menzigen", "Menzigen", "openstreetmap:way/1595479347"),
            (
                "netschbuehl-eggiwil",
                "Netschbuehl Eggiwil",
                "openstreetmap:relation/9210389",
            ),
            ("nollen", "Nollen", "openstreetmap:relation/9249922"),
            (
                "nollen-wuppenau",
                "Nollen (Wuppenau)",
                "openstreetmap:relation/9292907",
            ),
            ("oberiberg", "Oberiberg", "openstreetmap:way/660172768"),
            (
                "rossberg-oberwil",
                "Rossberg Oberwil",
                "openstreetmap:relation/8156483",
            ),
            (
                "saanenmoser-zweisimmen",
                "Saanenmöser-Zweisimmen",
                "openstreetmap:way/665163885",
            ),
            (
                "san-bernardino-pian-cales",
                "San Bernardino - Pian Cales",
                "openstreetmap:relation/9059636",
            ),
            ("schafbuel", "Schafbüel", "openstreetmap:way/1592081054"),
            (
                "sigriswil-schwanden",
                "Sigriswil-Schwanden",
                "openstreetmap:relation/9196556",
            ),
            ("sitzberg", "Sitzberg", "openstreetmap:way/48708798"),
            (
                "skilift-brunni",
                "Skilift Brunni",
                "openstreetmap:way/1456249417",
            ),
            ("wagital", "Wägital", "openstreetmap:way/1226533039"),
            ("zipfel", "Zipfel", "openstreetmap:way/1227308055"),
        ];

        let swiss = stations_in_country("ch");

        assert_eq!(swiss.len(), 298);
        for (slug, name, ski_area) in reviewed {
            let station = station_par_slug(slug).unwrap_or_else(|| panic!("no station {slug}"));
            assert_eq!(
                (station.nom.as_str(), station.ski_area.as_deref()),
                (name, Some(ski_area)),
                "{slug}"
            );
        }
        for excluded in [
            "grindelwald-mannlichen-schlittelpiste",
            "les-pleiades-ch",
            "oberwil-rossberg",
            "pradaschier",
        ] {
            assert!(station_par_slug(excluded).is_none(), "{excluded}");
        }
        let mut cantons = HashSet::new();
        for station in &swiss {
            assert_eq!(station.pays, "CH", "{}", station.slug);
            let region = station.region.as_deref().unwrap_or_default();
            assert!(
                region.starts_with("CH-"),
                "should be in a Swiss canton: {}",
                station.slug
            );
            cantons.insert(region);
            assert!(
                station_par_slug(&station.slug).is_some_and(|found| found.nom == station.nom),
                "should be reached by its slug: {}",
                station.slug
            );
        }
        assert_eq!(cantons.len(), 23);
        assert_eq!(country_name(Lang::Fr, "ch"), "Suisse");
        assert_eq!(country_name(Lang::En, "CH"), "Switzerland");
        assert_eq!(country_name(Lang::Es, "CH"), "Suiza");
    }

    // A slug is a public address: every station of the site has the slug the lock
    // `data/slugs.json` keeps for its ski area, so a catalogue file and the lock never part.
    #[test]
    fn every_station_has_the_slug_of_the_lock() {
        let lock: BTreeMap<String, String> =
            serde_json::from_str(LOCK).expect("should parse data/slugs.json");

        for station in STATIONS.iter() {
            let ski_area = station.ski_area.as_deref().expect("should name a ski area");
            assert_eq!(
                lock.get(ski_area).map(String::as_str),
                Some(station.slug.as_str()),
                "{ski_area}"
            );
        }
    }

    // OpenStreetMap split Les Gets-Morzine, `way/1422098961`, in two from the dump of 2026-12-21:
    // its public slug goes to Les Gets, and Morzine and Montriond, the other parts of the split
    // on the French side, are stations of their own.
    #[test]
    fn les_gets_keeps_the_slug_of_les_gets_morzine() {
        for (slug, name, ski_area) in [
            (
                "les-gets-morzine",
                "Les Gets",
                "openstreetmap:relation/23134244",
            ),
            ("morzine", "Morzine", "openstreetmap:relation/23134245"),
            ("montriond", "Montriond", "openstreetmap:relation/23134246"),
        ] {
            let station = station_par_slug(slug).unwrap_or_else(|| panic!("no station {slug}"));
            assert_eq!(
                (station.nom.as_str(), station.ski_area.as_deref()),
                (name, Some(ski_area)),
                "{slug}"
            );
        }
    }

    // Issue #94: a country page groups its stations by region, named in the language of the
    // page. A station without a region, written by hand in a country without a catalogue, is
    // grouped apart and needs no name.
    #[test]
    fn every_region_of_the_catalogues_is_named_in_every_language() {
        for lang in Lang::ALL {
            let names = lire_pays(region_data(lang)).expect("should parse the region names");
            for (code, name) in &names {
                assert!(
                    code.split_once('-').is_some_and(|(country, region)| {
                        country.len() == 2
                            && !region.is_empty()
                            && code
                                .chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
                    }),
                    "{lang}: not an ISO 3166-2 code: {code}"
                );
                assert!(!name.trim().is_empty(), "{lang}: no name for {code}");
                assert!(!name.contains('²'), "{lang}: CLDR marker in {name}");
            }
        }
        for station in STATIONS.iter() {
            let Some(region) = station.region.as_deref() else {
                continue;
            };
            assert!(
                region.starts_with(&format!("{}-", station.pays)),
                "{region} is not in the country of {}",
                station.slug
            );
            for lang in Lang::ALL {
                assert_ne!(region_name(lang, region), region, "{lang}: {region}");
            }
        }
    }

    #[test]
    fn region_is_named_in_the_language_asked_for() {
        assert_eq!(region_name(Lang::Fr, "CH-GR"), "Grisons");
        assert_eq!(region_name(Lang::En, "CH-GR"), "Graubünden");
        assert_eq!(region_name(Lang::Es, "ch-gr"), "Grisones");
        assert_eq!(
            region_name(Lang::Fr, "CH-BE"),
            "Berne",
            "without « canton de »"
        );
        assert_eq!(
            region_name(Lang::Es, "ES-HU"),
            "Huesca",
            "without « Provincia de »"
        );
        assert_eq!(
            region_name(Lang::Es, "ES-RI"),
            "La Rioja",
            "without the CLDR marker"
        );
        assert_eq!(
            region_name(Lang::Fr, "ES-C"),
            "La Corogne",
            "the article stays"
        );
        assert_eq!(region_name(Lang::En, "FR-64"), "Pyrénées-Atlantiques");
        assert_eq!(
            region_name(Lang::En, "CH-XX"),
            "CH-XX",
            "a code without a region"
        );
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
        assert!(
            lire_stations(
                r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "bottom_m": 1353, "dump_built_at": "yesterday"}]"#
            )
            .is_err(),
            "a dump time that is no UTC time"
        );
    }

    // Issue #101: the figures of the domain are read, and never written, so the answers of
    // /api/stations, which flatten a station, keep their shape.
    #[test]
    fn domain_figures_are_read_and_never_written() {
        let stations = lire_stations(
            r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "other_sources": ["skimap.org:863"], "km": {"easy": 9.921}, "bottom_m": 1353, "top_m": 2455, "lifts": 12, "dump_built_at": "2026-12-16T23:43:57.227Z"}]"#,
        )
        .expect("should read the figures");

        let written = serde_json::to_string(&stations[0]).expect("should write the station");

        assert_eq!(stations[0].lifts, Some(12));
        assert_eq!(stations[0].other_sources, ["skimap.org:863"]);
        assert_eq!(
            written,
            r#"{"slug":"gourette","nom":"Gourette","pays":"FR","lat":42.958,"lon":-0.333,"alt":1800}"#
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
