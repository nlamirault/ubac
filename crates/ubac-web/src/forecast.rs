// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The forecasts the site shows, and their routes.
//!
//! No page view and no route asks Open-Meteo. A pass of the crate `ubac-forecast` fetches the
//! forecasts of every station on a schedule (the Cron Triggers of the Worker, `make forecasts`
//! locally) and stores them: the bulletins of every station as one object, and the detailed
//! forecast of each station as its own. This module reads what was stored, from where
//! [`ForecastFiles`] says, and turns it into what a page shows. The cost at Open-Meteo is then
//! the stations times the passes a day, whatever the traffic.
//!
//! What a pass could not fetch stays as the pass before stored it: a page then shows the older
//! forecast, with the time it was fetched. Before the first pass there is no forecast at all:
//! the pages keep their frame and say that the forecast is unavailable, and the routes answer
//! 503.
use crate::cache::{CACHE_BULLETINS, CACHE_FORECAST, Cached, cached};
use crate::upstream::{Upstream, journal};
use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header},
};
use serde::Serialize;
use std::collections::HashMap;
use ubac_core::stations::{STATIONS, Station, station_par_slug, stations_in_country};
use ubac_core::status::Timestamp;
pub(crate) use ubac_forecast::Altitudes;
pub(crate) use ubac_forecast::Jour;
pub(crate) use ubac_forecast::open_meteo::FORECAST_DAYS;
use ubac_forecast::open_meteo::{
    Forecast, STATION_FORECAST_DAYS, freezing_level_at_noon, freezing_level_in_hour_of, value_at,
};
use ubac_forecast::{BULLETINS_KEY, Bulletins, Level, LevelForecast, StationWeather, station_key};

/// The altitude the bulletins of `station` are read at: the top of its pistes when it is asked
/// at both ends, its reference altitude otherwise (issue #114). The pages write it beside the
/// figures of the bulletins.
pub(crate) fn bulletin_altitude(station: &Station) -> u32 {
    Altitudes::for_station(station).bulletin().1
}

/// Bulletin d'une station : la station et ses prévisions, jour par jour.
#[derive(Debug, Serialize)]
pub(crate) struct Bulletin<'a> {
    /// Écrite à plat : slug, nom, pays, lat, lon et alt sont au même niveau que `jours`. Le slug
    /// sert d'adresse à la fiche, /{lang}/resort/{slug}.
    #[serde(flatten)]
    pub(crate) station: &'a Station,
    /// One forecast per day of the answer, in the order of its `dates`.
    pub(crate) jours: Vec<Jour>,
}

/// The bulletins of some stations over the days they share. It is the answer of /api/stations
/// and what the pages are written from. There is at least one day and one station, and every
/// station has one forecast per day.
#[derive(Debug, Serialize)]
pub(crate) struct Reponse<'a> {
    pub(crate) dates: Vec<String>,
    pub(crate) stations: Vec<Bulletin<'a>>,
}

/// Gusts above this speed, in km/h, make a day of strong wind: the page says that the lifts at
/// the top may stop. A first value, to adjust with use.
pub(crate) const STRONG_GUST_KMH: f64 = 60.0;

/// New snow from which a day counts as a day with snow, in cm: its row of a table is set apart,
/// and the sentence of the week names the first such day of the later days (issue #126). Half a
/// centimetre is the least that the tables write as `+1 cm`: a day they set apart never reads
/// `+0 cm`, and the sentence names no day before the first row they set apart.
pub(crate) const SNOWY_DAY_CM: f64 = 0.5;

/// Name of the R2 binding of the forecasts in `wrangler.jsonc`.
#[cfg(target_arch = "wasm32")]
pub(crate) const BUCKET_BINDING: &str = "ubac_forecasts";

/// Where the forecasts a pass stored are read from. A key of the pass names an object of the
/// bucket or a file of the directory: `bulletins.json` and `stations/{slug}.json`, and the
/// ratings of the avalanche pass, `avalanche/{source}.json`.
#[derive(Clone, Debug, Default)]
pub enum ForecastFiles {
    /// Nowhere: the site has no forecast. For the tests of the pages that need none.
    #[default]
    Nowhere,
    /// The directory `make forecasts` writes, `.cache/forecasts`. For the local server.
    #[cfg(not(target_arch = "wasm32"))]
    Directory(std::path::PathBuf),
    /// The R2 bucket bound to the Worker as `ubac_forecasts`, which the scheduled handler of
    /// the Worker writes.
    #[cfg(target_arch = "wasm32")]
    Bucket(worker::Env),
    /// What a test stored, by key.
    #[cfg(test)]
    Memory(std::sync::Arc<HashMap<String, String>>),
}

/// Why a stored forecast could not be read from where it is kept.
#[derive(Debug)]
pub(crate) struct ForecastFileError(String);

impl core::fmt::Display for ForecastFileError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl ForecastFiles {
    /// The text stored under `key`, or `None` when nothing is. `key` is a key of a pass, made
    /// of the slug of a known station: it names no file outside the directory.
    #[cfg(not(target_arch = "wasm32"))]
    #[expect(
        clippy::unused_async,
        reason = "same signature as the Worker, which waits for R2"
    )]
    pub(crate) async fn read(&self, key: &str) -> Result<Option<String>, ForecastFileError> {
        match self {
            Self::Nowhere => Ok(None),
            Self::Directory(directory) => {
                let path = directory.join(key);
                match std::fs::read_to_string(&path) {
                    Ok(text) => Ok(Some(text)),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(error) => Err(ForecastFileError(format!("{}: {error}", path.display()))),
                }
            }
            #[cfg(test)]
            Self::Memory(stored) => Ok(stored.get(key).cloned()),
        }
    }

    /// The text stored under `key`, or `None` when nothing is.
    #[cfg(target_arch = "wasm32")]
    #[worker::send]
    pub(crate) async fn read(&self, key: &str) -> Result<Option<String>, ForecastFileError> {
        let Self::Bucket(env) = self else {
            return Ok(None);
        };
        let failed = |error: worker::Error| ForecastFileError(format!("R2 object {key}: {error}"));
        let bucket = env.bucket(BUCKET_BINDING).map_err(failed)?;
        let Some(object) = bucket.get(key).execute().await.map_err(failed)? else {
            return Ok(None);
        };
        match object.body() {
            Some(body) => body.text().await.map(Some).map_err(failed),
            None => Ok(None),
        }
    }
}

