// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What Open-Meteo is asked and what it answers: the query of the site, the URL of a request,
//! and the types an answer is read into. Nothing here opens a socket: a caller fetches
//! the body of a URL and passes it in, so every function is tested on recorded answers.
use crate::bulletins::Jour;
use serde::{Deserialize, Serialize};
use ubac_core::stations::Station;

/// Forecast of one location, as Open-Meteo answers it. Only the fields the site reads are kept.
/// It is also what /api/forecast/{slug} sends to the station page, under `meteo`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Forecast {
    /// Offset of the time zone of the location from UTC at the time of the answer, in seconds,
    /// east of Greenwich positive. The requests send `timezone=auto`, so it is the zone of the
    /// place: the answer recorded on 2026-12-17 for Gourette holds `"utc_offset_seconds":3600`
    /// next to `"timezone":"Europe/Paris"` and `"timezone_abbreviation":"GMT+1"`. The page
    /// writes the time of the fetch with it, without a time zone database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utc_offset_seconds: Option<i32>,
    /// Conditions at the time of the answer. The query of the site asks for them; an answer
    /// without them, such as the recorded answers of the former query of the bulletins, is read
    /// all the same, and none is written back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Current>,
    /// The hourly series.
    pub hourly: Hourly,
    /// The daily series.
    pub daily: Daily,
}

/// Current conditions of a forecast, "based on 15-minutely weather model data"
/// (open-meteo.com/en/docs, read on 2026-12-16). Every measure can be absent or `null`.
///
/// Since issue #120 the query asks two measures of the moment: the weather code and the 0 °C
/// level of the station page are read from the daily and the hourly series. A forecast stored
/// before it holds three more measures and no `time`: they are not read, and the forecast is
/// read all the same.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Current {
    /// Local time of the conditions, `YYYY-MM-DDTHH:MM`, on a quarter of an hour: the answer
    /// recorded on 2026-12-17 for Gourette holds `"time":"2026-12-17T09:15"` next to
    /// `"interval":900`. Absent from a forecast stored before issue #120.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Air temperature at 2 m, in °C.
    pub temperature_2m: Option<f64>,
    /// Wind gusts at 10 m, in km/h.
    pub wind_gusts_10m: Option<f64>,
}

/// Hourly series of a forecast. A value can be `null` (seen on 2026-12-15 with
/// `models=meteofrance_arome_france`, past the range of the model) and a whole series can be
/// absent: both are read as missing values, never as an error.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Hourly {
    /// Local timestamps, `YYYY-MM-DDTHH:MM`.
    pub time: Vec<String>,
    /// Snow depth, in metres.
    #[serde(default)]
    pub snow_depth: Vec<Option<f64>>,
    /// Altitude above sea level of the 0 °C level, in metres. Open-Meteo has no daily form of
    /// it: the day reads its 12:00 value, as it does for the snow depth, and the conditions of
    /// the moment the value of the hour of [`Current::time`].
    #[serde(default)]
    pub freezing_level_height: Vec<Option<f64>>,
}

/// Daily series of a forecast, with the same tolerance for missing values as [`Hourly`].
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Daily {
    /// Local days, `YYYY-MM-DD`.
    pub time: Vec<String>,
    /// WMO weather codes.
    #[serde(default)]
    pub weather_code: Vec<Option<u64>>,
    /// Snowfall, in centimetres.
    #[serde(default)]
    pub snowfall_sum: Vec<Option<f64>>,
    /// Wind speed, in km/h.
    #[serde(default)]
    pub wind_speed_10m_max: Vec<Option<f64>>,
    /// Wind gusts, in km/h.
    #[serde(default)]
    pub wind_gusts_10m_max: Vec<Option<f64>>,
    /// Lowest temperatures, in °C.
    #[serde(default)]
    pub temperature_2m_min: Vec<Option<f64>>,
    /// Highest temperatures, in °C.
    #[serde(default)]
    pub temperature_2m_max: Vec<Option<f64>>,
}

/// Value of a series at `position`, if Open-Meteo gave one.
#[must_use]
pub fn value_at<T: Copy>(series: &[Option<T>], position: usize) -> Option<T> {
    series.get(position).copied().flatten()
}

