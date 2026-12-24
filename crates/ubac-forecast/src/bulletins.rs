// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The bulletins: the forecast of every station, day by day, over the days they share. One
//! pass stores them as one object, which the home page, the country pages, the map and
//! /api/stations all read. They are read from the answers of the station query (issue #114):
//! the first [`FORECAST_DAYS`] days, at the level [`crate::Altitudes::bulletin`] names.
use crate::open_meteo::{FORECAST_DAYS, Forecast};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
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
    /// There is no station with an answer.
    #[error("no station in the answer")]
    NoStation,
    /// No day is in the forecast of every station.
    #[error("no day common to every station")]
    NoCommonDay,
}

/// The forecast of one station for each day of one answer, by its date. A pass keeps it from
/// the answer of the station until every answer is in and the days of the bulletins are known:
/// a few hundred bytes, where the answer holds the hourly series of fourteen days.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DatedDays(Vec<(String, Jour)>);

impl DatedDays {
    /// Every day of `forecast`, read as the bulletins read it.
    #[must_use]
    pub fn of(forecast: &Forecast) -> Self {
        Self(
            forecast
                .daily
                .time
                .iter()
                .enumerate()
                .map(|(position, date)| (date.clone(), forecast.day(date, position)))
                .collect(),
        )
    }

    /// The days of one station of stored bulletins, by the dates of these bulletins.
    fn stored(dates: &[String], station: StationDays) -> Self {
        Self(dates.iter().cloned().zip(station.jours).collect())
    }

    /// The dates of the days, in their order.
    fn dates(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(date, _)| date)
    }

    /// The forecast of the day `date`, if this station has one.
    fn on(&self, date: &str) -> Option<&Jour> {
        self.0
            .iter()
            .find_map(|(day, jour)| (day == date).then_some(jour))
    }
}

/// The first [`FORECAST_DAYS`] days every station holds. With `timezone=auto`, Open-Meteo
/// counts the days of each station in its own time zone: at the same instant the first day is
/// not the same everywhere, so each station is read by date, never by position.
fn common_days(stations: &[&DatedDays]) -> Result<Vec<String>, BulletinsError> {
    let dates: Vec<String> = stations
        .first()
        .ok_or(BulletinsError::NoStation)?
        .dates()
        .filter(|date| stations.iter().all(|days| days.on(date).is_some()))
        .take(FORECAST_DAYS)
        .cloned()
        .collect();
    if dates.is_empty() {
        return Err(BulletinsError::NoCommonDay);
    }
    Ok(dates)
}

impl Bulletins {
    /// The bulletins of `stations` from their `forecasts`, given in the same order and received
    /// at `fetched_at`. See [`Bulletins::assemble`], here with every station answered.
    ///
    /// # Errors
    ///
    /// When there is not one forecast per station, no station, or no day they all share.
    pub fn new(
        stations: &[&Station],
        forecasts: &[Forecast],
        fetched_at: Timestamp,
    ) -> Result<Self, BulletinsError> {
        let answered: Vec<Option<DatedDays>> =
            forecasts.iter().map(|f| Some(DatedDays::of(f))).collect();
        Self::assemble(stations, answered, None, fetched_at)
    }

