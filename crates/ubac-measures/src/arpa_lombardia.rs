// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The sensors of ARPA Lombardia, through the SODA API of the open data portal of Lombardy,
//! without an application token, under CC0 1.0 (read on 2026-12-23).
//!
//! - "Stazioni Idro Nivo Meteorologiche" (`nf78-nj6b`) lists the sensors: a sensor of
//!   `tipologia` "Altezza Neve" measures the depth of the snow, in `cm`; one with a `datastop`
//!   no longer measures.
//! - "Dati sensori meteo" (`647i-nhxk`) holds their measures of the month, every 10 minutes:
//!   `valore` is the value, `-9999` when it is missing; `stato` is `VA` or `VV` for a valid one;
//!   `idoperatore` `1` is a mean; `data` is in "ora solare", UTC+1 the whole year.
//!
//! SODA writes every value as a JSON string, numbers too.
use crate::ReadError;
use crate::meteo_france::MeasuresRead;
use crate::sensor::{Measure, Network, Reading, Sensor, rounded};
use crate::time::{parse_solar_time, solar_time};
use core::fmt::Write as _;
use serde::Deserialize;
use std::collections::BTreeSet;
use ubac_core::status::Timestamp;

/// The sensors that measure the depth of the snow, active or not.
pub const SENSORS_URL: &str =
    "https://www.dati.lombardia.it/resource/nf78-nj6b.json?tipologia=Altezza%20Neve&$limit=1000";

/// The measures of the sensors.
const MEASURES_ENDPOINT: &str = "https://www.dati.lombardia.it/resource/647i-nhxk.json";

/// The type of the sensors whose measures are read.
const SNOW_DEPTH: &str = "Altezza Neve";

/// How far back a pass asks the measures, in milliseconds: the age they are shown up to.
const ASKED_MS: u64 = 24 * 60 * 60 * 1000;

/// The most rows an answer holds: a day of six measures an hour for 300 sensors.
const MAX_ROWS: u32 = 50_000;

/// The value of a measure that is missing.
const MISSING: f64 = -9999.0;

/// A sensor, as `nf78-nj6b` lists it.
#[derive(Deserialize)]
struct Station {
    idsensore: String,
    tipologia: String,
    nomestazione: String,
    quota: String,
    lat: String,
    lng: String,
    datastop: Option<String>,
}

/// A row of `647i-nhxk`: the members that are not read are left out.
#[derive(Deserialize)]
struct Row {
    idsensore: String,
    data: String,
    valore: String,
    stato: Option<String>,
}

/// The sensors of the depth of the snow that still measure, read from the answer of
/// [`SENSORS_URL`].
///
/// # Errors
///
/// [`ReadError::Json`] for an answer that is not a list of sensors.
pub fn read_sensors(json: &[u8]) -> Result<Vec<Sensor>, ReadError> {
    let stations: Vec<Station> =
        serde_json::from_slice(json).map_err(|error| ReadError::Json(error.to_string()))?;
    Ok(stations
        .into_iter()
        .filter(|station| station.tipologia == SNOW_DEPTH && station.datastop.is_none())
        .filter_map(|station| {
            Some(Sensor {
                network: Network::ArpaLombardia,
                alt: rounded(station.quota.parse().ok()?)?,
                lat: station.lat.parse().ok()?,
                lon: station.lng.parse().ok()?,
                code: station.idsensore,
                name: station.nomestazione,
            })
        })
        .collect())
}

