// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What Open-Meteo is asked and what it answers: the two queries of the site, the URL of a
//! request, and the types an answer is read into. Nothing here opens a socket: a caller fetches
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
    /// Conditions at the time of the answer. Only the station query asks for them: the answer to
    /// the query of the bulletins has none, and none is written back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<Current>,
    /// The hourly series.
    pub hourly: Hourly,
    /// The daily series.
    pub daily: Daily,
}

/// Current conditions of a forecast, "based on 15-minutely weather model data"
/// (open-meteo.com/en/docs, read on 2026-12-16). Every measure can be absent or `null`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Current {
    /// Air temperature at 2 m, in °C.
    pub temperature_2m: Option<f64>,
    /// WMO weather code.
    pub weather_code: Option<u64>,
    /// Wind speed at 10 m, in km/h.
    pub wind_speed_10m: Option<f64>,
    /// Wind gusts at 10 m, in km/h.
    pub wind_gusts_10m: Option<f64>,
    /// Altitude above sea level of the 0 °C level, in metres.
    pub freezing_level_height: Option<f64>,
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
    /// it: the day reads its 12:00 value, as it does for the snow depth.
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

/// Value of the hourly `series` at 12:00 local time on `date` (`YYYY-MM-DD`). The entry is found
/// by its timestamp in `hourly.time`, never by its position: a day does not have to hold 24
/// values. `None` when the day has no 12:00 entry or when the entry holds no number.
fn value_at_noon(hourly: &Hourly, series: &[Option<f64>], date: &str) -> Option<f64> {
    let noon = format!("{date}T12:00");
    let position = hourly.time.iter().position(|time| *time == noon)?;
    value_at(series, position)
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

/// Number of days of a forecast, today included: the `forecast_days` of the query of the bulletins.
/// A country page has one address per day, counted from today under this number.
pub const FORECAST_DAYS: usize = 7;

/// What the request of the bulletins asks for (the country pages, the home page, the map and
/// /api/stations): the series read into [`Jour`], over 7 days, each location in its own time zone.
pub(crate) const FORECAST_PARAMETERS: &str = "hourly=snow_depth\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=7&timezone=auto";

/// Number of days of the forecast of a station page, today included: the `forecast_days` of
/// the station query. Open-Meteo allows up to 16 (open-meteo.com/en/docs, read on
/// 2026-12-16). The days past [`FORECAST_DAYS`] are shown apart, as less certain.
pub const STATION_FORECAST_DAYS: usize = 14;

/// What the request of a station page asks for: the series of the bulletins, with the current
/// conditions, the gusts and the altitude of the 0 °C level, over 14 days. Names and units were
/// read in the Open-Meteo documentation on 2026-12-16: `wind_gusts_10m` and `wind_gusts_10m_max`
/// in km/h, `freezing_level_height` in metres above sea level, hourly only.
///
/// The request holds one location, or two for a station asked at both ends of its pistes: see
/// [`crate::Altitudes`]. The documentation names no variable that `elevation` adjusts ("the elevation
/// used for statistical downscaling", which also "effects which grid-cell is selected", read on
/// 2026-12-17). In the answer recorded that day for the bottom and the top of Gourette the two
/// locations are two grid cells, and every series asked here differs between them.
pub(crate) const STATION_PARAMETERS: &str = "current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
    &hourly=snow_depth,freezing_level_height\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=14&timezone=auto";

/// Which of the two requests a forecast URL carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    /// The seven days of the bulletins, for any number of stations.
    Bulletins,
    /// The detailed forecast of one station page.
    Station,
}

impl Query {
    /// The query string of the request, after its locations.
    pub(crate) const fn parameters(self) -> &'static str {
        match self {
            Self::Bulletins => FORECAST_PARAMETERS,
            Self::Station => STATION_PARAMETERS,
        }
    }

    /// Number of days the request asks for, today included.
    const fn days(self) -> usize {
        match self {
            Self::Bulletins => FORECAST_DAYS,
            Self::Station => STATION_FORECAST_DAYS,
        }
    }

    /// Number of weather variables the request asks for: the names of its `current`, `hourly`
    /// and `daily` lists together.
    fn variables(self) -> usize {
        self.parameters()
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .filter(|(name, _)| matches!(*name, "current" | "hourly" | "daily"))
            .map(|(_, names)| names.split(',').count())
            .sum()
    }

    /// How many API calls Open-Meteo counts for one location of the request. "Requests for data
    /// covering more than 10 weather variables or extending over a period of more than 2 weeks
    /// for a single location are considered multiple API calls", and "a request for 2 weeks of
    /// data with 15 weather variables will be calculated as 1.5 API calls"
    /// (open-meteo.com/en/pricing, "How is one API call defined?", read on 2026-12-17). The
    /// page does not say whether the `current` variables count: they are counted here, which
    /// can only overstate the cost. The request of the bulletins is then 1 call a location (6
    /// variables, 7 days) and the one of a station page 1.3 (13 variables, 14 days).
    #[must_use]
    pub fn calls_per_location(self) -> f64 {
        let ratio = |value: usize, free: usize| (value as f64 / free as f64).max(1.0);
        ratio(self.variables(), FREE_VARIABLES) * ratio(self.days(), FREE_DAYS)
    }
}