/// Why a page or a route has no forecast to show.
#[derive(Debug)]
pub(crate) enum NoForecast {
    /// The place the forecasts are kept in did not answer.
    Files(ForecastFileError),
    /// Nothing is stored under this key: no pass wrote it yet.
    NotStored(String),
    /// What is stored under this key is not a forecast this version of the site reads, as after
    /// a deployment that changes the stored format and before the next pass.
    Unreadable(String),
}

impl core::fmt::Display for NoForecast {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Files(error) => write!(f, "{error}"),
            Self::NotStored(key) => write!(f, "{key}: no forecast stored yet"),
            Self::Unreadable(key) => write!(f, "{key}: not a forecast this site reads"),
        }
    }
}

impl core::error::Error for NoForecast {}

impl NoForecast {
    /// The status of a route that has no forecast to answer: 502 when the place they are kept
    /// in failed, 503 while the forecast is waiting for a pass.
    fn status(&self) -> StatusCode {
        journal(&format!("forecast: {self}"));
        match self {
            Self::Files(_) => StatusCode::BAD_GATEWAY,
            Self::NotStored(_) | Self::Unreadable(_) => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

/// The text stored under `key` in `files`.
async fn stored_text(files: &ForecastFiles, key: &str) -> Result<String, NoForecast> {
    files
        .read(key)
        .await
        .map_err(NoForecast::Files)?
        .ok_or_else(|| NoForecast::NotStored(key.to_owned()))
}

/// The bulletins of `stations`, in their order, read from `stored`, the bulletins of a pass.
/// A station is found by its slug, never by its position: the stations of the site and those
/// of the last pass differ after a deployment that adds or removes one. A station the pass did
/// not know has a day without a measure on every date, which the pages show as dashes, until
/// the next pass. `None` when the pass knew none of `stations`.
fn bulletins_of(stored: Bulletins, stations: &[&'static Station]) -> Option<Reponse<'static>> {
    let days = stored.dates.len();
    let mut by_slug: HashMap<String, Vec<Jour>> = stored
        .stations
        .into_iter()
        .map(|station| (station.slug, station.jours))
        .collect();
    let mut known = 0_usize;
    let stations = stations
        .iter()
        .map(|station| Bulletin {
            station,
            jours: by_slug.remove(&station.slug).map_or_else(
                || vec![Jour::default(); days],
                |jours| {
                    known += 1;
                    jours
                },
            ),
        })
        .collect();
    (known > 0).then_some(Reponse {
        dates: stored.dates,
        stations,
    })
}

/// Bulletins of `stations` for a page or a route, read from the bulletins the last pass stored
/// in `files`: one read, and no call to Open-Meteo.
pub(crate) async fn page_bulletins(
    files: &ForecastFiles,
    stations: &[&'static Station],
) -> Result<Reponse<'static>, NoForecast> {
    let text = stored_text(files, BULLETINS_KEY).await?;
    Bulletins::read(&text)
        .and_then(|stored| bulletins_of(stored, stations))
        .ok_or_else(|| NoForecast::Unreadable(BULLETINS_KEY.to_owned()))
}

/// Bulletin of `stations` as an API answer.
async fn bulletin_response(
    files: &ForecastFiles,
    stations: &[&'static Station],
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    page_bulletins(files, stations)
        .await
        .map(|bulletin| cached(CACHE_BULLETINS, Json(bulletin)))
        .map_err(|error| error.status())
}

/// Bulletin de toutes les stations : /api/stations.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api(
    State(upstream): State<Upstream>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations: Vec<&Station> = STATIONS.iter().collect();
    bulletin_response(&upstream.forecasts, &stations).await
}

/// Bulletin of the stations of one country: /api/stations/{code}. A country without a station
/// answers 404, before anything is read.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api_country(
    State(upstream): State<Upstream>,
    Path(code): Path<String>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations = stations_in_country(&code);
    if stations.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    bulletin_response(&upstream.forecasts, &stations).await
}

/// The forecast the last pass stored for `station` in `files`, with its text.
async fn stored_weather(
    files: &ForecastFiles,
    station: &Station,
) -> Result<(String, StationWeather), NoForecast> {
    let key = station_key(&station.slug);
    let text = stored_text(files, &key).await?;
    match StationWeather::read(&text) {
        Some(weather) => Ok((text, weather)),
        None => Err(NoForecast::Unreadable(key)),
    }
}

/// The JSON text of a stored forecast, sent as it is.
type WeatherJson = ([(header::HeaderName, &'static str); 1], String);

/// Météo détaillée d'une station, pour sa fiche : /api/forecast/{slug}. The answer is the
/// object the last pass stored for the station, sent as it is once it was read as a forecast of
/// the version of today.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn meteo(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<WeatherJson>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let (text, _) = stored_weather(&upstream.forecasts, station)
        .await
        .map_err(|error| error.status())?;
    Ok(cached(
        CACHE_FORECAST,
        ([(header::CONTENT_TYPE, "application/json")], text),
    ))
}

/// Detailed bulletin of `station` over its own days, for its page, read from the forecast the
/// last pass stored in `files`: one read, and no call to Open-Meteo. The bulletin is dated by
/// the fetch of its forecast, which the pass stored with it: the page shows the time of the
/// fetch, whatever the time it is served at.
pub(crate) async fn page_station_bulletin(
    files: &ForecastFiles,
    station: &'static Station,
) -> Result<StationBulletin, NoForecast> {
    let (_, weather) = stored_weather(files, station).await?;
    StationBulletin::new(&weather.levels, weather.fetched_at).map_err(|error| {
        journal(&format!("forecast of {}: {error:#}", station.slug));
        NoForecast::Unreadable(station_key(&station.slug))
    })
}

/// The conditions at a station when Open-Meteo answered, for the "now" card of its page. A
/// measure it did not give is `None`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Conditions {
    pub(crate) temperature: Option<f64>,
    /// WMO weather code of today, the first day of the forecast: the query asks no code of the
    /// moment since issue #120, and the page says it is the sky of the day.
    pub(crate) day_code: Option<u64>,
    pub(crate) gusts_kmh: Option<f64>,
    /// Altitude above sea level of the 0 °C level in the hour of the conditions.
    pub(crate) freezing_level_m: Option<f64>,
}

/// One day of a station page: the day of the bulletins and the measures only this page asks for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct StationDay {
    pub(crate) jour: Jour,
    /// Strongest gust of the day.
    pub(crate) gusts_kmh: Option<f64>,
    /// Altitude above sea level of the 0 °C level at noon.
    pub(crate) freezing_level_m: Option<f64>,
}

impl StationDay {
    /// Whether the gusts of the day go above [`STRONG_GUST_KMH`]. A day without a gust figure is
    /// not marked.
    pub(crate) fn strong_wind(&self) -> bool {
        self.gusts_kmh.is_some_and(|gusts| gusts > STRONG_GUST_KMH)
    }
}

/// New snow over the first days of a forecast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct WeekSnow {
    /// Sum of the daily snowfall figures.
    pub(crate) total_cm: f64,
    /// Number of days that gave a figure: the total is over these days.
    pub(crate) days: usize,
    /// Position of the day with the most snow and its snowfall, the first of two equal days.
    /// `None` when no day has any.
    pub(crate) peak: Option<(usize, f64)>,
}

/// The forecast at the bottom of the pistes, next to the one at their top.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LowerBulletin {
    /// The altitude of the bottom of the pistes, in metres.
    pub(crate) altitude_m: u32,
    /// One entry per date of the bulletin. A date the forecast of the bottom lacks holds no
    /// measure.
    pub(crate) days: Vec<StationDay>,
    pub(crate) current: Option<Conditions>,
}

/// When a forecast was fetched, and what to write that time with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FetchTime {
    /// When the answer of Open-Meteo was received.
    pub(crate) at: Timestamp,
    /// Offset of the time zone of the station from UTC when it was, in seconds: the
    /// `utc_offset_seconds` of the answer.
    pub(crate) utc_offset_seconds: i32,
}

/// The detailed bulletin of one station over its own days. There is at least one day, and one
/// entry of `days` per date.
///
/// `days` and `current` are the forecast at `altitude_m`: the top of the pistes when `lower`
/// holds the bottom, the reference altitude of the station otherwise. What the page says of the
/// week as a whole, the new snow and the strong wind, is read from them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StationBulletin {
    pub(crate) dates: Vec<String>,
    pub(crate) days: Vec<StationDay>,
    pub(crate) current: Option<Conditions>,
    /// The altitude of `days` and `current`, in metres.
    pub(crate) altitude_m: u32,
    /// The forecast at the bottom of the pistes, when the station was asked at two altitudes.
    pub(crate) lower: Option<LowerBulletin>,
    /// When the forecast was fetched, in the time zone of the station. `None` when the time of
    /// the fetch or the offset of the zone is not known: the page then names its source without
    /// a date, and never writes a time in a zone it had to guess.
    pub(crate) fetched: Option<FetchTime>,
}