    /// The bulletins of `stations`, each with the days of its answer, given in the same order,
    /// or `None` when its request failed or the pass did not ask it (issue #116). The last answer
    /// was received at `fetched_at`.
    ///
    /// The dates are the first [`FORECAST_DAYS`] days every answered station holds: two
    /// stations of distant time zones share only six of their seven days during a part of the
    /// day. A measure that is missing for one station on one day is `None` in its bulletin: the
    /// other figures are kept.
    ///
    /// A station without an answer keeps its days of `before`, the bulletins of the pass before,
    /// matched by date: a pass may start on the day after the one before. It has a day without
    /// a measure on a date `before` lacks, and on every date when `before` does not hold it. The
    /// bulletins list every station, in its order, so none of them leaves the pages.
    ///
    /// # Errors
    ///
    /// When there is not one entry per station, no answered station, or no day the answered
    /// stations all share.
    pub fn assemble(
        stations: &[&Station],
        answered: Vec<Option<DatedDays>>,
        before: Option<Self>,
        fetched_at: Timestamp,
    ) -> Result<Self, BulletinsError> {
        if stations.len() != answered.len() {
            return Err(BulletinsError::CountMismatch {
                stations: stations.len(),
                forecasts: answered.len(),
            });
        }
        let fresh: Vec<&DatedDays> = answered.iter().flatten().collect();
        let dates = common_days(&fresh)?;
        let mut kept: HashMap<String, DatedDays> = before
            .map(|before| {
                let Self {
                    dates, stations, ..
                } = before;
                stations
                    .into_iter()
                    .map(|station| (station.slug.clone(), DatedDays::stored(&dates, station)))
                    .collect()
            })
            .unwrap_or_default();
        let stations = stations
            .iter()
            .zip(answered)
            .map(|(station, days)| {
                let days = days
                    .or_else(|| kept.remove(&station.slug))
                    .unwrap_or_default();
                StationDays {
                    slug: station.slug.clone(),
                    jours: dates
                        .iter()
                        .map(|date| days.on(date).cloned().unwrap_or_default())
                        .collect(),
                }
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
    use super::{BULLETINS_VERSION, Bulletins, BulletinsError, DatedDays, Jour, common_days};
    use crate::open_meteo::{FORECAST_DAYS, parse_forecasts};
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

    /// Real answer for Gourette to the station query: 14 days, read in `open_meteo` too.
    const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");

    /// The days of one station on `dates`, each without a measure but its `temp_max`, set to
    /// `temp_max`.
    fn days_with(dates: &[&str], temp_max: f64) -> DatedDays {
        DatedDays(
            dates
                .iter()
                .map(|date| {
                    let jour = Jour {
                        temp_max: Some(temp_max),
                        ..Jour::default()
                    };
                    ((*date).to_owned(), jour)
                })
                .collect(),
        )
    }

    /// The days of one station on `dates`, without a measure.
    fn days(dates: &[&str]) -> DatedDays {
        DatedDays(
            dates
                .iter()
                .map(|date| ((*date).to_owned(), Jour::default()))
                .collect(),
        )
    }

    #[test]
    fn common_days_keep_everything_in_one_time_zone() {
        let both = days(&["2026-12-14", "2026-12-15", "2026-12-16"]);

        let dates = common_days(&[&both, &both]).expect("should find the common days");

        assert_eq!(dates, ["2026-12-14", "2026-12-15", "2026-12-16"]);
    }

    #[test]
    fn common_days_align_two_time_zones_a_day_apart() {
        // Around 17:00 UTC, Tokyo is already on the day after the one of Paris.
        let paris = days(&["2026-12-14", "2026-12-15", "2026-12-16"]);
        let tokyo = days(&["2026-12-15", "2026-12-16", "2026-12-17"]);

        let dates = common_days(&[&paris, &tokyo]).expect("should find the common days");

        assert_eq!(dates, ["2026-12-15", "2026-12-16"]);
    }

    // Issue #114: the answers hold the 14 days of the station pages, and the bulletins keep the
    // days the map of every station links to.
    #[test]
    fn common_days_are_the_first_days_of_the_bulletins() {
        let fourteen: Vec<String> = (10..24).map(|day| format!("2026-12-{day}")).collect();
        let fourteen: Vec<&str> = fourteen.iter().map(String::as_str).collect();
        let station = days(&fourteen);

        let dates = common_days(&[&station]).expect("should find the common days");

        assert_eq!(dates, fourteen[..FORECAST_DAYS]);
    }

    #[test]
    fn common_days_refuse_an_answer_without_a_shared_day() {
        assert_eq!(common_days(&[]), Err(BulletinsError::NoStation));
        assert_eq!(
            common_days(&[&days(&["2026-12-14"]), &days(&[])]),
            Err(BulletinsError::NoCommonDay),
            "a station without a day"
        );
        assert_eq!(
            common_days(&[&days(&["2026-12-14"]), &days(&["2026-12-16"])]),
            Err(BulletinsError::NoCommonDay)
        );
    }

    // Issue #114: the bulletins of a station asked at one altitude are the days of its station
    // answer, read as the request of the bulletins was read: the first seven, by date.
    #[test]
    fn bulletins_of_a_station_answer_are_its_first_days() {
        let forecast = parse_forecasts(STATION_DETAIL, 1)
            .expect("should read the answer")
            .remove(0);
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let bulletins = Bulletins::new(&[gourette], core::slice::from_ref(&forecast), FETCHED_AT)
            .expect("should build the bulletins");

        assert_eq!(forecast.daily.time.len(), 14);
        assert_eq!(bulletins.dates, forecast.daily.time[..FORECAST_DAYS]);
        let expected: Vec<Jour> = bulletins
            .dates
            .iter()
            .enumerate()
            .map(|(position, date)| forecast.day(date, position))
            .collect();
        assert_eq!(bulletins.stations[0].jours, expected);
        assert!(
            expected
                .iter()
                .all(|day| day.neige_cm.is_some() && day.temp_max.is_some() && day.code.is_some()),
            "every measure of the bulletins is in the answer"
        );
    }

    /// The recorded station answer cut to what the former request of the bulletins asked:
    /// `hourly=snow_depth`, the five daily series of a day and seven days, without the current
    /// conditions.
    fn as_the_bulletin_request_answered(detail: &str) -> String {
        let mut answer: serde_json::Value =
            serde_json::from_str(detail).expect("should read the answer");
        let object = answer.as_object_mut().expect("should be an object");
        object.remove("current");
        object.remove("current_units");
        let cut = |series: &serde_json::Value, count: usize| -> serde_json::Value {
            let values = series.as_array().expect("should be a series");
            values[..count.min(values.len())].to_vec().into()
        };
        let hourly = &object["hourly"];
        object["hourly"] = json!({
            "time": cut(&hourly["time"], FORECAST_DAYS * 24),
            "snow_depth": cut(&hourly["snow_depth"], FORECAST_DAYS * 24),
        });
        let daily = &object["daily"];
        object["daily"] = json!({
            "time": cut(&daily["time"], FORECAST_DAYS),
            "weather_code": cut(&daily["weather_code"], FORECAST_DAYS),
            "snowfall_sum": cut(&daily["snowfall_sum"], FORECAST_DAYS),
            "wind_speed_10m_max": cut(&daily["wind_speed_10m_max"], FORECAST_DAYS),
            "temperature_2m_min": cut(&daily["temperature_2m_min"], FORECAST_DAYS),
            "temperature_2m_max": cut(&daily["temperature_2m_max"], FORECAST_DAYS),
        });
        answer.to_string()
    }

    // Issue #114, "on a recorded answer, the bulletins of a station asked at one altitude equal
    // those the bulletin request gave": the two requests asked the same point at the same
    // elevation, so the request of the bulletins answered the first seven days of the station
    // answer, with fewer series.
    #[test]
    fn bulletins_of_a_station_answer_equal_those_of_the_former_request() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let station = parse_forecasts(STATION_DETAIL, 1).expect("should read the answer");
        let former = parse_forecasts(&as_the_bulletin_request_answered(STATION_DETAIL), 1)
            .expect("should read the cut answer");

        let from_station = Bulletins::new(&[gourette], &station, FETCHED_AT);
        let from_former = Bulletins::new(&[gourette], &former, FETCHED_AT);

        assert_eq!(former[0].daily.time.len(), FORECAST_DAYS);
        assert_eq!(from_station, from_former);
    }

    // Issue #114: a station whose request failed keeps its days of the pass before, by date,
    // and the order of the stations stays the one asked.
    #[test]
    fn station_without_an_answer_keeps_its_days_of_the_pass_before() {
        let stations = three_stations();
        let before = Bulletins {
            version: BULLETINS_VERSION,
            fetched_at: FETCHED_AT,
            // The pass before started on the day before.
            dates: vec!["2026-12-14".to_owned(), "2026-12-15".to_owned()],
            stations: vec![
                super::StationDays {
                    slug: "gourette".to_owned(),
                    jours: vec![
                        Jour {
                            temp_max: Some(14.0),
                            ..Jour::default()
                        },
                        Jour {
                            temp_max: Some(15.0),
                            ..Jour::default()
                        },
                    ],
                },
                super::StationDays {
                    slug: "baqueira-beret".to_owned(),
                    jours: vec![Jour::default(), Jour::default()],
                },
            ],
        };
        let today = ["2026-12-15", "2026-12-16"];
        let answered = vec![
            Some(days_with(&today, 1.0)),
            None,
            Some(days_with(&today, 3.0)),
        ];

        let bulletins = Bulletins::assemble(&stations, answered, Some(before), FETCHED_AT)
            .expect("should build the bulletins");

        assert_eq!(bulletins.dates, today);
        let slugs: Vec<&str> = bulletins.stations.iter().map(|s| s.slug.as_str()).collect();
        assert_eq!(
            slugs,
            ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
        );
        let temp_max = |station: usize| -> Vec<Option<f64>> {
            bulletins.stations[station]
                .jours
                .iter()
                .map(|day| day.temp_max)
                .collect()
        };
        assert_eq!(temp_max(0), [Some(1.0), Some(1.0)]);
        assert_eq!(
            temp_max(1),
            [Some(15.0), None],
            "the 15th of the pass before, nothing for the 16th"
        );
        assert_eq!(temp_max(2), [Some(3.0), Some(3.0)], "its own answer");
    }

    #[test]
    fn station_without_an_answer_or_a_pass_before_has_days_without_a_measure() {
        let stations = three_stations();
        let answered = vec![Some(days(&["2026-12-15"])), None, None];

        let bulletins = Bulletins::assemble(&stations, answered, None, FETCHED_AT)
            .expect("should build the bulletins");

        assert_eq!(bulletins.stations.len(), 3, "every station stays listed");
        assert_eq!(bulletins.stations[1].jours, [Jour::default()]);
        assert_eq!(
            Bulletins::assemble(&stations, vec![None, None, None], None, FETCHED_AT),
            Err(BulletinsError::NoStation),
            "no answer at all"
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