/// Weather variables one API call of Open-Meteo covers: see [`Query::calls_per_location`].
const FREE_VARIABLES: usize = 10;

/// Days one API call of Open-Meteo covers: see [`Query::calls_per_location`].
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

/// URL of the forecast of `locations` at `endpoint` for `query`, the only place where the
/// Open-Meteo query is written. Latitudes, longitudes and elevations are comma separated lists in
/// the same order, one entry per location, and Open-Meteo answers in that order. The same point
/// may be listed twice with two elevations: it is then two locations of the answer.
#[must_use]
pub fn forecast_url(endpoint: &str, locations: &[Location], query: Query) -> String {
    let list =
        |field: fn(&Location) -> String| locations.iter().map(field).collect::<Vec<_>>().join(",");
    format!(
        "{endpoint}?latitude={}&longitude={}&elevation={}&{}",
        list(|location| location.lat.to_string()),
        list(|location| location.lon.to_string()),
        list(|location| location.elevation.to_string()),
        query.parameters(),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        FORECAST_DAYS, FORECAST_ENDPOINT, FORECAST_PARAMETERS, Forecast, ForecastError, Hourly,
        Location, MAX_LOCATIONS_PER_REQUEST, Query, STATION_FORECAST_DAYS, STATION_PARAMETERS,
        forecast_url, freezing_level_at_noon, parse_forecasts, snow_depth_at_noon,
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
    /// 14 days, the gusts and the 0 °C level, without a gap.
    const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");
    /// Real answer for Gourette to the station query for two locations, the same point at the
    /// bottom (1 353 m) and at the top (2 455 m) of its pistes, recorded on 2026-12-17: a list of
    /// two forecasts, in the order of the request.
    const BOTTOM_TOP: &str = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");

    /// La Pierre Saint-Martin, Gourette and Baqueira Beret: the stations of the recorded
    /// answers, in the order of the request.
    fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
    }

    #[test]
    fn forecast_request_asks_for_the_days_the_pages_link_to() {
        assert!(FORECAST_PARAMETERS.contains(&format!("&forecast_days={FORECAST_DAYS}&")));
    }

    // The figures of open-meteo.com/en/pricing, read on 2026-12-17: more than 10 variables or
    // more than two weeks for one location count as more than one call.
    #[test]
    fn a_location_of_the_bulletins_is_one_call_and_one_of_a_station_page_more() {
        assert_eq!(Query::Bulletins.variables(), 6);
        assert_eq!(Query::Station.variables(), 13);
        assert!((Query::Bulletins.calls_per_location() - 1.0).abs() < 1e-9);
        assert!((Query::Station.calls_per_location() - 1.3).abs() < 1e-9);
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
    fn forecast_url_is_the_recorded_request() {
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let three: Vec<Location> = three_stations()
            .into_iter()
            .map(Location::reference)
            .collect();

        let one = forecast_url(
            FORECAST_ENDPOINT,
            &[Location::reference(gourette)],
            Query::Bulletins,
        );
        let three = forecast_url(FORECAST_ENDPOINT, &three, Query::Bulletins);

        assert_eq!(
            one,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958&longitude=-0.333&elevation=1800\
             &hourly=snow_depth\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=7&timezone=auto"
        );
        assert!(
            three.contains(
                "?latitude=42.978,42.958,42.699&longitude=-0.75,-0.333,0.935\
                 &elevation=1850,1800,2000&hourly="
            ),
            "{three}"
        );
    }

    #[test]
    fn station_request_is_the_recorded_one_and_leaves_the_bulletins_alone() {
        let gourette = station_par_slug("gourette").expect("should be a known station");

        let url = forecast_url(
            FORECAST_ENDPOINT,
            &[Location::reference(gourette)],
            Query::Station,
        );

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958&longitude=-0.333&elevation=1800\
             &current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
             &hourly=snow_depth,freezing_level_height\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=14&timezone=auto"
        );
        assert!(STATION_PARAMETERS.contains(&format!("&forecast_days={STATION_FORECAST_DAYS}&")));
        for extra in [
            "current=",
            "wind_gusts",
            "freezing_level",
            "forecast_days=14",
        ] {
            assert!(
                !FORECAST_PARAMETERS.contains(extra),
                "the request of the bulletins asks for {extra}"
            );
        }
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
    fn station_request_for_both_ends_is_the_recorded_one() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let locations = [Location::at(gourette, 1353), Location::at(gourette, 2455)];

        let url = forecast_url(FORECAST_ENDPOINT, &locations, Query::Station);

        assert_eq!(
            url,
            "https://api.open-meteo.com/v1/forecast?latitude=42.958,42.958\
             &longitude=-0.333,-0.333&elevation=1353,2455\
             &current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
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
        for measure in [
            "temperature_2m",
            "weather_code",
            "wind_speed_10m",
            "wind_gusts_10m",
            "freezing_level_height",
        ] {
            assert_ne!(
                bottom["current"][measure], top["current"][measure],
                "{measure}"
            );
        }
    }
}