/// The conditions of `forecast` at the time of the answer, if it holds them. The temperature
/// and the gusts are those of the moment. The sky is the daily code of today, the first day of
/// the answer: the day of the pass at the station, as the figures of the day of the page. The
/// 0 °C level is the hourly value of the hour of `current.time`, `09:00` for `09:15`: a forecast
/// stored before issue #120 holds no such time, and has none until the next pass.
fn conditions(forecast: &Forecast) -> Option<Conditions> {
    forecast.current.as_ref().map(|current| Conditions {
        temperature: current.temperature_2m,
        day_code: value_at(&forecast.daily.weather_code, 0),
        gusts_kmh: current.wind_gusts_10m,
        freezing_level_m: current
            .time
            .as_deref()
            .and_then(|time| freezing_level_in_hour_of(&forecast.hourly, time)),
    })
}

/// The day `date` of `forecast`, found by its date. A day the forecast lacks holds no measure.
fn station_day(forecast: &Forecast, date: &str) -> StationDay {
    let Some(position) = forecast.daily.time.iter().position(|day| day == date) else {
        return StationDay::default();
    };
    StationDay {
        jour: forecast.day(date, position),
        gusts_kmh: value_at(&forecast.daily.wind_gusts_10m_max, position),
        freezing_level_m: freezing_level_at_noon(&forecast.hourly, date),
    }
}

impl StationBulletin {
    /// The bulletin read from `levels`, the forecasts of one station received at `fetched_at`:
    /// its top and its bottom, or its reference altitude alone. The two ends are one point, so
    /// one time zone: the offset is read from the forecast the bulletin is read from. An error
    /// when there is no forecast or no day.
    fn new(levels: &[LevelForecast], fetched_at: Option<Timestamp>) -> Result<Self> {
        let main = levels
            .iter()
            .find(|forecast| forecast.level != Level::Bottom)
            .context("no forecast for the station")?;
        let lower = levels
            .iter()
            .find(|forecast| forecast.level == Level::Bottom)
            .map(|forecast| (&forecast.meteo, forecast.altitude));
        let fetched =
            fetched_at
                .zip(main.meteo.utc_offset_seconds)
                .map(|(at, utc_offset_seconds)| FetchTime {
                    at,
                    utc_offset_seconds,
                });
        Ok(Self {
            fetched,
            ..Self::from_forecasts(&main.meteo, main.altitude, lower)?
        })
    }

    /// The bulletin read from `forecast`, asked for `altitude_m`, over [`STATION_FORECAST_DAYS`]
    /// days at most, with the forecast of the bottom of the pistes and its altitude as `lower`
    /// when there is one. The days are those of `forecast`: the forecast of the bottom is read
    /// date by date. The bulletin is not dated: [`StationBulletin::new`] says when it was
    /// fetched. An error when `forecast` holds no day.
    fn from_forecasts(
        forecast: &Forecast,
        altitude_m: u32,
        lower: Option<(&Forecast, u32)>,
    ) -> Result<Self> {
        let dates: Vec<String> = forecast
            .daily
            .time
            .iter()
            .take(STATION_FORECAST_DAYS)
            .cloned()
            .collect();
        anyhow::ensure!(!dates.is_empty(), "no day in the forecast of the station");
        let days_of = |forecast: &Forecast| -> Vec<StationDay> {
            dates
                .iter()
                .map(|date| station_day(forecast, date))
                .collect()
        };
        let days = days_of(forecast);
        let lower = lower.map(|(bottom, altitude_m)| LowerBulletin {
            altitude_m,
            days: days_of(bottom),
            current: conditions(bottom),
        });
        Ok(Self {
            current: conditions(forecast),
            dates,
            days,
            altitude_m,
            lower,
            fetched: None,
        })
    }