/// `text` as a component of a query: every byte but the unreserved ones of RFC 3986
/// percent-encoded.
fn query_component(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            // Writing to a String does not fail.
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// The address of the measures of the last day before `now` of the sensors `codes`, the
/// means only, oldest first. `None` without a sensor: a pass then sends no request.
#[must_use]
pub fn measures_url(codes: &BTreeSet<&str>, now: Timestamp) -> Option<String> {
    if codes.is_empty() {
        return None;
    }
    // A code is the digits of `idsensore`: one that is not is left out of the query.
    let listed: Vec<String> = codes
        .iter()
        .filter(|code| !code.is_empty() && code.bytes().all(|byte| byte.is_ascii_digit()))
        .map(|code| format!("'{code}'"))
        .collect();
    if listed.is_empty() {
        return None;
    }
    let since = solar_time(Timestamp(now.0.saturating_sub(ASKED_MS)));
    let filter = format!(
        "idsensore in({}) AND idoperatore = '1' AND data > '{since}'",
        listed.join(",")
    );
    Some(format!(
        "{MEASURES_ENDPOINT}?$select=idsensore,data,valore,stato&$where={}&$order=data&$limit={MAX_ROWS}",
        query_component(&filter)
    ))
}

/// The measures of an answer of [`measures_url`]: one per valid row.
///
/// # Errors
///
/// [`ReadError::Json`] for an answer that is not a list of measures.
pub fn read_measures(json: &[u8]) -> Result<MeasuresRead, ReadError> {
    let rows: Vec<Row> =
        serde_json::from_slice(json).map_err(|error| ReadError::Json(error.to_string()))?;
    let mut read = MeasuresRead::default();
    for row in rows {
        let value: Option<f64> = row.valore.parse().ok();
        // A missing value, or one the agency marks invalid, uncertain or unavailable.
        let valid = matches!(row.stato.as_deref(), Some("VA" | "VV"));
        if value.is_some_and(|value| (value - MISSING).abs() < f64::EPSILON) || !valid {
            continue;
        }
        let measure = (|| {
            Some(Measure {
                reading: Reading {
                    depth_cm: rounded(value?)?,
                    measured_at: parse_solar_time(&row.data).ok()?,
                },
                code: row.idsensore,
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
    use super::{measures_url, query_component, read_measures, read_sensors};
    use crate::ReadError;
    use crate::sensor::{Network, Reading};
    use crate::time::parse_utc;
    use std::collections::BTreeSet;

    /// The answer of [`super::SENSORS_URL`] of 2026-12-23, trimmed to a few sensors, one of
    /// them no longer measuring.
    const SENSORS: &str = include_str!("../tests/fixtures/arpa-lombardia-sensors.json");

    /// An answer of [`measures_url`] of 2026-12-23, trimmed to the last two hours of two
    /// sensors.
    const MEASURES: &str = include_str!("../tests/fixtures/arpa-lombardia-measures.json");

    #[test]
    fn recorded_sensors_give_the_ones_that_still_measure() {
        let sensors = read_sensors(SENSORS.as_bytes()).expect("should read the recorded list");

        let codes: Vec<&str> = sensors.iter().map(|sensor| sensor.code.as_str()).collect();
        assert_eq!(codes, ["32384", "14252"], "the stopped sensor is left out");
        let motta = &sensors[1];
        assert_eq!(motta.name, "Campodolcino Alpe Motta");
        assert_eq!(motta.alt, 1880);
        assert_eq!(motta.network, Network::ArpaLombardia);
        assert_eq!(motta.id().as_str(), "arpa-lombardia:14252");
    }

    #[test]
    fn recorded_measures_are_read_in_utc() {
        let read = read_measures(MEASURES.as_bytes()).expect("should read the recorded answer");

        assert_eq!(read.skipped, 0);
        let last = read
            .measures
            .iter()
            .filter(|measure| measure.code == "14252")
            .max_by_key(|measure| measure.reading.measured_at)
            .expect("should hold Alpe Motta");
        // `data` 2026-12-23T06:50:00.000 in "ora solare", `valore` 74.
        assert_eq!(
            last.reading,
            Reading {
                depth_cm: 74,
                measured_at: parse_utc("2026-12-23T05:50:00Z").expect("should be a time"),
            }
        );
    }

    #[test]
    fn missing_invalid_or_unreadable_rows_are_left_out_or_counted() {
        let json = br#"[
            {"idsensore": "68", "data": "2026-12-23T11:50:00.000", "valore": "49", "stato": "VA"},
            {"idsensore": "68", "data": "2026-12-23T11:40:00.000", "valore": "48", "stato": "VV"},
            {"idsensore": "68", "data": "2026-12-23T11:30:00.000", "valore": "-9999", "stato": "VA"},
            {"idsensore": "68", "data": "2026-12-23T11:20:00.000", "valore": "47", "stato": "NV"},
            {"idsensore": "68", "data": "2026-12-23T11:10:00.000", "valore": "47"},
            {"idsensore": "68", "data": "23/12/2026 11:00", "valore": "47", "stato": "VA"},
            {"idsensore": "68", "data": "2026-12-23T10:50:00.000", "valore": "-3", "stato": "VA"}
        ]"#;

        let read = read_measures(json).expect("should read the rows");

        let depths: Vec<u32> = read
            .measures
            .iter()
            .map(|measure| measure.reading.depth_cm)
            .collect();
        assert_eq!(depths, [49, 48]);
        assert_eq!(read.skipped, 2, "a time and a depth that are not one");
        assert!(matches!(read_measures(b"{}"), Err(ReadError::Json(_))));
    }

    #[test]
    fn query_asks_the_last_day_of_the_sensors_in_use() {
        let now = parse_utc("2026-12-23T15:00:00Z").expect("should be a time");
        let codes = BTreeSet::from(["14252", "68", "x'); DROP"]);

        let url = measures_url(&codes, now).expect("should ask the sensors");

        assert_eq!(
            url,
            "https://www.dati.lombardia.it/resource/647i-nhxk.json?$select=idsensore,data,valore,stato\
             &$where=idsensore%20in%28%2714252%27%2C%2768%27%29%20AND%20idoperatore%20%3D%20%271%27\
             %20AND%20data%20%3E%20%272026-12-22T16%3A00%3A00%27&$order=data&$limit=50000"
        );
        assert_eq!(measures_url(&BTreeSet::new(), now), None);
        assert_eq!(measures_url(&BTreeSet::from(["abc"]), now), None);
        assert_eq!(query_component("a b'~"), "a%20b%27~");
    }
}
