// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The sensors of each station: those of the networks within [`RADIUS_M`] of the station, at
//! an altitude of its pistes ([`altitude_range`]), the nearest first.
//!
//! They are computed once, from the latitude, the longitude and the altitudes of the catalogue,
//! by `make snow-sensors`, which writes `data/snow-sensors.json`; the crate embeds the file
//! ([`SENSOR_LINKS`]). No page and no pass computes the distance of a sensor. A test computes
//! the links again from the sensors of the file and the stations of the catalogue: a station
//! added to the catalogue, or one that moved, fails it until the file is written again.
use crate::sensor::{Network, Sensor, SensorId, rounded};
use core::ops::RangeInclusive;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use ubac_core::stations::Station;

/// How far from a station a sensor is one of its own, in metres: 15 km, the radius issue #123
/// starts with. Within it, a French station has a post of Météo-France at an altitude of its
/// pistes in two cases out of three, a Swiss station an IMIS station in two out of five.
pub const RADIUS_M: u32 = 15_000;

/// How far below its lowest piste, and above its highest, a sensor of a station may stand, in
/// metres.
pub const ALTITUDE_MARGIN_M: i32 = 200;

/// How far from the reference altitude of a station without the ends of its pistes a sensor of
/// it may stand, in metres.
pub const ALTITUDE_SPREAD_M: i32 = 500;

/// The radius of the Earth of `ubac-openskidata`, the mean one of WGS84, in metres.
const EARTH_RADIUS_METRES: f64 = 6_371_008.8;

/// The generated file: `make snow-sensors` writes it, and the crate embeds it.
const SENSOR_LINKS_JSON: &str = include_str!("../../../data/snow-sensors.json");

/// The sensors of the stations of the catalogue, read from the embedded
/// `data/snow-sensors.json`.
///
/// # Panics
///
/// On first use, when the embedded file is not the JSON of [`SensorLinks`]: a test reads it, so
/// a build that passes its tests has a file that is.
pub static SENSOR_LINKS: LazyLock<SensorLinks> = LazyLock::new(|| {
    serde_json::from_str(SENSOR_LINKS_JSON).expect("should read data/snow-sensors.json")
});

/// The sensors of the networks, and the ones of each station.
#[derive(Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SensorLinks {
    /// Every sensor the networks listed when the file was written, in the order of their
    /// identifier, linked to a station or not: the links are computed again from them when
    /// the catalogue changes.
    pub sensors: Vec<Sensor>,
    /// The sensors of each station that has one, by its slug, the nearest first.
    pub stations: BTreeMap<String, Vec<Link>>,
}

/// A sensor of a station.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// The sensor, one of [`SensorLinks::sensors`].
    pub sensor: SensorId,
    /// Its distance to the station, in metres, from the coordinates of the catalogue.
    pub distance_m: u32,
}

impl SensorLinks {
    /// The links of `stations` to `sensors`: those within [`RADIUS_M`], at an altitude of
    /// [`altitude_range`], the nearest first. A slug listed twice keeps its first station.
    #[must_use]
    pub fn compute(mut sensors: Vec<Sensor>, stations: &[Station]) -> Self {
        sensors.sort_by_key(Sensor::id);
        sensors.dedup_by_key(|sensor| sensor.id());
        let mut links = BTreeMap::new();
        for station in stations {
            if links.contains_key(&station.slug) {
                continue;
            }
            let range = altitude_range(station);
            let mut near: Vec<Link> = sensors
                .iter()
                .filter(|sensor| range.contains(&i64::from(sensor.alt)))
                .filter_map(|sensor| {
                    let metres =
                        distance_metres([station.lon, station.lat], [sensor.lon, sensor.lat]);
                    let distance_m = rounded(metres)?;
                    (distance_m <= RADIUS_M).then(|| Link {
                        sensor: sensor.id(),
                        distance_m,
                    })
                })
                .collect();
            if near.is_empty() {
                continue;
            }
            near.sort_by(|a, b| {
                a.distance_m
                    .cmp(&b.distance_m)
                    .then_with(|| a.sensor.cmp(&b.sensor))
            });
            links.insert(station.slug.clone(), near);
        }
        Self {
            sensors,
            stations: links,
        }
    }