impl Forecast {
    /// Forecast of the day `date` (`YYYY-MM-DD`), which sits at `position` in the daily series.
    #[must_use]
    pub fn day(&self, date: &str, position: usize) -> Jour {
        let daily = &self.daily;
        Jour {
            neige_cm: snow_depth_at_noon(&self.hourly, date).map(|metres| metres * 100.0),
            fraiche_cm: value_at(&daily.snowfall_sum, position),
            vent_kmh: value_at(&daily.wind_speed_10m_max, position),
            temp_min: value_at(&daily.temperature_2m_min, position),
            temp_max: value_at(&daily.temperature_2m_max, position),
            code: value_at(&daily.weather_code, position),
        }
    }
}

/// Value of the hourly `series` at the local timestamp `time` (`YYYY-MM-DDTHH:MM`). The entry is
/// found by its timestamp in `hourly.time`, never by its position: a day does not have to hold
/// 24 values. `None` when there is no such entry or when the entry holds no number.
fn value_at_time(hourly: &Hourly, series: &[Option<f64>], time: &str) -> Option<f64> {
    let position = hourly.time.iter().position(|entry| entry == time)?;
    value_at(series, position)
}

/// Value of the hourly `series` at 12:00 local time on `date` (`YYYY-MM-DD`), read by its
/// timestamp. `None` when the day has no 12:00 entry or when the entry holds no number.
fn value_at_noon(hourly: &Hourly, series: &[Option<f64>], date: &str) -> Option<f64> {
    value_at_time(hourly, series, &format!("{date}T12:00"))
}

/// Snow depth in metres at 12:00 local time on `date`, read by its timestamp.
#[must_use]
pub fn snow_depth_at_noon(hourly: &Hourly, date: &str) -> Option<f64> {
    value_at_noon(hourly, &hourly.snow_depth, date)
}

/// Altitude in metres of the 0 °C level at 12:00 local time on `date`, read by its timestamp.
#[must_use]
pub fn freezing_level_at_noon(hourly: &Hourly, date: &str) -> Option<f64> {
    value_at_noon(hourly, &hourly.freezing_level_height, date)
}

/// Altitude in metres of the 0 °C level in the hour of `time`, a local time `YYYY-MM-DDTHH:MM`
/// such as the quarter of an hour of [`Current::time`]: the hourly entry of `HH:00`, read by its
/// timestamp (`09:00` for `09:15`). `None` when `time` is not such a time, when the series has
/// no entry for that hour, or when the entry holds no number.
#[must_use]
pub fn freezing_level_in_hour_of(hourly: &Hourly, time: &str) -> Option<f64> {
    let hour = time.get(..13)?;
    value_at_time(hourly, &hourly.freezing_level_height, &format!("{hour}:00"))
}

/// Why the body of an Open-Meteo answer could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ForecastError {
    /// The body is not the JSON of a forecast, or of a list of forecasts.
    #[error("unexpected Open-Meteo answer: {0}")]
    Json(#[from] serde_json::Error),
    /// Open-Meteo did not answer with one forecast per requested location.
    #[error("Open-Meteo answered for {received} locations out of {expected}")]
    LocationCount {
        /// The locations of the request.
        expected: usize,
        /// The forecasts of the answer.
        received: usize,
    },
}

/// Reads the body of an Open-Meteo answer for `expected` locations, in the order of the request.
/// Open-Meteo answers with one object for a single location and with a list of objects for
/// several ("the JSON output changes to a list of structures", open-meteo.com/en/docs): both
/// shapes are read. No network here: the function is tested on recorded answers.
///
/// # Errors
///
/// [`ForecastError::Json`] when the body is not a forecast or a list of forecasts, and
/// [`ForecastError::LocationCount`] when it does not hold `expected` of them.
pub fn parse_forecasts(body: &str, expected: usize) -> Result<Vec<Forecast>, ForecastError> {
    let forecasts: Vec<Forecast> = if body.trim_start().starts_with('[') {
        serde_json::from_str(body)?
    } else {
        vec![serde_json::from_str(body)?]
    };
    if forecasts.len() == expected {
        Ok(forecasts)
    } else {
        Err(ForecastError::LocationCount {
            expected,
            received: forecasts.len(),
        })
    }
}

