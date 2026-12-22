// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The detailed forecast of one station, as a pass stores it: one object per station, which is
//! also the whole answer of /api/forecast/{slug}.
use crate::altitudes::{Altitudes, Level};
use crate::open_meteo::Forecast;
use serde::{Deserialize, Serialize};
use ubac_core::stations::Station;
use ubac_core::status::Timestamp;

/// Where a pass stores the forecast of the station `slug`: the key of the R2 object, and the
/// path of the file under `.cache/forecasts`.
#[must_use]
pub fn station_key(slug: &str) -> String {
    format!("stations/{slug}.json")
}

/// The forecast of a station at one altitude.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct LevelForecast {
    /// Which altitude of the station the forecast is for.
    pub level: Level,
    /// The altitude the forecast was asked for, in metres.
    pub altitude: u32,
    /// The forecast, as Open-Meteo answered it.
    pub meteo: Forecast,
}

/// Version of a stored station forecast, which is the answer of /api/forecast/{slug}. It changes
/// with the shape of the answer: a stored forecast of another version is never read as this
/// one. Version 3 holds `levels`, one forecast per altitude asked (the bottom and the top of
/// the pistes, or the reference altitude alone), in place of the single `meteo` of version 2,
/// which held 14 days, the current conditions, the gusts and the 0 °C level at the reference
/// altitude; the answers before version 2 had no version. Version 4 holds `fetched_at`, the
/// time the forecasts were received, and the `utc_offset_seconds` of each forecast. A pass
/// writes the shape of version 4, which the Worker used to keep in its cache.
///
/// Issue #120 left the version as it was: the `current` of a forecast holds its `time`, the
/// temperature and the gusts, where a forecast stored before held five measures without their
/// time. Such a forecast is read all the same, until the next pass replaces it: a station page
/// shows what it can of it, and none goes unavailable.
pub const STATION_WEATHER_VERSION: u32 = 4;

/// The stored forecast of a station: the station and its forecasts, one per altitude.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct StationWeather {
    /// [`STATION_WEATHER_VERSION`] when it was written.
    pub version: u32,
    /// The name of the station.
    pub nom: String,
    /// The country of the station, as a two-letter code.
    pub pays: String,
    /// Latitude of the station, in degrees.
    pub lat: f64,
    /// Longitude of the station, in degrees.
    pub lon: f64,
    /// The reference altitude of the station, whatever the altitudes of `levels`.
    pub alt: u32,
    /// When the forecasts were received from Open-Meteo: a page written from the stored
    /// forecast shows the time of the fetch, not its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<Timestamp>,
    /// One forecast per altitude asked: the bottom before the top, or the reference alone.
    pub levels: Vec<LevelForecast>,
}

impl StationWeather {
    /// The forecast of `station`, whose forecasts `levels` were received at `fetched_at`.
    #[must_use]
    pub fn new(
        station: &Station,
        levels: Vec<LevelForecast>,
        fetched_at: Option<Timestamp>,
    ) -> Self {
        Self {
            version: STATION_WEATHER_VERSION,
            nom: station.nom.clone(),
            pays: station.pays.clone(),
            lat: station.lat,
            lon: station.lon,
            alt: station.alt,
            fetched_at,
            levels,
        }
    }

    /// The forecast of `station` asked at `altitudes`, from `forecasts`, the forecasts of an
    /// answer in the order of the altitudes, received at `fetched_at`. The caller makes sure
    /// there is one forecast per altitude: `parse_forecasts` refuses any other answer.
    #[must_use]
    pub fn at(
        station: &Station,
        altitudes: Altitudes,
        forecasts: impl IntoIterator<Item = Forecast>,
        fetched_at: Timestamp,
    ) -> Self {
        let levels = altitudes
            .levels()
            .into_iter()
            .zip(forecasts)
            .map(|((level, altitude), meteo)| LevelForecast {
                level,
                altitude,
                meteo,
            })
            .collect();
        Self::new(station, levels, Some(fetched_at))
    }

    /// The forecast read from `text`, what a pass stored under [`station_key`]. `None` when the
    /// text is not such a forecast, is of another [`STATION_WEATHER_VERSION`], or holds no
    /// forecast at all.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let stored: Self = serde_json::from_str(text).ok()?;
        (stored.version == STATION_WEATHER_VERSION && !stored.levels.is_empty()).then_some(stored)
    }
}

#[cfg(test)]
mod tests {
    use super::{LevelForecast, STATION_WEATHER_VERSION, StationWeather, station_key};
    use crate::altitudes::{Altitudes, Level};
    use crate::open_meteo::parse_forecasts;
    use serde_json::json;
    use ubac_core::stations::{Station, station_par_slug};
    use ubac_core::status::Timestamp;

    /// Recorded answer for Gourette alone, with `&models=meteofrance_arome_france` added.
    const ONE_STATION_AROME: &str =
        include_str!("../tests/fixtures/open-meteo-one-station-arome.json");
    /// Real answer for Gourette to the station query, recorded on 2026-12-16.
    const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");
    /// Real answer for Gourette to the station query for two locations, the same point at the
    /// bottom (1 353 m) and at the top (2 455 m) of its pistes, recorded on 2026-12-17.
    const BOTTOM_TOP: &str = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");

    /// The bottom and the top of the pistes of Gourette in its domain file.
    const GOURETTE_ENDS: Altitudes = Altitudes::BottomAndTop {
        bottom: 1353,
        top: 2455,
    };

