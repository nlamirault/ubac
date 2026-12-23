// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The shapes of the EAWS micro-regions, and the area of each station read from them: what
//! `make avalanche-areas` writes into `data/avalanche-areas.json`. Never run on a page view.
//!
//! The shapes and their names come from the repository `eaws/eaws-regions` (CC0 1.0), at the
//! tag [`EAWS_REGIONS_TAG`]: `public/micro-regions/{file}` and
//! `public/micro-regions_names/{lang}.json`.
use crate::areas::{AreaNames, Areas};
use serde::Deserialize;
use std::collections::BTreeMap;
use ubac_core::stations::Station;

/// The tag of `eaws/eaws-regions` the shapes and the names are read from.
pub const EAWS_REGIONS_TAG: &str = "v9.7.1";

/// The files of `public/micro-regions/` read, for the countries of the catalogue: Andorra,
/// Switzerland, Spain (its national file, Aragon, Catalonia and the Val d'Aran) and France. A
/// station of another country lies in none of their shapes until its file is added here.
pub const SHAPE_FILES: [&str; 7] = [
    "AD_micro-regions.geojson.json",
    "CH_micro-regions.geojson.json",
    "ES_micro-regions.geojson.json",
    "ES-AR_micro-regions.geojson.json",
    "ES-CT_micro-regions.geojson.json",
    "ES-CT-L_micro-regions.geojson.json",
    "FR_micro-regions.geojson.json",
];

/// A ring of a polygon: its points, `(longitude, latitude)`.
type Ring = Vec<(f64, f64)>;

/// A polygon: its outer ring, then its holes.
#[derive(Clone, Debug, PartialEq)]
struct Polygon {
    outer: Ring,
    holes: Vec<Ring>,
}

/// The shape of a micro-region in use.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The id of the micro-region, such as `CH-5221`.
    pub id: String,
    polygons: Vec<Polygon>,
}

/// A GeoJSON feature collection of micro-regions.
#[derive(Deserialize)]
struct Collection {
    features: Vec<Feature>,
}

/// A micro-region of a collection.
#[derive(Deserialize)]
struct Feature {
    properties: Properties,
    geometry: Geometry,
}

/// The properties of a micro-region: a shape replaced by another one has an `end_date`.
#[derive(Deserialize)]
struct Properties {
    id: String,
    #[serde(default)]
    end_date: Option<String>,
}

/// A GeoJSON position: longitude, latitude, and an altitude the shapes may hold.
#[derive(Deserialize)]
struct Position(Vec<f64>);

/// The geometry of a micro-region.
#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Vec<Vec<Position>>),
    MultiPolygon(Vec<Vec<Vec<Position>>>),
}

/// Why the shapes could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ShapesError {
    /// The text is not a GeoJSON collection of micro-regions.
    #[error("not a GeoJSON collection of micro-regions: {0}")]
    Json(#[from] serde_json::Error),
    /// A position has fewer than two numbers.
    #[error("{0}: a position without its longitude and latitude")]
    Position(String),
    /// A polygon has no ring.
    #[error("{0}: a polygon without a ring")]
    Polygon(String),
}

/// The shapes in use of `geojson`, a file of `public/micro-regions/`: those without an
/// `end_date`.
///
/// # Errors
///
/// [`ShapesError`] when the text is not such a file.
pub fn read_shapes(geojson: &str) -> Result<Vec<Shape>, ShapesError> {
    let collection: Collection = serde_json::from_str(geojson)?;
    collection
        .features
        .into_iter()
        .filter(|feature| feature.properties.end_date.is_none())
        .map(|feature| {
            let id = feature.properties.id;
            let polygons = match feature.geometry {
                Geometry::Polygon(rings) => vec![rings],
                Geometry::MultiPolygon(polygons) => polygons,
            };
            let polygons = polygons
                .into_iter()
                .map(|rings| polygon(&id, rings))
                .collect::<Result<_, _>>()?;
            Ok(Shape { id, polygons })
        })
        .collect()
}

/// The polygon of `rings`, the outer ring first, in the micro-region `id`.
fn polygon(id: &str, rings: Vec<Vec<Position>>) -> Result<Polygon, ShapesError> {
    let mut rings = rings.into_iter().map(|ring| {
        ring.into_iter()
            .map(|Position(numbers)| match numbers.as_slice() {
                [lon, lat, ..] => Ok((*lon, *lat)),
                _ => Err(ShapesError::Position(id.to_owned())),
            })
            .collect::<Result<Ring, _>>()
    });
    let outer = rings
        .next()
        .ok_or_else(|| ShapesError::Polygon(id.to_owned()))??;
    let holes = rings.collect::<Result<_, _>>()?;
    Ok(Polygon { outer, holes })
}