/// Open-Meteo forecast endpoint. A pass takes its endpoint as a value, so a test can point it at
/// a stand-in and never reach Open-Meteo.
pub const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

/// Number of days of the bulletins, today included: a pass keeps the first days of each answer
/// (issue #114). The map of every station has one address per day, counted from today under
/// this number.
pub const FORECAST_DAYS: usize = 7;

/// Number of days of the forecast of a station page, today included: the `forecast_days` of
/// the query. Open-Meteo allows up to 16 (open-meteo.com/en/docs, read on 2026-12-16). The days
/// past [`FORECAST_DAYS`] are shown apart, as less certain.
pub const STATION_FORECAST_DAYS: usize = 14;

/// What a pass asks Open-Meteo for each location, the only query of the site: the series the
/// bulletins read into [`Jour`], with the temperature and the gusts of the moment, the gusts of
/// each day and the altitude of the 0 °C level, over 14 days, each location in its own time
/// zone. The bulletins (the country pages, the home page, the map and /api/stations) take the
/// first [`FORECAST_DAYS`] days of it: they have no query of their own since issue #114. Names
/// and units were read in the Open-Meteo documentation on 2026-12-16: `wind_gusts_10m` and
/// `wind_gusts_10m_max` in km/h, `freezing_level_height` in metres above sea level.
///
/// Ten variables, the most one call covers: see [`calls_per_location`]. Every `daily` series
/// feeds the bulletins, and both `hourly` series the days of the station page. Issue #120 took
/// three variables out of `current`, when the query held 13, 1.3 calls a location: the 0 °C
/// level of the moment, which the station page reads from the hourly series at the hour of
/// [`Current::time`]; the weather code of the moment, where the page shows the daily code of
/// today; and the wind speed of the moment, where the page keeps the gusts.
///
/// A station is one location, or two when it is asked at both ends of its pistes: see
/// [`crate::Altitudes`]. The documentation names no variable that `elevation` adjusts ("the elevation
/// used for statistical downscaling", which also "effects which grid-cell is selected", read on
/// 2026-12-17). In the answer recorded that day for the bottom and the top of Gourette the two
/// locations are two grid cells, and every series asked then differs between them.
pub(crate) const STATION_PARAMETERS: &str = "current=temperature_2m,wind_gusts_10m\
    &hourly=snow_depth,freezing_level_height\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=14&timezone=auto";

/// Number of weather variables of the query, as Open-Meteo counts them: the names of its
/// `current`, `hourly` and `daily` lists together, a name asked in two lists counted twice.
fn variables() -> usize {
    STATION_PARAMETERS
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(name, _)| matches!(*name, "current" | "hourly" | "daily"))
        .map(|(_, names)| names.split(',').count())
        .sum()
}

/// How many API calls Open-Meteo counts for one location of the query: 1 since issue #120 (10
/// variables over 14 days), where the 13 variables of the query before cost 1.3.
///
/// The rule is the one of the server of Open-Meteo, read on 2026-12-22 at commit f1c7d39 of
/// github.com/open-meteo/open-meteo (release 1.10.1). `calculateQueryWeight`, in
/// `Sources/App/Helper/Writer/ForecastApiResult.swift`, adds up over the locations of a request
/// `max(1, weight)`, where `weight = max(variables / 10, variables / 10 * days / 14)`; the free
/// API charges that sum to its rate limiter and sends it back as `X-RateLimit-Cost`
/// (`Sources/App/Helper/Vapor/ApiKeyManager.swift`). The variables are those of `hourly`,
/// `minutely_15`, `current` and `daily` together, `nParamsHourly + nParamsMinutely +
/// nParamsCurrent + nParamsDaily` in `Sources/App/Controllers/ForecastapiController.swift`: a
/// `current` variable counts, and a name asked in two lists counts in each. That count is
/// multiplied by the members of the models asked: one for `best_match`, the model of
/// `/v1/forecast` when the query names none, as this one does. The pricing page gives the same
/// figures without a word on `current`: "a request for 2 weeks of data with 15 weather
/// variables will be calculated as 1.5 API calls" (open-meteo.com/en/pricing, read on
/// 2026-12-17). Fewer than 10 variables gain nothing more: a location is never less than a call.
#[must_use]
pub fn calls_per_location() -> f64 {
    location_weight(variables(), STATION_FORECAST_DAYS)
}

