// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The bulletins: the forecast of every station, day by day, over the days they share. One
//! pass stores them as one object, which the home page, the country pages, the map and
//! /api/stations all read.
use crate::open_meteo::Forecast;
use serde::{Deserialize, Serialize};
use ubac_core::stations::Station;
use ubac_core::status::Timestamp;

/// Prévision d'une station pour un jour. A measure that Open-Meteo did not give is `None`, written
/// `null` in the JSON: the pages show a dash in its place.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Jour {
    /// Neige au sol à midi.
    pub neige_cm: Option<f64>,
    /// Chute de neige prévue dans la journée.
    pub fraiche_cm: Option<f64>,
    /// Wind speed, in km/h.
    pub vent_kmh: Option<f64>,
    /// Lowest temperature, in °C.
    pub temp_min: Option<f64>,
    /// Highest temperature, in °C.
    pub temp_max: Option<f64>,
    /// Code météo WMO.
    pub code: Option<u64>,
}

/// Where a pass stores the bulletins: the key of the R2 object, and the path of the file under
/// `.cache/forecasts`.
pub const BULLETINS_KEY: &str = "bulletins.json";

/// Version of the stored bulletins. It changes with their shape: stored bulletins of another
/// version are not read, and the pages wait for the next pass without their forecast.
pub const BULLETINS_VERSION: u32 = 1;

/// The forecasts of one station in the stored bulletins. The station is named by its slug
/// alone: its name, its country and its place are read from the station files, never from here.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct StationDays {
    /// The slug of the station.
    pub slug: String,
    /// One forecast per day of the bulletins, in the order of their `dates`.
    pub jours: Vec<Jour>,
}

/// The bulletins of the stations of one pass, as they are stored. There is at least one day
/// and one station, and every station has one forecast per day.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Bulletins {
    /// [`BULLETINS_VERSION`] when they were written.
    pub version: u32,
    /// When the last answer of Open-Meteo they are read from was received.
    pub fetched_at: Timestamp,
    /// The days every station has a forecast for, `YYYY-MM-DD`.
    pub dates: Vec<String>,
    /// The stations, in the order of the pass.
    pub stations: Vec<StationDays>,
}

/// Why forecasts could not be turned into bulletins.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BulletinsError {
    /// There is not one forecast per station.
    #[error("{forecasts} forecasts for {stations} stations")]
    CountMismatch {
        /// The stations asked.
        stations: usize,
        /// The forecasts given.
        forecasts: usize,
    },
    /// There is no station at all.
    #[error("no station in the answer")]
    NoStation,
    /// No day is in the forecast of every station.
    #[error("no day common to every station")]
    NoCommonDay,
}

/// The days every forecast holds. With `timezone=auto`, Open-Meteo counts the days of each
/// station in its own time zone: at the same instant the first day is not the same everywhere.
/// Returns these dates and, for each forecast, the position of the first one in its own days.
fn common_days(forecasts: &[Forecast]) -> Result<(Vec<String>, Vec<usize>), BulletinsError> {
    let dates: Vec<String> = forecasts
        .first()
        .ok_or(BulletinsError::NoStation)?
        .daily
        .time
        .iter()
        .filter(|date| forecasts.iter().all(|f| f.daily.time.contains(date)))
        .cloned()
        .collect();
    let first = dates.first().ok_or(BulletinsError::NoCommonDay)?;
    let starts = forecasts
        .iter()
        .map(|forecast| forecast.daily.time.iter().position(|date| date == first))
        .collect::<Option<Vec<_>>>()
        .ok_or(BulletinsError::NoCommonDay)?;
    Ok((dates, starts))
}

impl Bulletins {
    /// The bulletins of `stations` from their `forecasts`, given in the same order and received
    /// at `fetched_at`. A measure that is missing for one station on one day is `None` in its
    /// bulletin: the other figures are kept. Two stations of distant time zones share only six
    /// of their seven days during a part of the day.
    ///
    /// # Errors
    ///
    /// When there is not one forecast per station, no station, or no day they all share.
    pub fn new(
        stations: &[&Station],
        forecasts: &[Forecast],
        fetched_at: Timestamp,
    ) -> Result<Self, BulletinsError> {
        if stations.len() != forecasts.len() {
            return Err(BulletinsError::CountMismatch {
                stations: stations.len(),
                forecasts: forecasts.len(),
            });
        }
        let (dates, starts) = common_days(forecasts)?;
        let stations = stations
            .iter()
            .zip(forecasts)
            .zip(&starts)
            .map(|((station, forecast), start)| StationDays {
                slug: station.slug.clone(),
                jours: dates
                    .iter()
                    .enumerate()
                    .map(|(day, date)| forecast.day(date, start + day))
                    .collect(),
            })
            .collect();
        Ok(Self {
            version: BULLETINS_VERSION,
            fetched_at,
            dates,
            stations,
        })
    }