/// Whether the point `(lon, lat)` is inside `ring`, by the even-odd rule: a ray from the point
/// crosses the ring an odd number of times. The rings of the micro-regions are a few kilometres
/// wide at least: a plane in degrees is close enough.
fn ring_contains(ring: &[(f64, f64)], lon: f64, lat: f64) -> bool {
    let mut inside = false;
    let mut previous = match ring.last() {
        Some(&point) => point,
        None => return false,
    };
    for &(x, y) in ring {
        let (previous_x, previous_y) = previous;
        if (y > lat) != (previous_y > lat)
            && lon < (previous_x - x) * (lat - y) / (previous_y - y) + x
        {
            inside = !inside;
        }
        previous = (x, y);
    }
    inside
}

impl Shape {
    /// Whether the point `(lon, lat)` lies in the shape: inside the outer ring of one of its
    /// polygons and in none of its holes.
    #[must_use]
    pub fn contains(&self, lon: f64, lat: f64) -> bool {
        self.polygons.iter().any(|polygon| {
            ring_contains(&polygon.outer, lon, lat)
                && !polygon
                    .holes
                    .iter()
                    .any(|hole| ring_contains(hole, lon, lat))
        })
    }
}

/// The names of the micro-regions in the languages of the site, each a file of
/// `public/micro-regions_names/`: a map from the id of a micro-region to its name.
#[derive(Debug, Default)]
pub struct RegionNames {
    /// The names in French.
    pub fr: BTreeMap<String, String>,
    /// The names in English.
    pub en: BTreeMap<String, String>,
    /// The names in Spanish.
    pub es: BTreeMap<String, String>,
}

/// Why the areas could not be built.
#[derive(Debug, thiserror::Error)]
pub enum AreasError {
    /// A micro-region a station lies in has no name in a language of the site.
    #[error("{region}: no name in {lang}")]
    Name {
        /// The id of the micro-region.
        region: String,
        /// The code of the language.
        lang: &'static str,
    },
}

/// The micro-region of each station of `stations`, read from `shapes`, with the names of each
/// micro-region a station lies in.
///
/// A station lies in the shape that holds its `lat` and `lon`. When two shapes hold it, the one
/// of its country is kept (its id starts with the code of the country), then the first id in
/// alphabetical order: the choice does not depend on the order of the files. A station that lies
/// in none is kept, without a micro-region.
///
/// # Errors
///
/// [`AreasError::Name`] when a micro-region a station lies in has no name in a language of the
/// site.
pub fn build_areas(
    stations: &[Station],
    shapes: &[Shape],
    names: &RegionNames,
) -> Result<Areas, AreasError> {
    let mut areas = Areas {
        eaws_regions: EAWS_REGIONS_TAG.to_owned(),
        stations: BTreeMap::new(),
        regions: BTreeMap::new(),
    };
    for station in stations {
        let mut holding: Vec<&str> = shapes
            .iter()
            .filter(|shape| shape.contains(station.lon, station.lat))
            .map(|shape| shape.id.as_str())
            .collect();
        holding.sort_by_key(|id| (!id.starts_with(&format!("{}-", station.pays)), *id));
        let region = holding.first().map(|id| (*id).to_owned());
        if let Some(region) = &region
            && !areas.regions.contains_key(region)
        {
            let names = AreaNames {
                fr: name(names.fr.get(region), region, "fr")?,
                en: name(names.en.get(region), region, "en")?,
                es: name(names.es.get(region), region, "es")?,
            };
            areas.regions.insert(region.clone(), names);
        }
        areas.stations.insert(station.slug.clone(), region);
    }
    Ok(areas)
}

/// The name of `region` in `lang`, an error when there is none.
fn name(found: Option<&String>, region: &str, lang: &'static str) -> Result<String, AreasError> {
    found.cloned().ok_or_else(|| AreasError::Name {
        region: region.to_owned(),
        lang,
    })
}

#[cfg(test)]
mod tests {
    use super::{AreasError, RegionNames, ShapesError, build_areas, read_shapes};
    use serde_json::json;
    use std::collections::BTreeMap;
    use ubac_core::stations::{Station, lire_stations};

    /// A synthetic collection, written for these tests: a square from 0 to 4 with a hole from 1
    /// to 2 (`XX-01`), a square from 10 to 11 in two polygons (`XX-02`), a square that was
    /// replaced (`XX-03`), and `YY-01` over the corner of `XX-01`.
    fn collection() -> String {
        let square = |from: f64, to: f64| {
            json!([[from, from], [to, from], [to, to], [from, to], [from, from]])
        };
        json!({
            "type": "FeatureCollection",
            "features": [
                {"type": "Feature", "properties": {"id": "XX-01"},
                 "geometry": {"type": "MultiPolygon",
                              "coordinates": [[square(0.0, 4.0), square(1.0, 2.0)]]}},
                {"type": "Feature", "properties": {"id": "XX-02", "start_date": "2024-11-01"},
                 "geometry": {"type": "MultiPolygon",
                              "coordinates": [[square(10.0, 11.0)], [square(20.0, 21.0)]]}},
                {"type": "Feature", "properties": {"id": "XX-03", "end_date": "2024-11-01"},
                 "geometry": {"type": "Polygon", "coordinates": [square(30.0, 31.0)]}},
                {"type": "Feature", "properties": {"id": "YY-01"},
                 "geometry": {"type": "Polygon", "coordinates": [square(3.0, 5.0)]}},
            ]
        })
        .to_string()
    }