/// The calls Open-Meteo counts for one location asked `variables` weather variables over `days`
/// days, as `calculateQueryWeight` counts them: see [`calls_per_location`].
fn location_weight(variables: usize, days: usize) -> f64 {
    let variables = variables as f64 / FREE_VARIABLES as f64;
    let days = days as f64 / FREE_DAYS as f64;
    variables.max(variables * days).max(1.0)
}

/// Weather variables one API call of Open-Meteo covers, the `referenceVariables` of
/// `calculateQueryWeight`: see [`calls_per_location`].
const FREE_VARIABLES: usize = 10;

/// Days one API call of Open-Meteo covers, the `referenceDays` of `calculateQueryWeight`: see
/// [`calls_per_location`].
const FREE_DAYS: usize = 14;

/// Most locations sent to Open-Meteo in one request. Open-Meteo documents no maximum, but its
/// front server refuses a long URL: on 2026-12-15 a request for 500 locations (a URL of about
/// 7 kB) was answered and one for 1000 (about 14 kB) got `414 Request-URI Too Large`. With
/// coordinates of three decimals a station takes under 30 characters of the URL, so 100 stations
/// stay near 3 kB, well under that.
pub const MAX_LOCATIONS_PER_REQUEST: usize = 100;

/// One location of a forecast request: a point, and the elevation its forecast is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    /// Latitude, in degrees.
    pub lat: f64,
    /// Longitude, in degrees.
    pub lon: f64,
    /// Metres above sea level: the `elevation` Open-Meteo adapts the forecast to.
    pub elevation: u32,
}

impl Location {
    /// `station` at `elevation`.
    #[must_use]
    pub const fn at(station: &Station, elevation: u32) -> Self {
        Self {
            lat: station.lat,
            lon: station.lon,
            elevation,
        }
    }

    /// `station` at its reference altitude, the `alt` of `stations.json`.
    #[must_use]
    pub const fn reference(station: &Station) -> Self {
        Self::at(station, station.alt)
    }
}