    /// The bulletins read from `text`, what a pass stored under [`BULLETINS_KEY`]. `None` when
    /// the text is not such bulletins, is of another [`BULLETINS_VERSION`], or does not keep
    /// their promise: at least one day and one station, and one forecast per station and per
    /// day.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let stored: Self = serde_json::from_str(text).ok()?;
        let days = stored.dates.len();
        let sound = stored.version == BULLETINS_VERSION
            && days > 0
            && !stored.stations.is_empty()
            && stored
                .stations
                .iter()
                .all(|station| station.jours.len() == days);
        sound.then_some(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::{BULLETINS_VERSION, Bulletins, BulletinsError, Jour, common_days};
    use crate::open_meteo::{Forecast, parse_forecasts};
    use serde_json::{Value, json};
    use ubac_core::stations::{Station, station_par_slug};
    use ubac_core::status::Timestamp;

    /// Recorded answer for the three stations: a list of three forecasts, without a gap.
    const THREE_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-three-stations.json");
    /// The answer above, edited by hand for Gourette: on 2026-12-17 `snowfall_sum`, `weather_code`
    /// and the 12:00 `snow_depth` are `null`, and the whole `wind_speed_10m_max` series is absent.
    const THREE_STATIONS_GAPS: &str =
        include_str!("../tests/fixtures/open-meteo-three-stations-gaps.json");
    /// Recorded answer for La Pierre Saint-Martin and Gourette only.
    const TWO_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-two-stations.json");

    /// 2026-12-17T09:05:00Z.
    const FETCHED_AT: Timestamp = Timestamp(1_797_498_300_000);

    /// La Pierre Saint-Martin, Gourette and Baqueira Beret: the stations of the recorded
    /// answers, in the order of the request.
    fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
    }

    /// The bulletins of the three stations read from `answer`.
    fn bulletins_of(answer: &str) -> Bulletins {
        let forecasts = parse_forecasts(answer, 3).expect("should read the answer");
        Bulletins::new(&three_stations(), &forecasts, FETCHED_AT)
            .expect("should build the bulletins")
    }

    /// An Open-Meteo answer for one station, cut down to its days.
    fn days(dates: &[&str]) -> Forecast {
        serde_json::from_value(json!({"hourly": {"time": []}, "daily": {"time": dates}}))
            .expect("should read the test forecast")
    }