    /// The sensors of the station `slug`, the nearest first: none for a station without one.
    #[must_use]
    pub fn of_station(&self, slug: &str) -> &[Link] {
        self.stations.get(slug).map_or(&[], Vec::as_slice)
    }

    /// The sensor `id`, when the file lists it.
    #[must_use]
    pub fn sensor(&self, id: &SensorId) -> Option<&Sensor> {
        self.sensors
            .binary_search_by(|sensor| sensor.id().cmp(id))
            .ok()
            .and_then(|index| self.sensors.get(index))
    }

    /// The codes of the sensors of `network` linked to a station: the only ones whose measures
    /// a pass stores.
    #[must_use]
    pub fn codes_in_use(&self, network: Network) -> BTreeSet<&str> {
        self.stations
            .values()
            .flatten()
            .filter_map(|link| self.sensor(&link.sensor))
            .filter(|sensor| sensor.network == network)
            .map(|sensor| sensor.code.as_str())
            .collect()
    }

    /// The text of `data/snow-sensors.json`: indented JSON, ending with a new line.
    ///
    /// # Errors
    ///
    /// The error of `serde_json`, for a coordinate that is no number.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self).map(|text| text + "\n")
    }
}

/// The altitudes a sensor of `station` may stand at, in metres: from [`ALTITUDE_MARGIN_M`]
/// below its lowest piste to as much above its highest, or [`ALTITUDE_SPREAD_M`] around its
/// reference altitude when the catalogue lacks the ends of its pistes.
#[must_use]
pub fn altitude_range(station: &Station) -> RangeInclusive<i64> {
    match (station.bottom_m, station.top_m) {
        (Some(bottom), Some(top)) if bottom <= top => {
            i64::from(bottom) - i64::from(ALTITUDE_MARGIN_M)
                ..=i64::from(top) + i64::from(ALTITUDE_MARGIN_M)
        }
        _ => {
            let alt = i64::from(station.alt);
            alt - i64::from(ALTITUDE_SPREAD_M)..=alt + i64::from(ALTITUDE_SPREAD_M)
        }
    }
}

/// The great-circle distance between two `[lon, lat]` points in degrees, in metres: the
/// haversine formula of `ubac-openskidata`, with the functions of `libm`, so the distances of
/// the generated file are the same on every machine. The list of the nearby stations of a
/// station page measures its distances with it too (issue #128).
pub fn distance_metres(from: [f64; 2], to: [f64; 2]) -> f64 {
    let [from_lon, from_lat] = from.map(f64::to_radians);
    let [to_lon, to_lat] = to.map(f64::to_radians);
    let half_lat = libm::sin((to_lat - from_lat) / 2.0);
    let half_lon = libm::sin((to_lon - from_lon) / 2.0);
    let haversine =
        half_lat * half_lat + libm::cos(from_lat) * libm::cos(to_lat) * half_lon * half_lon;
    // Rounding can bring the haversine of two opposite points just above 1.
    2.0 * EARTH_RADIUS_METRES * libm::asin(libm::sqrt(haversine.min(1.0)))
}

#[cfg(test)]
mod tests {
    use super::{
        ALTITUDE_MARGIN_M, Link, RADIUS_M, SENSOR_LINKS, SensorLinks, altitude_range,
        distance_metres,
    };
    use crate::sensor::{Network, Sensor, SensorId};
    use std::collections::BTreeSet;
    use ubac_core::stations::{STATIONS, Station};

    fn station(slug: &str, lat: f64, lon: f64, alt: u32, pistes: Option<(i32, i32)>) -> Station {
        let mut json = serde_json::json!({
            "slug": slug, "nom": slug, "pays": "fr", "lat": lat, "lon": lon, "alt": alt,
        });
        if let Some((bottom, top)) = pistes {
            json["bottom_m"] = bottom.into();
            json["top_m"] = top.into();
        }
        serde_json::from_value(json).expect("should be a station")
    }

    fn sensor(network: Network, code: &str, lat: f64, lon: f64, alt: u32) -> Sensor {
        Sensor {
            network,
            code: code.to_owned(),
            name: code.to_owned(),
            lat,
            lon,
            alt,
        }
    }

    #[test]
    fn distance_is_the_great_circle_one() {
        // A degree of latitude is 111.195 km on a sphere of 6 371 008.8 m.
        let degree = distance_metres([0.0, 45.0], [0.0, 46.0]);
        assert!((degree - 111_195.08).abs() < 0.01, "{degree}");
        assert!(distance_metres([6.97, 46.02], [6.97, 46.02]).abs() < f64::EPSILON);
    }