/// URL of the forecast of `locations` at `endpoint`, the only place where the Open-Meteo query
/// is written. Latitudes, longitudes and elevations are comma separated lists in the same order,
/// one entry per location, and Open-Meteo answers in that order. The same point may be listed
/// twice with two elevations: it is then two locations of the answer.
#[must_use]
pub fn forecast_url(endpoint: &str, locations: &[Location]) -> String {
    let list =
        |field: fn(&Location) -> String| locations.iter().map(field).collect::<Vec<_>>().join(",");
    format!(
        "{endpoint}?latitude={}&longitude={}&elevation={}&{STATION_PARAMETERS}",
        list(|location| location.lat.to_string()),
        list(|location| location.lon.to_string()),
        list(|location| location.elevation.to_string()),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        FORECAST_DAYS, FORECAST_ENDPOINT, Forecast, ForecastError, Hourly, Location,
        MAX_LOCATIONS_PER_REQUEST, STATION_FORECAST_DAYS, STATION_PARAMETERS, calls_per_location,
        forecast_url, freezing_level_at_noon, freezing_level_in_hour_of, location_weight,
        parse_forecasts, snow_depth_at_noon, variables,
    };
    use serde_json::{Value, json};
    use ubac_core::stations::{Station, station_par_slug};

    /// Synthetic answers whose local days have 24, 23 and 25 hours. See its `description`.
    const DST: &str = include_str!("../tests/fixtures/open-meteo-dst.json");
    /// Recorded answer for the three stations: a list of three forecasts, without a gap.
    const THREE_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-three-stations.json");
    /// Recorded answer for La Pierre Saint-Martin and Gourette only.
    const TWO_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-two-stations.json");
    /// Recorded answer for Gourette alone, with `&models=meteofrance_arome_france` added: a single
    /// object, not a list, whose series hold real `null` values past the range of the model.
    const ONE_STATION_AROME: &str =
        include_str!("../tests/fixtures/open-meteo-one-station-arome.json");
    /// Real answer for Gourette to the station query, recorded on 2026-12-16 with one request to
    /// the URL of `forecast_url` and the User-Agent of the site: a single object with `current`,
    /// 14 days, the gusts and the 0 °C level, without a gap. The query then held 13 variables,
    /// and `current` five measures: the three issue #120 took out are read no more.
    const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");
    /// Real answer for Gourette to the station query for two locations, the same point at the
    /// bottom (1 353 m) and at the top (2 455 m) of its pistes, recorded on 2026-12-17: a list of
    /// two forecasts, in the order of the request, each with the five measures of `current` of
    /// the query of 13 variables.
    const BOTTOM_TOP: &str = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");

    /// La Pierre Saint-Martin, Gourette and Baqueira Beret: the stations of the recorded
    /// answers, in the order of the request.
    fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
    }

    // Issue #114: the bulletins are the first days of the answer, so the query asks for at least
    // the days the map of every station links to.
    #[test]
    fn query_asks_for_the_days_the_pages_link_to() {
        assert!(STATION_PARAMETERS.contains(&format!("&forecast_days={STATION_FORECAST_DAYS}&")));
        const { assert!(FORECAST_DAYS <= STATION_FORECAST_DAYS) };
    }

    // Issue #114: the bulletins have no query of their own. Every series they read into a day
    // must stay in the query of the site, whatever is taken out of it to spare calls.
    #[test]
    fn query_holds_every_series_of_the_bulletins() {
        let list = |name: &str| -> Vec<&str> {
            STATION_PARAMETERS
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, names)| names.split(',').collect())
                .unwrap_or_default()
        };

        assert!(list("hourly").contains(&"snow_depth"), "snow on the ground");
        for series in [
            "weather_code",
            "snowfall_sum",
            "wind_speed_10m_max",
            "temperature_2m_min",
            "temperature_2m_max",
        ] {
            assert!(list("daily").contains(&series), "{series}");
        }
        assert_eq!(list("timezone"), ["auto"], "the days of each station");
    }

    // Issue #120: ten variables over 14 days are one call, where the 13 of the query before
    // were 1.3.
    #[test]
    fn a_location_is_one_call() {
        assert_eq!(variables(), 10);
        assert!((calls_per_location() - 1.0).abs() < 1e-9);
    }

    // `calculateQueryWeight` of the server of Open-Meteo, read on 2026-12-22 at commit f1c7d39:
    // `max(1, max(variables / 10, variables / 10 * days / 14))` for each location.
    #[test]
    fn weight_of_a_location_is_the_one_of_the_server() {
        let cases = [
            ((13, 14), 1.3),
            ((10, 14), 1.0),
            ((9, 14), 1.0),
            ((15, 14), 1.5),
            ((13, 7), 1.3),
            ((20, 28), 4.0),
            // A product of two ratios floored at 1 would count 2: the server counts 1.
            ((5, 28), 1.0),
        ];

        for ((variables, days), calls) in cases {
            let weight = location_weight(variables, days);
            assert!(
                (weight - calls).abs() < 1e-9,
                "{variables} variables over {days} days: {weight}"
            );
        }
    }

    fn hourly(value: Value) -> Hourly {
        serde_json::from_value(value).expect("should read the hourly series")
    }

    /// Noon snow depth of every day of one answer of the daylight saving fixture.
    fn noon_depths(answer: &str) -> Vec<(String, Option<f64>)> {
        let fixture: Value = serde_json::from_str(DST).expect("should parse the fixture");
        let forecast: Forecast =
            serde_json::from_value(fixture[answer].clone()).expect("should read the answer");
        forecast
            .daily
            .time
            .iter()
            .map(|date| (date.clone(), snow_depth_at_noon(&forecast.hourly, date)))
            .collect()
    }

    #[test]
    fn noon_depth_is_read_on_and_after_a_23_hour_day() {
        let depths = noon_depths("spring_forward");

        assert_eq!(
            depths,
            [
                ("2026-03-28".to_owned(), Some(0.12)),
                ("2026-03-29".to_owned(), Some(0.35)),
                ("2026-03-30".to_owned(), Some(0.59)),
            ],
            "a fixed index would read 0.36 and 0.60, the 13:00 values"
        );
    }

    #[test]
    fn noon_depth_is_read_on_and_after_a_25_hour_day() {
        let depths = noon_depths("fall_back");

        assert_eq!(
            depths,
            [
                ("2026-10-24".to_owned(), Some(0.12)),
                ("2026-10-25".to_owned(), Some(0.37)),
                ("2026-10-26".to_owned(), Some(0.61)),
            ],
            "a fixed index would read 0.36 and 0.60, the 11:00 values"
        );
    }

    #[test]
    fn a_day_without_a_noon_entry_has_no_depth() {
        let series = hourly(
            json!({"time": ["2026-03-28T11:00", "2026-03-28T13:00"], "snow_depth": [0.1, 0.2]}),
        );

        assert_eq!(snow_depth_at_noon(&series, "2026-03-28"), None);
    }

    #[test]
    fn a_null_or_absent_depth_is_a_missing_value() {
        let null = hourly(json!({"time": ["2026-03-28T12:00"], "snow_depth": [null]}));
        let short =
            hourly(json!({"time": ["2026-03-28T11:00", "2026-03-28T12:00"], "snow_depth": [0.1]}));
        let absent = hourly(json!({"time": ["2026-03-28T12:00"]}));

        assert_eq!(snow_depth_at_noon(&null, "2026-03-28"), None);
        assert_eq!(snow_depth_at_noon(&short, "2026-03-28"), None);
        assert_eq!(snow_depth_at_noon(&absent, "2026-03-28"), None);
    }

    #[test]
    fn single_location_answer_is_an_object_with_real_nulls() {
        let forecasts = parse_forecasts(ONE_STATION_AROME, 1).expect("should read the answer");

        let forecast = &forecasts[0];
        let today = forecast.day(&forecast.daily.time[0], 0);
        let later = forecast.day(&forecast.daily.time[3], 3);

        assert_eq!(forecast.daily.time.len(), 7);
        assert_eq!(today.neige_cm, None, "this model gives no snow depth");
        assert_eq!(today.temp_max, Some(5.7));
        assert_eq!(today.code, Some(3));
        assert_eq!(later.temp_max, None, "past the range of the model");
        assert_eq!(later.code, None);
        let sent = serde_json::to_value(forecast).expect("should serialize the forecast");
        assert_eq!(sent["daily"]["temperature_2m_max"][3], Value::Null);
        assert_eq!(sent["hourly"]["time"][12], "2026-12-15T12:00");
    }

    #[test]
    fn wrong_number_of_stations_is_an_error() {
        let two_for_three = parse_forecasts(TWO_STATIONS, 3);
        let three_for_two = parse_forecasts(THREE_STATIONS, 2);
        let one_for_two = parse_forecasts(ONE_STATION_AROME, 2);

        assert!(matches!(
            two_for_three,
            Err(ForecastError::LocationCount {
                expected: 3,
                received: 2
            })
        ));
        assert!(matches!(
            three_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 3
            })
        ));
        assert!(matches!(
            one_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 1
            })
        ));
        assert_eq!(
            two_for_three
                .expect_err("should refuse the answer")
                .to_string(),
            "Open-Meteo answered for 2 locations out of 3"
        );
    }

    #[test]
    fn an_answer_that_is_not_a_forecast_is_an_error() {
        // What Open-Meteo answers, with a 400 status, to lists of different lengths.
        let refusal = r#"{"reason":"Parameter 'latitude' and 'longitude' must have the same number of elements","error":true}"#;
        let without_days = r#"{"hourly": {"time": []}, "daily": {}}"#;

        for body in [refusal, without_days, "", "<html>414</html>", "[1]"] {
            assert!(
                matches!(parse_forecasts(body, 1), Err(ForecastError::Json(_))),
                "body {body:?}"
            );
        }
    }

    #[test]
    fn forecast_url_lists_the_locations_in_their_order() {
        let three: Vec<Location> = three_stations()
            .into_iter()
            .map(Location::reference)
            .collect();

        let three = forecast_url(FORECAST_ENDPOINT, &three);

        assert!(
            three.starts_with(
                "https://api.open-meteo.com/v1/forecast\
                 ?latitude=42.978,42.958,42.699&longitude=-0.75,-0.333,0.935\
                 &elevation=1850,1800,2000&current="
            ),
            "{three}"
        );
    }

    // The URL of the recorded answers, with the three measures of `current` issue #120 took out.
    #[test]
    fn station_request_asks_ten_variables() {
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let url = forecast_url(FORECAST_ENDPOINT, &[Location::reference(gourette)]);

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958&longitude=-0.333&elevation=1800\
             &current=temperature_2m,wind_gusts_10m\
             &hourly=snow_depth,freezing_level_height\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=14&timezone=auto"
        );
    }

    #[test]
    fn freezing_level_of_a_day_is_read_at_noon_by_its_timestamp() {
        let series = hourly(json!({
            "time": ["2026-03-28T11:00", "2026-03-28T12:00", "2026-03-29T13:00"],
            "freezing_level_height": [1500.0, 1650.0, 1800.0]
        }));

        assert_eq!(freezing_level_at_noon(&series, "2026-03-28"), Some(1650.0));
        assert_eq!(
            freezing_level_at_noon(&series, "2026-03-29"),
            None,
            "no 12:00 entry"
        );
        assert_eq!(snow_depth_at_noon(&series, "2026-03-28"), None);
    }

    #[test]
    fn station_request_for_both_ends_lists_the_point_twice() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let locations = [Location::at(gourette, 1353), Location::at(gourette, 2455)];

        let url = forecast_url(FORECAST_ENDPOINT, &locations);

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958,42.958\
             &longitude=-0.333,-0.333&elevation=1353,2455\
             &current=temperature_2m,wind_gusts_10m\
             &hourly=snow_depth,freezing_level_height\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=14&timezone=auto"
        );
        assert!(locations.len() <= MAX_LOCATIONS_PER_REQUEST);
    }

    #[test]
    fn answer_with_the_wrong_number_of_locations_is_no_station_forecast() {
        let one_for_two = parse_forecasts(STATION_DETAIL, 2);
        let two_for_one = parse_forecasts(BOTTOM_TOP, 1);

        assert!(matches!(
            one_for_two,
            Err(ForecastError::LocationCount {
                expected: 2,
                received: 1
            })
        ));
        assert!(matches!(
            two_for_one,
            Err(ForecastError::LocationCount {
                expected: 1,
                received: 2
            })
        ));
    }

    // What the recorded answer says of each measure the page shows. The documentation of
    // Open-Meteo (open-meteo.com/en/docs, read on 2026-12-17) names no variable: `elevation` is
    // "used for statistical downscaling", and the elevation "effects which grid-cell is
    // selected". The answer shows the second effect: its two locations are two grid cells
    // (longitudes -0.34 and -0.32), so every measure differs, the wind and the 0 °C level too.
    #[test]
    fn every_measure_of_the_recorded_answer_differs_between_the_two_ends() {
        let answer: Value = serde_json::from_str(BOTTOM_TOP).expect("should parse the fixture");
        let (bottom, top) = (&answer[0], &answer[1]);

        assert_eq!(bottom["elevation"], 1353.0);
        assert_eq!(top["elevation"], 2455.0);
        assert_ne!(bottom["longitude"], top["longitude"], "two grid cells");
        assert_eq!(bottom["daily"]["time"], top["daily"]["time"]);
        assert_eq!(bottom["hourly"]["time"], top["hourly"]["time"]);
        for series in [
            "weather_code",
            "snowfall_sum",
            "wind_speed_10m_max",
            "wind_gusts_10m_max",
            "temperature_2m_min",
            "temperature_2m_max",
        ] {
            assert_ne!(bottom["daily"][series], top["daily"][series], "{series}");
        }
        for series in ["snow_depth", "freezing_level_height"] {
            assert_ne!(bottom["hourly"][series], top["hourly"][series], "{series}");
        }
        for measure in ["temperature_2m", "wind_gusts_10m"] {
            assert_ne!(
                bottom["current"][measure], top["current"][measure],
                "{measure}"
            );
        }
    }

    // Issue #120: the 0 °C level of the moment is the hourly entry of the hour of `current.time`.
    // The recorded answers hold their measures of the moment beside it: 2 770 m at 17:30 where
    // the hourly series gives 2 790 m at 17:00, and 2 060 m and 2 000 m at 09:15 at the bottom
    // and at the top of Gourette, where it gives 2 070 m and 2 000 m at 09:00.
    #[test]
    fn freezing_level_of_the_moment_is_read_in_the_hour_of_the_current_time() {
        let detail = &parse_forecasts(STATION_DETAIL, 1).expect("should read the answer")[0];
        let ends = parse_forecasts(BOTTOM_TOP, 2).expect("should read the answer");
        let at_current = |forecast: &Forecast| {
            let time = forecast.current.as_ref()?.time.as_deref()?;
            freezing_level_in_hour_of(&forecast.hourly, time)
        };

        assert_eq!(
            detail.current.as_ref().and_then(|now| now.time.as_deref()),
            Some("2026-12-16T17:30")
        );
        assert_eq!(at_current(detail), Some(2790.0));
        assert_eq!(at_current(&ends[0]), Some(2070.0), "the bottom");
        assert_eq!(at_current(&ends[1]), Some(2000.0), "the top");
    }

    #[test]
    fn freezing_level_of_an_hour_the_series_lacks_or_of_no_time_is_missing() {
        let series = hourly(json!({
            "time": ["2026-12-17T09:00", "2026-12-17T10:00", "2026-12-17T11:00"],
            "freezing_level_height": [2000.0, null]
        }));

        assert_eq!(
            freezing_level_in_hour_of(&series, "2026-12-17T09:45"),
            Some(2000.0)
        );
        assert_eq!(
            freezing_level_in_hour_of(&series, "2026-12-17T10:00"),
            None,
            "a null value"
        );
        assert_eq!(
            freezing_level_in_hour_of(&series, "2026-12-17T11:15"),
            None,
            "past the end of the series"
        );
        assert_eq!(
            freezing_level_in_hour_of(&series, "2026-12-17T12:00"),
            None,
            "no entry for that hour"
        );
        for time in ["", "2026-12-17", "17:30"] {
            assert_eq!(freezing_level_in_hour_of(&series, time), None, "{time:?}");
        }
    }

    // An answer to the query before issue #120 holds five measures of the moment: it is read,
    // the three no longer asked are dropped, and none is written back.
    #[test]
    fn answer_with_the_five_measures_of_before_is_read_and_written_with_three() {
        let forecast = &parse_forecasts(STATION_DETAIL, 1).expect("should read the answer")[0];

        let written = serde_json::to_value(forecast).expect("should serialize the forecast");

        assert_eq!(
            written["current"],
            json!({"time": "2026-12-16T17:30", "temperature_2m": 4.8, "wind_gusts_10m": 58.7})
        );
    }

    // What a pass stored before issue #120: the five measures of the moment, without their time.
    #[test]
    fn stored_forecast_without_a_current_time_is_read() {
        let mut stored: Value = serde_json::from_str(STATION_DETAIL).expect("should be JSON");
        stored["current"] = json!({
            "temperature_2m": 4.8, "weather_code": 3, "wind_speed_10m": 26.0,
            "wind_gusts_10m": 58.7, "freezing_level_height": 2770.0
        });

        let forecast: Forecast = serde_json::from_value(stored).expect("should read it");

        let current = forecast.current.expect("should hold the conditions");
        assert_eq!(current.time, None);
        assert_eq!(current.temperature_2m, Some(4.8));
        assert_eq!(current.wind_gusts_10m, Some(58.7));
    }
}