    #[test]
    fn common_days_keep_everything_in_one_time_zone() {
        let forecasts = [
            days(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            days(&["2026-12-14", "2026-12-15", "2026-12-16"]),
        ];

        let (dates, starts) = common_days(&forecasts).expect("should find the common days");

        assert_eq!(dates, ["2026-12-14", "2026-12-15", "2026-12-16"]);
        assert_eq!(starts, [0, 0]);
    }

    #[test]
    fn common_days_align_two_time_zones_a_day_apart() {
        // Around 17:00 UTC, Tokyo is already on the day after the one of Paris.
        let forecasts = [
            days(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            days(&["2026-12-15", "2026-12-16", "2026-12-17"]),
        ];

        let (dates, starts) = common_days(&forecasts).expect("should find the common days");

        assert_eq!(dates, ["2026-12-15", "2026-12-16"]);
        assert_eq!(starts, [1, 0], "each station starts from its own day");
    }

    #[test]
    fn common_days_refuse_an_answer_without_a_shared_day() {
        assert_eq!(common_days(&[]), Err(BulletinsError::NoStation));
        assert_eq!(
            common_days(&[days(&["2026-12-14"]), days(&[])]),
            Err(BulletinsError::NoCommonDay),
            "a station without a day"
        );
        assert_eq!(
            common_days(&[days(&["2026-12-14"]), days(&["2026-12-16"])]),
            Err(BulletinsError::NoCommonDay)
        );
    }

    #[test]
    fn recorded_answer_gives_one_bulletin_per_station_in_order() {
        let bulletins = bulletins_of(THREE_STATIONS);

        assert_eq!(bulletins.version, BULLETINS_VERSION);
        assert_eq!(bulletins.fetched_at, FETCHED_AT);
        assert_eq!(bulletins.dates.len(), 7);
        assert_eq!(bulletins.dates[0], "2026-12-15");
        let slugs: Vec<&str> = bulletins.stations.iter().map(|s| s.slug.as_str()).collect();
        assert_eq!(
            slugs,
            ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
        );
        for station in &bulletins.stations {
            assert_eq!(station.jours.len(), 7, "{}", station.slug);
        }
        let today = &bulletins.stations[0].jours[0];
        assert_eq!(
            today.neige_cm,
            Some(0.03 * 100.0),
            "metres become centimetres"
        );
        assert_eq!(today.fraiche_cm, Some(0.0));
        assert_eq!(today.vent_kmh, Some(24.6));
        assert_eq!(today.temp_min, Some(0.4));
        assert_eq!(today.temp_max, Some(6.0));
        assert_eq!(today.code, Some(3));
        assert_eq!(bulletins.stations[2].jours[2].vent_kmh, Some(15.7));
        let json = serde_json::to_string(&bulletins).expect("should serialize the bulletins");
        assert!(!json.contains("null"), "a complete answer holds no null");
    }

    #[test]
    fn a_gap_for_one_station_does_not_fail_the_answer() {
        let bulletins = bulletins_of(THREE_STATIONS_GAPS);
        let expected = bulletins_of(THREE_STATIONS);

        assert_eq!(bulletins.dates, expected.dates);
        let gourette = &bulletins.stations[1].jours;
        assert_eq!(bulletins.dates[2], "2026-12-17");
        assert_eq!(gourette[2].neige_cm, None, "null hourly value");
        assert_eq!(gourette[2].fraiche_cm, None, "null daily value");
        assert_eq!(gourette[2].code, None, "null weather code");
        assert_eq!(gourette[2].temp_min, Some(-3.6), "the other measures stay");
        assert_eq!(
            gourette[3].fraiche_cm,
            expected.stations[1].jours[3].fraiche_cm
        );
        assert!(
            gourette.iter().all(|day| day.vent_kmh.is_none()),
            "an absent series is missing on every day"
        );
        for other in [0, 2] {
            assert_eq!(
                bulletins.stations[other].jours, expected.stations[other].jours,
                "the other stations keep every figure"
            );
        }
    }

    #[test]
    fn a_missing_measure_is_written_as_null() {
        let json = serde_json::to_value(bulletins_of(THREE_STATIONS_GAPS))
            .expect("should serialize the bulletins");

        assert_eq!(json["stations"][1]["slug"], "gourette");
        assert_eq!(
            json["stations"][1]["jours"][2],
            json!({
                "neige_cm": null, "fraiche_cm": null, "vent_kmh": null,
                "temp_min": -3.6, "temp_max": 3.2, "code": null
            }),
            "the keys stay, the missing values are null"
        );
    }

    #[test]
    fn bulletins_refuse_forecasts_that_do_not_match_the_stations() {
        let forecasts = parse_forecasts(TWO_STATIONS, 2).expect("should read the answer");

        assert_eq!(
            Bulletins::new(&three_stations(), &forecasts, FETCHED_AT),
            Err(BulletinsError::CountMismatch {
                stations: 3,
                forecasts: 2
            })
        );
    }

    #[test]
    fn stored_bulletins_are_read_back_as_they_were_written() {
        let written = bulletins_of(THREE_STATIONS_GAPS);
        let stored = serde_json::to_string(&written).expect("should serialize the bulletins");

        let read = Bulletins::read(&stored).expect("should read the stored bulletins");

        assert_eq!(read.fetched_at, written.fetched_at);
        assert_eq!(read.dates, written.dates);
        // A figure may come back one unit in the last place away (serde_json reads floats fast
        // rather than exactly): the texts of the pages, rounded to a whole number, are the same.
        let text = |day: &Jour| {
            let figures = [
                day.neige_cm,
                day.fraiche_cm,
                day.vent_kmh,
                day.temp_min,
                day.temp_max,
            ];
            (
                figures.map(|figure| figure.map(|f| format!("{f:.6}"))),
                day.code,
            )
        };
        for (read, written) in read.stations.iter().zip(&written.stations) {
            assert_eq!(read.slug, written.slug);
            let read: Vec<_> = read.jours.iter().map(text).collect();
            let written: Vec<_> = written.jours.iter().map(text).collect();
            assert_eq!(read, written, "missing values included");
        }
    }

    #[test]
    fn stored_bulletins_that_break_their_promise_are_not_read() {
        let stored =
            serde_json::to_value(bulletins_of(THREE_STATIONS)).expect("should serialize them");
        let mut short = stored.clone();
        short["stations"][1]["jours"]
            .as_array_mut()
            .expect("should list the days")
            .pop();
        let mut other_version = stored.clone();
        other_version["version"] = json!(BULLETINS_VERSION + 1);
        let mut unversioned = stored.clone();
        unversioned
            .as_object_mut()
            .expect("should be an object")
            .remove("version");
        let mut empty = stored.clone();
        empty["stations"] = Value::Array(Vec::new());

        assert!(Bulletins::read(&stored.to_string()).is_some());
        assert!(
            Bulletins::read(&short.to_string()).is_none(),
            "a station lacks a day"
        );
        assert!(Bulletins::read(&other_version.to_string()).is_none());
        assert!(Bulletins::read(&unversioned.to_string()).is_none());
        assert!(Bulletins::read(&empty.to_string()).is_none());
        for text in ["", "{}", "[]", "<html>", r#"{"dates": [], "stations": []}"#] {
            assert!(Bulletins::read(text).is_none(), "{text:?}");
        }
    }
}