    #[test]
    fn station_takes_the_sensors_within_the_radius_at_the_altitude_of_its_pistes() {
        // About 1 km, 10 km and 20 km north of the station, every 0.009° of latitude.
        let stations = [station(
            "luz-ardiden",
            42.88,
            -0.06,
            1730,
            Some((1680, 2500)),
        )];
        let sensors = vec![
            sensor(Network::MeteoFrance, "07953", 42.889, -0.06, 1800),
            sensor(Network::Slf, "FAR", 43.06, -0.06, 1800),
            sensor(Network::MeteoFrance, "07952", 42.97, -0.06, 1920),
            sensor(Network::MeteoFrance, "00001", 42.881, -0.06, 1480 - 1),
            sensor(Network::MeteoFrance, "00002", 42.881, -0.06, 2700 + 1),
            sensor(Network::MeteoFrance, "00003", 42.881, -0.06, 2700),
        ];

        let links = SensorLinks::compute(sensors, &stations);

        let near: Vec<(&str, u32)> = links
            .of_station("luz-ardiden")
            .iter()
            .map(|link| (link.sensor.as_str(), link.distance_m))
            .collect();
        assert_eq!(
            near,
            [
                ("meteo-france:00003", 111),
                ("meteo-france:07953", 1001),
                ("meteo-france:07952", 10_008),
            ]
        );
        assert_eq!(links.sensors.len(), 6, "every sensor is kept");
        assert!(links.of_station("gourette").is_empty());
    }

    #[test]
    fn station_without_its_pistes_takes_the_sensors_around_its_altitude() {
        let without = station("a", 45.0, 6.0, 1500, None);
        let with = station("b", 45.0, 6.0, 1500, Some((1200, 2400)));
        let reversed = station("c", 45.0, 6.0, 1500, Some((2400, 1200)));

        assert_eq!(altitude_range(&without), 1000..=2000);
        assert_eq!(
            altitude_range(&with),
            1200 - i64::from(ALTITUDE_MARGIN_M)..=2400 + i64::from(ALTITUDE_MARGIN_M)
        );
        assert_eq!(altitude_range(&reversed), 1000..=2000);
    }

    #[test]
    fn sensor_is_found_by_its_identifier() {
        let links = SensorLinks::compute(
            vec![
                sensor(Network::Slf, "SLF2", 46.81, 9.85, 1563),
                sensor(Network::MeteoFrance, "07393", 46.02, 6.97, 2196),
            ],
            &[],
        );

        assert_eq!(
            links
                .sensor(&SensorId::new(Network::Slf, "SLF2"))
                .map(|sensor| sensor.alt),
            Some(1563)
        );
        assert!(links.sensor(&SensorId::new(Network::Slf, "DAV2")).is_none());
    }

    #[test]
    fn generated_file_holds_the_links_of_the_catalogue() {
        let computed = SensorLinks::compute(SENSOR_LINKS.sensors.clone(), &STATIONS);

        assert!(
            computed == *SENSOR_LINKS,
            "data/snow-sensors.json is not the one of the catalogue: run \
             `cargo run --package ubac-measures -- links`, or `make snow-sensors` to download \
             the sensors again"
        );
    }

    #[test]
    fn generated_file_links_stations_of_the_catalogue_to_its_sensors() {
        let slugs: BTreeSet<&str> = STATIONS
            .iter()
            .map(|station| station.slug.as_str())
            .collect();

        assert!(!SENSOR_LINKS.stations.is_empty(), "no station has a sensor");
        for (slug, links) in &SENSOR_LINKS.stations {
            assert!(slugs.contains(slug.as_str()), "{slug} is no station");
            for Link { sensor, distance_m } in links {
                assert!(
                    SENSOR_LINKS.sensor(sensor).is_some(),
                    "{sensor} is not listed"
                );
                assert!(*distance_m <= RADIUS_M, "{slug}: {sensor} is too far");
            }
        }
        for network in Network::ALL {
            assert!(
                !SENSOR_LINKS.codes_in_use(network).is_empty(),
                "no station has a sensor of {network}"
            );
        }
    }
}
