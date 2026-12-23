// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The IMIS network of the WSL Institute for Snow and Avalanche Research SLF, through its
//! measurement API (`https://measurement-api.slf.ch/openapi.json`, version 1.1.0, read on
//! 2026-12-23), under CC BY 4.0.
//!
//! Only the stations of type `SNOW_FLAT`, "snow station in a flat field", are sensors of the
//! site: the `WIND` stations are on ridges, and the few `SNOW_SLOPE` ones on a slope. `HS` is
//! the "height of snowpack, total thickness of snowpack, instantaneous, cm", absent from a row
//! of a station that does not measure it; `measure_date` is the "timestamp of measurement in
//! UTC".
use crate::ReadError;
use crate::meteo_france::MeasuresRead;
use crate::sensor::{Measure, Network, Reading, Sensor, rounded};
use crate::time::parse_utc;
use serde::Deserialize;

/// The active IMIS stations.
pub const STATIONS_URL: &str = "https://measurement-api.slf.ch/public/api/imis/stations";

/// The measures of every active IMIS station over the last 24 hours, every 30 minutes: one
/// request a pass, of about 3.4 MB.
pub const MEASURES_URL: &str = "https://measurement-api.slf.ch/public/api/imis/measurements";

/// The type of the stations whose depth of snow is shown.
const FLAT_FIELD: &str = "SNOW_FLAT";

/// An IMIS station, as `/public/api/imis/stations` lists it.
#[derive(Deserialize)]
struct Station {
    code: String,
    label: String,
    lat: f64,
    lon: f64,
    elevation: f64,
    #[serde(rename = "type")]
    kind: String,
}

/// A row of `/public/api/imis/measurements`: the members that are not read are left out.
#[derive(Deserialize)]
struct Row {
    station_code: String,
    measure_date: String,
    #[serde(rename = "HS")]
    depth_cm: Option<f64>,
}

/// The stations in a flat field of the network, read from the answer of [`STATIONS_URL`].
///
/// # Errors
///
/// [`ReadError::Json`] for an answer that is not a list of stations.
pub fn read_stations(json: &[u8]) -> Result<Vec<Sensor>, ReadError> {
    let stations: Vec<Station> =
        serde_json::from_slice(json).map_err(|error| ReadError::Json(error.to_string()))?;
    Ok(stations
        .into_iter()
        .filter(|station| station.kind == FLAT_FIELD)
        .filter_map(|station| {
            Some(Sensor {
                network: Network::Slf,
                alt: rounded(station.elevation)?,
                code: station.code,
                name: station.label,
                lat: station.lat,
                lon: station.lon,
            })
        })
        .collect())
}

/// The measures of the answer of [`MEASURES_URL`]: one per row with a depth.
///
/// # Errors
///
/// [`ReadError::Json`] for an answer that is not a list of measures.
pub fn read_measures(json: &[u8]) -> Result<MeasuresRead, ReadError> {
    let rows: Vec<Row> =
        serde_json::from_slice(json).map_err(|error| ReadError::Json(error.to_string()))?;
    let mut read = MeasuresRead::default();
    for row in rows {
        // A station that does not measure the depth, or did not at this time.
        let Some(depth) = row.depth_cm else {
            continue;
        };
        let measure = (|| {
            Some(Measure {
                code: row.station_code,
                reading: Reading {
                    depth_cm: rounded(depth)?,
                    measured_at: parse_utc(&row.measure_date).ok()?,
                },
            })
        })();
        match measure {
            Some(measure) => read.measures.push(measure),
            None => read.skipped += 1,
        }
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::{read_measures, read_stations};
    use crate::ReadError;
    use crate::sensor::{Network, Reading};
    use crate::time::parse_utc;

    /// The answer of `/public/api/imis/stations` of 2026-12-23, trimmed to three stations in a
    /// flat field, a wind station and a station on a slope.
    const STATIONS: &str = include_str!("../tests/fixtures/slf-stations.json");

    /// The answer of `/public/api/imis/measurements` of 2026-12-23, trimmed to the last two hours
    /// of three stations in a flat field and a wind station.
    const MEASURES: &str = include_str!("../tests/fixtures/slf-measurements.json");

    #[test]
    fn recorded_stations_give_the_ones_in_a_flat_field() {
        let sensors = read_stations(STATIONS.as_bytes()).expect("should read the recorded list");

        let codes: Vec<&str> = sensors.iter().map(|sensor| sensor.code.as_str()).collect();
        assert_eq!(
            codes,
            ["DAV2", "ZER2", "SLF2"],
            "the other types are left out"
        );
        let davos = &sensors[2];
        assert_eq!(davos.name, "Davos Stilli (SLF)");
        assert_eq!(davos.alt, 1563);
        assert_eq!(davos.network, Network::Slf);
        assert_eq!(davos.id().as_str(), "slf:SLF2");
    }

    #[test]
    fn recorded_measures_give_the_depth_of_each_half_hour() {
        let read = read_measures(MEASURES.as_bytes()).expect("should read the recorded answer");

        assert_eq!(read.skipped, 0);
        let last = read
            .measures
            .iter()
            .filter(|measure| measure.code == "SLF2")
            .max_by_key(|measure| measure.reading.measured_at)
            .expect("should hold Davos Stilli");
        // `HS` 42.9 at 14:00 UTC.
        assert_eq!(
            last.reading,
            Reading {
                depth_cm: 43,
                measured_at: parse_utc("2026-12-23T14:00:00Z").expect("should be a time"),
            }
        );
        assert!(
            read.measures.iter().all(|measure| measure.code != "VSC1"),
            "a wind station has no depth"
        );
    }

    #[test]
    fn row_with_an_unreadable_time_or_a_negative_depth_is_counted() {
        let json = br#"[
            {"station_code": "SLF2", "measure_date": "2026-12-23T14:00:00Z", "HS": 41.6},
            {"station_code": "SLF2", "measure_date": "2026-12-23T14:00:00+00:00", "HS": 41.6},
            {"station_code": "SLF2", "measure_date": "2026-12-23T14:30:00Z", "HS": -2.1},
            {"station_code": "SLF2", "measure_date": "2026-12-23T15:00:00Z", "HS": null},
            {"station_code": "SLF2", "measure_date": "2026-12-23T15:30:00Z"}
        ]"#;

        let read = read_measures(json).expect("should read the rows");

        assert_eq!(read.measures.len(), 1);
        assert_eq!(read.measures[0].reading.depth_cm, 42);
        assert_eq!(read.skipped, 2);
    }

    #[test]
    fn answer_that_is_not_a_list_is_refused() {
        assert!(matches!(
            read_measures(b"{\"detail\": \"Not Found\"}"),
            Err(ReadError::Json(_))
        ));
        assert!(matches!(read_stations(b"<html>"), Err(ReadError::Json(_))));
    }
}