    fn gourette() -> &'static Station {
        station_par_slug("gourette").expect("should be a known station")
    }

    /// Gourette at its reference altitude, from `answer`, without the time of its fetch.
    fn at_reference(answer: &str) -> StationWeather {
        let forecasts = parse_forecasts(answer, 1).expect("should read the answer");
        let levels = forecasts
            .into_iter()
            .map(|meteo| LevelForecast {
                level: Level::Reference,
                altitude: 1800,
                meteo,
            })
            .collect();
        StationWeather::new(gourette(), levels, None)
    }

    #[test]
    fn a_station_is_stored_under_its_slug() {
        assert_eq!(station_key("gourette"), "stations/gourette.json");
    }

    #[test]
    fn stored_weather_carries_its_version_and_every_measure() {
        let stored = serde_json::to_value(at_reference(STATION_DETAIL))
            .expect("should serialize the forecast");

        let read = StationWeather::read(&stored.to_string()).expect("should read it back");

        assert_eq!(stored["version"], STATION_WEATHER_VERSION);
        assert_eq!(stored["nom"], "Gourette");
        assert_eq!(stored["pays"], "FR");
        assert_eq!(stored["alt"], 1800);
        assert_eq!(stored["levels"][0]["level"], "reference");
        assert_eq!(stored["levels"][0]["altitude"], 1800);
        assert_eq!(
            stored["levels"][0]["meteo"]["current"]["time"],
            "2026-12-16T17:30"
        );
        assert_eq!(
            stored["levels"][0]["meteo"]["current"]["wind_gusts_10m"],
            58.7
        );
        assert_eq!(stored.get("meteo"), None, "the key of version 2");
        assert_eq!(read.levels.len(), 1);
        assert_eq!(read.levels[0].meteo.daily.time.len(), 14);
        assert_eq!(
            read.fetched_at, None,
            "stored without the time of its fetch"
        );
    }

    // Issue #64. The answer recorded on 2026-12-17 for the two ends of Gourette holds
    // `"utc_offset_seconds":3600`. The time is 2026-12-17T09:05:00Z, 10:05 at the station.
    #[test]
    fn weather_of_two_altitudes_keeps_their_order_the_fetch_time_and_the_offset() {
        let fetched_at = Timestamp(1_797_498_300_000);
        let forecasts = parse_forecasts(BOTTOM_TOP, 2).expect("should read the answer");

        let weather = StationWeather::at(gourette(), GOURETTE_ENDS, forecasts, fetched_at);
        let stored = serde_json::to_value(&weather).expect("should serialize the forecast");
        let read = StationWeather::read(&stored.to_string()).expect("should read it back");

        assert_eq!(stored["version"], 4);
        assert_eq!(stored["alt"], 1800, "the reference altitude stays");
        assert_eq!(stored["levels"][0]["level"], "bottom");
        assert_eq!(stored["levels"][0]["altitude"], 1353);
        assert_eq!(stored["levels"][1]["level"], "top");
        assert_eq!(stored["levels"][1]["altitude"], 2455);
        assert_eq!(
            stored["levels"][1]["meteo"]["current"]["temperature_2m"],
            -3.5
        );
        assert_eq!(stored["fetched_at"], json!(1_797_498_300_000_u64));
        assert_eq!(stored["levels"][1]["meteo"]["utc_offset_seconds"], 3600);
        assert_eq!(read.fetched_at, Some(fetched_at));
        assert_eq!(read.levels[1].meteo.utc_offset_seconds, Some(3600));
    }

    #[test]
    fn weather_without_its_fetch_time_or_its_offset_writes_no_null() {
        let mut weather = at_reference(STATION_DETAIL);
        weather.levels[0].meteo.utc_offset_seconds = None;

        let stored = serde_json::to_value(&weather).expect("should serialize the forecast");

        assert_eq!(stored.get("fetched_at"), None, "never a null");
        assert_eq!(
            stored["levels"][0]["meteo"].get("utc_offset_seconds"),
            None,
            "never a null"
        );
    }

    #[test]
    fn stored_weather_of_another_version_is_not_read() {
        let current = serde_json::to_value(at_reference(ONE_STATION_AROME))
            .expect("should serialize the forecast");
        // What the site stored before any version: the same answer without one.
        let mut before = current.clone();
        before
            .as_object_mut()
            .expect("should be an object")
            .remove("version");
        let mut other = current.clone();
        other["version"] = json!(STATION_WEATHER_VERSION + 1);
        // What version 2 stored: one forecast under `meteo`, at the reference altitude.
        let version_2 = json!({
            "version": 2, "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333,
            "alt": 1800, "meteo": current["levels"][0]["meteo"]
        });
        // The shape of version 2 under the number of this one: the number alone is not trusted.
        let mut relabelled = version_2.clone();
        relabelled["version"] = json!(STATION_WEATHER_VERSION);
        // What version 3 stored: the same levels, without the time of their fetch.
        let mut version_3 = current.clone();
        version_3["version"] = json!(3);
        let mut without_levels = current.clone();
        without_levels["levels"] = json!([]);

        assert_eq!(STATION_WEATHER_VERSION, 4);
        assert!(StationWeather::read(&current.to_string()).is_some());
        assert!(StationWeather::read(&version_3.to_string()).is_none());
        assert!(
            StationWeather::read(&before.to_string()).is_none(),
            "a 7-day answer stored before the version would be read as 14 days"
        );
        assert!(StationWeather::read(&other.to_string()).is_none());
        assert!(StationWeather::read(&version_2.to_string()).is_none());
        assert!(StationWeather::read(&relabelled.to_string()).is_none());
        assert!(StationWeather::read(&without_levels.to_string()).is_none());
        for text in ["", "{}", "[]", "<html>", r#"{"version": 4}"#] {
            assert!(StationWeather::read(text).is_none(), "{text:?}");
        }
    }
}