    fn names(ids: &[&str]) -> RegionNames {
        let named = |lang: &str| -> BTreeMap<String, String> {
            ids.iter()
                .map(|id| ((*id).to_owned(), format!("{id} {lang}")))
                .collect()
        };
        RegionNames {
            fr: named("fr"),
            en: named("en"),
            es: named("es"),
        }
    }

    #[test]
    fn a_replaced_shape_is_not_read() {
        let shapes = read_shapes(&collection()).expect("should read the collection");

        let ids: Vec<&str> = shapes.iter().map(|shape| shape.id.as_str()).collect();
        assert_eq!(ids, ["XX-01", "XX-02", "YY-01"]);
    }

    #[test]
    fn a_point_lies_in_a_shape_but_not_in_its_holes() {
        let shapes = read_shapes(&collection()).expect("should read the collection");
        let square_with_hole = &shapes[0];
        let two_squares = &shapes[1];

        assert!(square_with_hole.contains(0.5, 0.5));
        assert!(square_with_hole.contains(3.5, 2.5));
        assert!(!square_with_hole.contains(1.5, 1.5));
        assert!(!square_with_hole.contains(4.5, 0.5));
        assert!(!square_with_hole.contains(-0.5, 2.0));
        assert!(two_squares.contains(10.5, 10.5));
        assert!(two_squares.contains(20.5, 20.5));
        assert!(!two_squares.contains(15.0, 15.0));
    }

    #[test]
    fn a_file_that_is_not_a_collection_of_shapes_is_refused() {
        assert!(matches!(read_shapes("{}"), Err(ShapesError::Json(_))));
        let short = json!({"features": [{"properties": {"id": "XX-01"},
            "geometry": {"type": "Polygon", "coordinates": [[[1.0]]]}}]});
        assert!(matches!(
            read_shapes(&short.to_string()),
            Err(ShapesError::Position(id)) if id == "XX-01"
        ));
        let empty = json!({"features": [{"properties": {"id": "XX-02"},
            "geometry": {"type": "MultiPolygon", "coordinates": [[]]}}]});
        assert!(matches!(
            read_shapes(&empty.to_string()),
            Err(ShapesError::Polygon(id)) if id == "XX-02"
        ));
    }

    /// Stations of a synthetic catalogue: `pays` is `XX` or `YY`.
    fn stations() -> Vec<Station> {
        let station = |slug: &str, pays: &str, lon: f64, lat: f64| {
            json!({
                "slug": slug, "nom": slug, "pays": pays, "lat": lat, "lon": lon, "alt": 1500
            })
        };
        let catalogue = json!([
            station("inside", "XX", 0.5, 0.5),
            station("in-the-hole", "XX", 1.5, 1.5),
            station("corner-of-xx", "XX", 3.5, 3.5),
            station("corner-of-yy", "YY", 3.5, 3.5),
            station("far-away", "XX", 50.0, 50.0),
        ]);
        lire_stations(&catalogue.to_string()).expect("should read the stations")
    }

    #[test]
    fn each_station_lies_in_the_shape_that_holds_it_or_in_none() {
        let shapes = read_shapes(&collection()).expect("should read the collection");

        let areas = build_areas(&stations(), &shapes, &names(&["XX-01", "YY-01"]))
            .expect("should build the areas");

        let linked: Vec<(&str, Option<&str>)> = areas
            .stations
            .iter()
            .map(|(slug, region)| (slug.as_str(), region.as_deref()))
            .collect();
        assert_eq!(
            linked,
            [
                ("corner-of-xx", Some("XX-01")),
                ("corner-of-yy", Some("YY-01")),
                ("far-away", None),
                ("in-the-hole", None),
                ("inside", Some("XX-01")),
            ]
        );
        assert_eq!(areas.regions.keys().collect::<Vec<_>>(), ["XX-01", "YY-01"]);
        assert_eq!(areas.regions["XX-01"].es, "XX-01 es");
    }

    #[test]
    fn a_region_without_a_name_stops_the_build() {
        let shapes = read_shapes(&collection()).expect("should read the collection");
        let mut names = names(&["XX-01", "YY-01"]);
        names.es.remove("YY-01");

        let built = build_areas(&stations(), &shapes, &names);

        assert!(matches!(
            built,
            Err(AreasError::Name { region, lang: "es" }) if region == "YY-01"
        ));
    }
}