    /// New snow over the first [`FORECAST_DAYS`] days. `None` when none of them has a snowfall
    /// figure: nothing is said then, rather than a zero.
    pub(crate) fn week_snow(&self) -> Option<WeekSnow> {
        let falls: Vec<(usize, f64)> = self
            .days
            .iter()
            .take(FORECAST_DAYS)
            .enumerate()
            .filter_map(|(position, day)| Some((position, day.jour.fraiche_cm?)))
            .collect();
        if falls.is_empty() {
            return None;
        }
        let peak = falls
            .iter()
            .copied()
            .filter(|(_, fall)| *fall > 0.0)
            .reduce(|best, day| if day.1 > best.1 { day } else { best });
        Some(WeekSnow {
            total_cm: falls.iter().map(|(_, fall)| fall).sum(),
            days: falls.len(),
            peak,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Bulletin, ForecastFiles, Jour, NoForecast, bulletins_of, page_bulletins};
    use crate::forecast::tests_support::{stored_bulletins, three_stations};
    use axum::http::StatusCode;
    use std::collections::HashMap;
    use std::sync::Arc;
    use ubac_core::stations::station_par_slug;
    use ubac_forecast::BULLETINS_KEY;

    #[test]
    fn bulletin_garde_la_forme_json_de_l_api() {
        let bulletin = Bulletin {
            station: station_par_slug("gourette").expect("station du fichier"),
            jours: Vec::new(),
        };

        let json = serde_json::to_string(&bulletin).expect("should serialize a bulletin");

        assert_eq!(
            json,
            r#"{"slug":"gourette","nom":"Gourette","pays":"FR","lat":42.958,"lon":-0.333,"alt":1800,"jours":[]}"#
        );
    }

    // The stations of the site and those of the last pass differ after a deployment: a station
    // is found by its slug, and one the pass did not know waits for the next pass with dashes.
    #[test]
    fn stored_bulletins_are_read_by_slug_whatever_the_stations_of_the_pass() {
        let known = three_stations();
        let cauterets = station_par_slug("cauterets").expect("should be a known station");
        let asked = [known[2], cauterets, known[0]];

        let read = bulletins_of(stored_bulletins(), &asked).expect("should read the bulletins");

        assert_eq!(read.dates.len(), 7);
        let slugs: Vec<&str> = read
            .stations
            .iter()
            .map(|bulletin| bulletin.station.slug.as_str())
            .collect();
        assert_eq!(
            slugs,
            ["baqueira-beret", "cauterets", "la-pierre-saint-martin"]
        );
        assert_eq!(read.stations[2].jours[0].vent_kmh, Some(24.6));
        assert_eq!(read.stations[0].jours[2].vent_kmh, Some(15.7));
        assert_eq!(
            read.stations[1].jours,
            vec![Jour::default(); 7],
            "a station the pass did not know has no measure, and every day"
        );
        assert!(
            bulletins_of(stored_bulletins(), &[cauterets]).is_none(),
            "the pass knew none of these stations"
        );
        assert!(bulletins_of(stored_bulletins(), &[]).is_none());
    }

    #[tokio::test]
    async fn bulletins_that_are_not_stored_or_not_read_are_no_forecast() {
        let stations = three_stations();
        let unreadable = ForecastFiles::Memory(Arc::new(HashMap::from([(
            BULLETINS_KEY.to_owned(),
            "<html>".to_owned(),
        )])));

        let nowhere = page_bulletins(&ForecastFiles::Nowhere, &stations).await;
        let unreadable = page_bulletins(&unreadable, &stations).await;

        let nowhere = nowhere.expect_err("should have no forecast");
        let unreadable = unreadable.expect_err("should have no forecast");
        assert!(matches!(nowhere, NoForecast::NotStored(_)));
        assert!(matches!(unreadable, NoForecast::Unreadable(_)));
        assert_eq!(
            nowhere.to_string(),
            "bulletins.json: no forecast stored yet"
        );
        assert_eq!(nowhere.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(unreadable.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn directory_is_read_as_the_pass_wrote_it_and_a_failure_is_a_502() {
        let directory = tempfile::tempdir().expect("should create a directory");
        let files = ForecastFiles::Directory(directory.path().to_path_buf());
        let stored = serde_json::to_string(&stored_bulletins()).expect("should serialize them");

        let before = page_bulletins(&files, &three_stations()).await;
        std::fs::write(directory.path().join(BULLETINS_KEY), stored)
            .expect("should write the bulletins");
        let after = page_bulletins(&files, &three_stations()).await;
        // A directory where the file is expected: the read fails, and is not "nothing stored".
        std::fs::remove_file(directory.path().join(BULLETINS_KEY)).expect("should remove it");
        std::fs::create_dir(directory.path().join(BULLETINS_KEY)).expect("should create it");
        let failed = page_bulletins(&files, &three_stations()).await;

        assert!(matches!(before, Err(NoForecast::NotStored(_))));
        assert_eq!(after.expect("should read the bulletins").stations.len(), 3);
        let failed = failed.expect_err("should fail to read");
        assert!(matches!(failed, NoForecast::Files(_)), "{failed}");
        assert_eq!(failed.status(), StatusCode::BAD_GATEWAY);
    }
}

/// What the tests of the pages build their bulletins from.
#[cfg(test)]
pub(crate) mod tests_support {
    use super::{
        Bulletin, ForecastFiles, Jour, Reponse, StationBulletin, StationDay,
        bulletins_of as bulletins_read_from,
    };
    use std::collections::HashMap;
    use std::sync::Arc;
    use ubac_core::stations::{STATIONS, Station, station_par_slug};
    use ubac_core::status::Timestamp;
    use ubac_forecast::open_meteo::parse_forecasts;
    use ubac_forecast::{Altitudes, BULLETINS_KEY, Bulletins, StationWeather, station_key};

    /// The reference altitude of Gourette, the station of the answers recorded for one altitude.
    pub(crate) const GOURETTE_REFERENCE_M: u32 = 1800;

    /// The bottom and the top of the pistes of Gourette in its domain file of the dump of
    /// 2026-12-16: the altitudes of the answer recorded for two locations.
    pub(crate) const GOURETTE_ENDS: Altitudes = Altitudes::BottomAndTop {
        bottom: 1353,
        top: 2455,
    };

    /// 2026-12-17T09:05:00Z: when the forecasts of a test were fetched. 10:05 at Gourette, in
    /// the `utc_offset_seconds` of 3600 of the recorded answers.
    pub(crate) const FETCHED_AT: Timestamp = Timestamp(1_797_498_300_000);

    /// Recorded answer to the query of the bulletins for Gourette alone.
    pub(crate) const ONE_STATION: &str =
        include_str!("../../ubac-forecast/tests/fixtures/open-meteo-one-station-arome.json");

    /// Real answer for Gourette to the station query, recorded on 2026-12-16: a single object
    /// with `current`, 14 days, the gusts and the 0 °C level, without a gap.
    pub(crate) const STATION_DETAIL: &str =
        include_str!("../../ubac-forecast/tests/fixtures/open-meteo-station-detail.json");

    /// Real answer for Gourette to the station query for two locations, the same point at the
    /// bottom (1 353 m) and at the top (2 455 m) of its pistes, recorded on 2026-12-17: a list
    /// of two forecasts, in the order of the request, each with `current` and 14 days.
    pub(crate) const BOTTOM_TOP: &str =
        include_str!("../../ubac-forecast/tests/fixtures/open-meteo-station-bottom-top.json");

    /// The bottom and the top of the pistes of Val Thorens in the catalogue of the dump of
    /// 2026-12-21: the altitudes of [`VAL_THORENS`].
    pub(crate) const VAL_THORENS_ENDS: Altitudes = Altitudes::BottomAndTop {
        bottom: 1727,
        top: 3181,
    };

    /// Real answer for Val Thorens to the station query for two locations, the bottom (1 727 m)
    /// and the top (3 181 m) of its pistes, recorded on 2026-12-23 at 11:16 UTC: the snow on the
    /// ground jumps where the model `best_match` picks changes, without any snowfall (issue
    /// #122).
    pub(crate) const VAL_THORENS: &str =
        include_str!("../../ubac-forecast/tests/fixtures/open-meteo-station-val-thorens.json");

    /// La Pierre Saint-Martin, Gourette and Baqueira Beret: the stations of the recorded answers,
    /// in the order of the request.
    pub(crate) fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
    }

    /// What a pass stores for the three stations, from the answer recorded on 2026-12-15.
    pub(crate) fn stored_bulletins() -> Bulletins {
        let text =
            include_str!("../../ubac-forecast/tests/fixtures/open-meteo-three-stations.json");
        let forecasts = parse_forecasts(text, 3).expect("should read the answer");
        Bulletins::new(&three_stations(), &forecasts, FETCHED_AT)
            .expect("should build the bulletins")
    }

    /// The bulletins of the three stations, from the answer recorded on 2026-12-15.
    pub(crate) fn three_bulletins() -> Reponse<'static> {
        bulletins_read_from(stored_bulletins(), &three_stations())
            .expect("should read the bulletins")
    }

    /// What a pass stores when Open-Meteo answers the forecast of [`ONE_STATION`] for every
    /// station of the site: the bulletins of them all.
    pub(crate) fn bulletins_of_every_station() -> Bulletins {
        let forecast = parse_forecasts(ONE_STATION, 1).expect("should read the answer");
        let stations: Vec<&Station> = STATIONS.iter().collect();
        let forecasts = vec![forecast[0].clone(); stations.len()];
        Bulletins::new(&stations, &forecasts, FETCHED_AT).expect("should build the bulletins")
    }

    /// What a pass stores for Gourette from `answer`, a recorded answer to the station query
    /// asked at `altitudes`.
    pub(crate) fn stored_gourette(answer: &str, altitudes: Altitudes) -> StationWeather {
        let forecasts =
            parse_forecasts(answer, altitudes.levels().len()).expect("should read the answer");
        let gourette = station_par_slug("gourette").expect("should be a known station");
        StationWeather::at(gourette, altitudes, forecasts, FETCHED_AT)
    }

    /// The forecasts a pass stored: the bulletins of every station, and for Gourette the
    /// detailed forecast `weather`.
    pub(crate) fn files_with(weather: &StationWeather) -> ForecastFiles {
        ForecastFiles::Memory(Arc::new(HashMap::from([
            (
                BULLETINS_KEY.to_owned(),
                json(&bulletins_of_every_station()),
            ),
            (station_key("gourette"), json(weather)),
        ])))
    }

    /// The forecasts of a pass, with Gourette asked at both ends of its pistes.
    pub(crate) fn stored_files() -> ForecastFiles {
        files_with(&stored_gourette(BOTTOM_TOP, GOURETTE_ENDS))
    }

    /// The JSON text of a stored value.
    pub(crate) fn json<T: serde::Serialize>(value: &T) -> String {
        serde_json::to_string(value).expect("should serialize the stored value")
    }

    /// The detailed bulletin read from `text`, the recorded answer for one station at its
    /// reference altitude.
    fn station_bulletin(text: &str) -> StationBulletin {
        let forecasts = parse_forecasts(text, 1).expect("should read the answer");
        StationBulletin::from_forecasts(&forecasts[0], GOURETTE_REFERENCE_M, None)
            .expect("should build the bulletin")
    }

    /// The bulletin of Gourette from the answer to the station query recorded on 2026-12-17 for
    /// two locations, the bottom (1 353 m) and the top (2 455 m) of its pistes, in that order.
    pub(crate) fn gourette_bottom_top_bulletin() -> StationBulletin {
        let text =
            include_str!("../../ubac-forecast/tests/fixtures/open-meteo-station-bottom-top.json");
        let forecasts = parse_forecasts(text, 2).expect("should read the answer");
        StationBulletin::from_forecasts(&forecasts[1], 2455, Some((&forecasts[0], 1353)))
            .expect("should build the bulletin")
    }

    /// The bulletin of Val Thorens from [`VAL_THORENS`], the top with the bottom beside it.
    pub(crate) fn val_thorens_bulletin() -> StationBulletin {
        let forecasts = parse_forecasts(VAL_THORENS, 2).expect("should read the answer");
        StationBulletin::from_forecasts(&forecasts[1], 3181, Some((&forecasts[0], 1727)))
            .expect("should build the bulletin")
    }

    /// The bulletin of Gourette from the answer recorded with the AROME model and the query of
    /// the bulletins: no snow depth, no value past the range of the model, and none of the
    /// measures only the station query asks for.
    pub(crate) fn gourette_bulletin() -> StationBulletin {
        station_bulletin(include_str!(
            "../../ubac-forecast/tests/fixtures/open-meteo-one-station-arome.json"
        ))
    }

    /// The bulletin of Gourette from the answer to the station query recorded on 2026-12-16:
    /// 14 days and every measure.
    pub(crate) fn gourette_detailed_bulletin() -> StationBulletin {
        station_bulletin(include_str!(
            "../../ubac-forecast/tests/fixtures/open-meteo-station-detail.json"
        ))
    }

    /// A bulletin of one station at its reference altitude over `days`, from 2026-12-15, without
    /// current conditions. Each day comes with its gusts and its 0 °C level.
    pub(crate) fn station_days(days: Vec<(Jour, Option<f64>, Option<f64>)>) -> StationBulletin {
        StationBulletin {
            dates: (15..15 + days.len())
                .map(|day| format!("2026-12-{day}"))
                .collect(),
            days: days
                .into_iter()
                .map(|(jour, gusts_kmh, freezing_level_m)| StationDay {
                    jour,
                    gusts_kmh,
                    freezing_level_m,
                })
                .collect(),
            current: None,
            altitude_m: GOURETTE_REFERENCE_M,
            lower: None,
            fetched: None,
        }
    }

    /// A day with this snow on the ground, snowfall and weather code, between -3.6 and 3.2 °C
    /// with a wind of 24.6 km/h.
    pub(crate) fn day(ground: Option<f64>, fresh: Option<f64>, code: Option<u64>) -> Jour {
        Jour {
            neige_cm: ground,
            fraiche_cm: fresh,
            vent_kmh: Some(24.6),
            temp_min: Some(-3.6),
            temp_max: Some(3.2),
            code,
        }
    }

    /// Bulletins over `dates` where each of `stations` has the same forecast every day: its own
    /// entry of `days`.
    pub(crate) fn bulletins_of(
        stations: &[&'static Station],
        dates: &[&str],
        days: &[Jour],
    ) -> Reponse<'static> {
        assert_eq!(stations.len(), days.len(), "one forecast per station");
        Reponse {
            dates: dates.iter().map(|date| (*date).to_owned()).collect(),
            stations: stations
                .iter()
                .zip(days)
                .map(|(station, day)| Bulletin {
                    station,
                    jours: vec![day.clone(); dates.len()],
                })
                .collect(),
        }
    }
}

/// Offline tests of what a station page reads from a forecast, on answers recorded with the
/// URL of `forecast_url`. The reading of Open-Meteo itself is tested in `ubac-forecast`.
#[cfg(test)]
mod forecast_tests {
    use super::tests_support::{
        BOTTOM_TOP, FETCHED_AT, GOURETTE_ENDS, GOURETTE_REFERENCE_M,
        ONE_STATION as ONE_STATION_AROME, STATION_DETAIL, stored_gourette,
    };
    use super::{FetchTime, STATION_FORECAST_DAYS, STRONG_GUST_KMH, StationBulletin, WeekSnow};
    use serde_json::{Value, json};
    use ubac_core::stations::{FIRST_STATIONS, station_par_slug};
    use ubac_forecast::open_meteo::{Forecast, parse_forecasts};
    use ubac_forecast::{Altitudes, Level, LevelForecast};

    /// `forecast` as the forecast of a station at the reference altitude of Gourette.
    fn at_reference(forecast: Forecast) -> Vec<LevelForecast> {
        vec![LevelForecast {
            level: Level::Reference,
            altitude: GOURETTE_REFERENCE_M,
            meteo: forecast,
        }]
    }

    /// The only forecast of a recorded answer for one location.
    fn only_forecast(answer: &str) -> Forecast {
        parse_forecasts(answer, 1)
            .expect("should read the answer")
            .into_iter()
            .next()
            .expect("should hold a forecast")
    }

    /// The recorded answer to the station query, as JSON a test can edit.
    fn station_detail() -> Value {
        serde_json::from_str(STATION_DETAIL).expect("should parse the fixture")
    }

    /// The bulletin of a station read from `answer`.
    fn station_bulletin(answer: &Value) -> StationBulletin {
        StationBulletin::new(&at_reference(only_forecast(&answer.to_string())), None)
            .expect("should build the bulletin")
    }

    #[test]
    fn recorded_station_answer_gives_fourteen_days_with_every_measure() {
        let bulletin = station_bulletin(&station_detail());

        assert_eq!(bulletin.dates.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.days.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.dates[0], "2026-12-16");
        assert_eq!(bulletin.dates[13], "2026-12-29");
        let current = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(current.temperature, Some(4.8));
        assert_eq!(current.day_code, Some(3), "the code of the first day");
        assert_eq!(current.gusts_kmh, Some(58.7));
        assert_eq!(
            current.freezing_level_m,
            Some(2790.0),
            "the 17:00 value, for 17:30"
        );
        let today = &bulletin.days[0];
        assert_eq!(today.jour.neige_cm, Some(0.21 * 100.0));
        assert_eq!(today.jour.vent_kmh, Some(31.8));
        assert_eq!(today.gusts_kmh, Some(67.6));
        assert_eq!(today.freezing_level_m, Some(3080.0), "the 12:00 value");
        let last = &bulletin.days[13];
        assert_eq!(last.jour.temp_max, Some(6.9));
        assert_eq!(last.gusts_kmh, Some(27.4));
        assert_eq!(last.freezing_level_m, Some(2760.0));
        assert!(
            bulletin
                .days
                .iter()
                .all(|day| day.gusts_kmh.is_some() && day.freezing_level_m.is_some()),
            "the recorded answer has no gap"
        );
    }

    #[test]
    fn null_or_absent_new_measures_are_missing_values_and_the_rest_stays() {
        let mut answer = station_detail();
        answer["daily"]["wind_gusts_10m_max"][1] = Value::Null;
        answer["current"]["temperature_2m"] = Value::Null;
        answer["current"]
            .as_object_mut()
            .expect("should be an object")
            .remove("wind_gusts_10m");
        answer["hourly"]
            .as_object_mut()
            .expect("should be an object")
            .remove("freezing_level_height");

        let bulletin = station_bulletin(&answer);

        assert_eq!(bulletin.days[0].gusts_kmh, Some(67.6));
        assert_eq!(bulletin.days[1].gusts_kmh, None, "null daily value");
        assert!(!bulletin.days[1].strong_wind(), "no figure, no mark");
        assert!(
            bulletin
                .days
                .iter()
                .all(|day| day.freezing_level_m.is_none()),
            "an absent series is missing on every day"
        );
        let current = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(current.temperature, None, "null current value");
        assert_eq!(current.gusts_kmh, None, "absent current value");
        assert_eq!(current.freezing_level_m, None, "absent hourly series");
        assert_eq!(current.day_code, Some(3));
        assert_eq!(bulletin.days[1].jour.fraiche_cm, Some(1.75));
        assert_eq!(bulletin.days[1].jour.neige_cm, Some(0.22 * 100.0));
    }

    // Issue #120: the 0 °C level of the "now" card is the hourly value of the hour of
    // `current.time`, 17:00 for the 17:30 of the recorded answer, and the sky the daily code of
    // its first day. Either is missing when the answer does not give it, and the rest stays.
    #[test]
    fn freezing_level_and_sky_of_the_now_card_are_missing_without_their_value() {
        let at_17 = 17;
        let mut null_hour = station_detail();
        null_hour["hourly"]["freezing_level_height"][at_17] = Value::Null;
        null_hour["daily"]["weather_code"][0] = Value::Null;
        let mut without_time = station_detail();
        without_time["current"]
            .as_object_mut()
            .expect("should be an object")
            .remove("time");
        let mut other_hour = station_detail();
        other_hour["current"]["time"] = json!("2027-01-01T17:30");

        let null_hour = station_bulletin(&null_hour);
        let without_time = station_bulletin(&without_time);
        let other_hour = station_bulletin(&other_hour);

        assert_eq!(
            station_detail()["hourly"]["time"][at_17],
            "2026-12-16T17:00"
        );
        let now = null_hour
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(now.freezing_level_m, None, "a null value at 17:00");
        assert_eq!(now.day_code, None, "a null code on the first day");
        assert_eq!(now.temperature, Some(4.8));
        assert_eq!(
            null_hour.days[0].freezing_level_m,
            Some(3080.0),
            "the day keeps its noon value"
        );
        let now = without_time
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(now.freezing_level_m, None, "no time, no hour");
        assert_eq!(now.day_code, Some(3));
        assert_eq!(now.gusts_kmh, Some(58.7));
        let now = other_hour
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(now.freezing_level_m, None, "an hour the series lacks");
    }

    #[test]
    fn answer_without_current_conditions_or_new_series_is_still_a_bulletin() {
        let mut without_current = station_detail();
        without_current
            .as_object_mut()
            .expect("should be an object")
            .remove("current");
        let mut null_current = station_detail();
        null_current["current"] = Value::Null;
        let arome: Value = serde_json::from_str(ONE_STATION_AROME).expect("should be JSON");

        assert_eq!(station_bulletin(&without_current).current, None);
        assert_eq!(station_bulletin(&null_current).current, None);
        let old = station_bulletin(&arome);
        assert_eq!(old.current, None);
        assert_eq!(old.days.len(), 7);
        assert!(
            old.days
                .iter()
                .all(|day| day.gusts_kmh.is_none() && day.freezing_level_m.is_none())
        );
        assert_eq!(old.days[0].jour.temp_max, Some(5.7));
    }

    #[test]
    fn forecast_without_a_day_is_no_station_bulletin() {
        let forecast: Forecast =
            serde_json::from_value(json!({"hourly": {"time": []}, "daily": {"time": []}}))
                .expect("should read the forecast");

        assert!(StationBulletin::new(&at_reference(forecast), None).is_err());
        assert!(
            StationBulletin::new(&[], None).is_err(),
            "no forecast at all"
        );
    }

    #[test]
    fn week_snow_sums_the_first_seven_days_and_names_the_peak() {
        let bulletin = station_bulletin(&station_detail());

        let snow = bulletin.week_snow().expect("should hold snowfall figures");

        assert_eq!(snow.days, 7);
        assert!(
            (snow.total_cm - 132.09).abs() < 1e-9,
            "0 + 1.75 + 3.11 + 1.05 + 35.67 + 47.46 + 43.05, without day 8: {}",
            snow.total_cm
        );
        assert_eq!(snow.peak, Some((5, 47.46)));
        assert_eq!(bulletin.dates[5], "2026-12-21");
    }

    #[test]
    fn week_snow_skips_missing_days_and_has_no_peak_without_snow() {
        let mut gaps = station_detail();
        gaps["daily"]["snowfall_sum"][5] = Value::Null;
        gaps["daily"]["snowfall_sum"][4] = json!(43.05);
        let mut dry = station_detail();
        dry["daily"]["snowfall_sum"] = json!([0.0, 0.0, null, 0.0, 0.0, 0.0, 0.0, 12.0]);
        let mut unknown = station_detail();
        unknown["daily"]
            .as_object_mut()
            .expect("should be an object")
            .remove("snowfall_sum");

        let gaps = station_bulletin(&gaps)
            .week_snow()
            .expect("should hold figures");

        assert_eq!(gaps.days, 6, "the missing day is not counted");
        assert_eq!(gaps.peak, Some((4, 43.05)), "the first of two equal days");
        assert_eq!(
            station_bulletin(&dry).week_snow(),
            Some(WeekSnow {
                total_cm: 0.0,
                days: 6,
                peak: None
            }),
            "the snow of day 8 is not in the week"
        );
        assert_eq!(station_bulletin(&unknown).week_snow(), None);
    }

    #[test]
    fn strong_wind_starts_above_the_threshold() {
        let mut answer = station_detail();
        answer["daily"]["wind_gusts_10m_max"] = json!([60.0, 60.1, 59.9, null]);

        let bulletin = station_bulletin(&answer);

        assert_eq!(STRONG_GUST_KMH, 60.0);
        let marked: Vec<bool> = bulletin.days[..5]
            .iter()
            .map(|day| day.strong_wind())
            .collect();
        assert_eq!(marked, [false, true, false, false, false]);
    }

    /// The recorded answer for two locations as the forecasts of the two ends of Gourette.
    fn bottom_top_levels() -> Vec<LevelForecast> {
        stored_gourette(BOTTOM_TOP, GOURETTE_ENDS).levels
    }

    // The stations that keep one altitude are named in the summary of the change: on the figures
    // of the dump of 2026-12-16, none of the stations written by hand. Each holds the figures of
    // its station of the catalogue, as every station of the catalogue holds its own: the pass
    // reads no domain file (issue #101).
    #[test]
    fn every_station_written_by_hand_is_asked_at_both_ends_of_its_pistes() {
        let single: Vec<&str> = FIRST_STATIONS
            .iter()
            .filter_map(|first| station_par_slug(&first.slug))
            .filter(|station| matches!(Altitudes::for_station(station), Altitudes::Reference(_)))
            .map(|station| station.slug.as_str())
            .collect();

        assert_eq!(single, Vec::<&str>::new());
        let gourette = station_par_slug("gourette").expect("should be a known station");
        assert_eq!(Altitudes::for_station(gourette), GOURETTE_ENDS);
    }

    #[test]
    fn recorded_answer_for_two_locations_gives_the_top_with_the_bottom_beside_it() {
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");

        assert_eq!(
            bulletin.altitude_m, 2455,
            "the top is what the bulletin reads first"
        );
        assert_eq!(bulletin.dates.len(), STATION_FORECAST_DAYS);
        assert_eq!(bulletin.dates[0], "2026-12-17");
        let top_now = bulletin
            .current
            .as_ref()
            .expect("should hold the conditions");
        assert_eq!(top_now.temperature, Some(-3.5));
        assert_eq!(top_now.day_code, Some(71));
        assert_eq!(top_now.gusts_kmh, Some(4.0));
        assert_eq!(top_now.freezing_level_m, Some(2000.0), "the 09:00 value");
        let top = &bulletin.days[0];
        assert_eq!(top.jour.neige_cm, Some(18.0));
        assert_eq!(top.jour.fraiche_cm, Some(0.12));
        assert_eq!(top.jour.vent_kmh, Some(20.6));
        assert_eq!(top.jour.temp_min, Some(-6.7));
        assert_eq!(top.jour.temp_max, Some(-0.9));
        assert_eq!(top.jour.code, Some(71));
        assert_eq!(top.gusts_kmh, Some(48.2));
        assert_eq!(top.freezing_level_m, Some(2010.0));
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        assert_eq!(lower.altitude_m, 1353);
        assert_eq!(lower.days.len(), STATION_FORECAST_DAYS, "one day per date");
        let bottom_now = lower.current.as_ref().expect("should hold the conditions");
        assert_eq!(bottom_now.temperature, Some(4.2));
        assert_eq!(bottom_now.day_code, Some(3));
        assert_eq!(bottom_now.gusts_kmh, Some(3.2));
        assert_eq!(bottom_now.freezing_level_m, Some(2070.0), "the 09:00 value");
        let bottom = &lower.days[0];
        assert_eq!(bottom.jour.neige_cm, Some(1.0));
        assert_eq!(bottom.jour.fraiche_cm, Some(0.0));
        assert_eq!(bottom.jour.vent_kmh, Some(5.8));
        assert_eq!(bottom.jour.temp_min, Some(0.9));
        assert_eq!(bottom.jour.temp_max, Some(8.0));
        assert_eq!(bottom.jour.code, Some(3));
        assert_eq!(bottom.gusts_kmh, Some(49.3));
        assert_eq!(bottom.freezing_level_m, Some(1920.0));
    }

    // The 0 °C level is the one measure that stops differing between the two ends of the
    // recorded answer: from the eighth day on, the two locations hold the same value at noon.
    #[test]
    fn freezing_level_of_the_two_ends_differs_over_the_first_week_only() {
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        let same: Vec<bool> = bulletin
            .days
            .iter()
            .zip(&lower.days)
            .map(|(top, bottom)| top.freezing_level_m == bottom.freezing_level_m)
            .collect();
        assert_eq!(same[..7], [false; 7]);
        assert_eq!(same[8..], [true; 6]);
    }

    #[test]
    fn week_snow_and_strong_wind_of_two_altitudes_are_those_of_the_top() {
        let bulletin = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");

        let snow = bulletin.week_snow().expect("should hold snowfall figures");

        assert!(
            (snow.total_cm - 146.84).abs() < 1e-9,
            "0.12 + 7.42 + 5.53 + 36.68 + 46.34 + 42.07 + 8.68 at the top, where the bottom \
             holds 38.66: {}",
            snow.total_cm
        );
        assert_eq!(snow.peak, Some((4, 46.34)));
        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        // Gusts of 71.6 km/h at the top and 55.8 at the bottom on the second day, of 48.2 and
        // 49.3 on the first.
        assert!(bulletin.days[1].strong_wind());
        assert!(!lower.days[1].strong_wind());
        assert!(!bulletin.days[0].strong_wind());
    }

    #[test]
    fn day_the_bottom_lacks_holds_no_measure_and_the_top_keeps_its_own() {
        let mut answer: Value = serde_json::from_str(BOTTOM_TOP).expect("should parse the fixture");
        // The bottom starts a day later: its days no longer sit at the positions of the top.
        for series in [
            "time",
            "weather_code",
            "snowfall_sum",
            "wind_speed_10m_max",
            "wind_gusts_10m_max",
            "temperature_2m_min",
            "temperature_2m_max",
        ] {
            answer[0]["daily"][series]
                .as_array_mut()
                .expect("should be a series")
                .remove(0);
        }
        answer[0]["current"] = Value::Null;
        let forecasts = parse_forecasts(&answer.to_string(), 2).expect("should read the answer");

        let bulletin =
            StationBulletin::from_forecasts(&forecasts[1], 2455, Some((&forecasts[0], 1353)))
                .expect("should build the bulletin");

        let lower = bulletin.lower.as_ref().expect("should hold the bottom");
        assert_eq!(bulletin.dates[0], "2026-12-17");
        assert_eq!(lower.days.len(), bulletin.days.len());
        assert_eq!(lower.days[0], super::StationDay::default(), "no such day");
        assert_eq!(lower.days[1].jour.temp_max, Some(6.4), "read by its date");
        assert_eq!(lower.days[1].gusts_kmh, Some(55.8));
        assert_eq!(lower.current, None);
        assert_eq!(bulletin.days[0].jour.temp_max, Some(-0.9));
        assert!(bulletin.current.is_some());
    }

    // Issue #64. The answer recorded on 2026-12-17 for the two ends of Gourette holds
    // `"utc_offset_seconds":3600`. The time is 2026-12-17T09:05:00Z, 10:05 at the station.
    #[test]
    fn bulletin_of_a_stored_forecast_keeps_the_time_of_its_fetch_and_the_offset_of_the_station() {
        let stored = stored_gourette(BOTTOM_TOP, GOURETTE_ENDS);

        let bulletin = StationBulletin::new(&stored.levels, stored.fetched_at)
            .expect("should build the bulletin");

        assert_eq!(
            bulletin.fetched,
            Some(FetchTime {
                at: FETCHED_AT,
                utc_offset_seconds: 3600
            })
        );
    }

    // A bulletin is dated only when both the time and the zone are known: the time of the fetch
    // without the offset of the station would have to be written in a guessed zone.
    #[test]
    fn bulletin_without_the_time_of_its_fetch_or_without_its_offset_is_not_dated() {
        let mut without_offset = bottom_top_levels();
        for level in &mut without_offset {
            level.meteo.utc_offset_seconds = None;
        }

        let undated = StationBulletin::new(&bottom_top_levels(), None).expect("should build it");
        let unplaced =
            StationBulletin::new(&without_offset, Some(FETCHED_AT)).expect("should build it");

        assert_eq!(undated.fetched, None);
        assert_eq!(unplaced.fetched, None);
    }
}
