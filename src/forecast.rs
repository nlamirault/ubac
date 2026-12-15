// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The forecasts: the Open-Meteo types, the requests in batches, the bulletins and their routes.
use crate::cache::{CACHE_FORECAST, Cached, cached};
use crate::stations::{STATIONS, Station, station_par_slug, stations_in_country};
use crate::upstream::{CLIENT, Upstream, journal};
use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

/// Prévision d'une station pour un jour. A measure that Open-Meteo did not give is `None`, written
/// `null` in the JSON: the pages show a dash in its place.
#[derive(Debug, PartialEq, Serialize)]
struct Jour {
    /// Neige au sol à midi.
    neige_cm: Option<f64>,
    /// Chute de neige prévue dans la journée.
    fraiche_cm: Option<f64>,
    vent_kmh: Option<f64>,
    temp_min: Option<f64>,
    temp_max: Option<f64>,
    /// Code météo WMO.
    code: Option<u64>,
}

/// Bulletin d'une station : la station et ses prévisions, jour par jour.
#[derive(Debug, Serialize)]
struct Bulletin<'a> {
    /// Écrite à plat : slug, nom, pays, lat, lon et alt sont au même niveau que `jours`. Le slug
    /// sert d'adresse à la fiche, /station/{slug}.
    #[serde(flatten)]
    station: &'a Station,
    jours: Vec<Jour>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Reponse<'a> {
    dates: Vec<String>,
    stations: Vec<Bulletin<'a>>,
}

/// Forecast of one location, as Open-Meteo answers it. Only the fields the site reads are kept.
/// It is also what /api/meteo/{slug} sends to the station page, under `meteo`.
#[derive(Debug, Deserialize, Serialize)]
struct Forecast {
    hourly: Hourly,
    daily: Daily,
}

/// Hourly series of a forecast. A value can be `null` (seen on 2026-12-15 with
/// `models=meteofrance_arome_france`, past the range of the model) and a whole series can be
/// absent: both are read as missing values, never as an error.
#[derive(Debug, Deserialize, Serialize)]
struct Hourly {
    /// Local timestamps, `YYYY-MM-DDTHH:MM`.
    time: Vec<String>,
    /// Snow depth, in metres.
    #[serde(default)]
    snow_depth: Vec<Option<f64>>,
}

/// Daily series of a forecast, with the same tolerance for missing values as [`Hourly`].
#[derive(Debug, Deserialize, Serialize)]
struct Daily {
    /// Local days, `YYYY-MM-DD`.
    time: Vec<String>,
    /// WMO weather codes.
    #[serde(default)]
    weather_code: Vec<Option<u64>>,
    /// Snowfall, in centimetres.
    #[serde(default)]
    snowfall_sum: Vec<Option<f64>>,
    /// Wind speed, in km/h.
    #[serde(default)]
    wind_speed_10m_max: Vec<Option<f64>>,
    /// Temperatures, in °C.
    #[serde(default)]
    temperature_2m_min: Vec<Option<f64>>,
    #[serde(default)]
    temperature_2m_max: Vec<Option<f64>>,
}

/// Value of a series at `position`, if Open-Meteo gave one.
fn value_at<T: Copy>(series: &[Option<T>], position: usize) -> Option<T> {
    series.get(position).copied().flatten()
}

impl Forecast {
    /// Forecast of the day `date` (`YYYY-MM-DD`), which sits at `position` in the daily series.
    fn day(&self, date: &str, position: usize) -> Jour {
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

/// Snow depth in metres at 12:00 local time on `date` (`YYYY-MM-DD`). The entry is found by its
/// timestamp in `hourly.time`, never by its position: a day does not have to hold 24 values.
/// `None` when the day has no 12:00 entry or when the entry holds no number.
fn snow_depth_at_noon(hourly: &Hourly, date: &str) -> Option<f64> {
    let noon = format!("{date}T12:00");
    let position = hourly.time.iter().position(|time| *time == noon)?;
    value_at(&hourly.snow_depth, position)
}

/// Why the body of an Open-Meteo answer could not be used.
#[derive(Debug)]
enum ForecastError {
    /// The body is not the JSON of a forecast, or of a list of forecasts.
    Json(serde_json::Error),
    /// Open-Meteo did not answer with one forecast per requested location.
    LocationCount { expected: usize, received: usize },
}

impl core::fmt::Display for ForecastError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Json(error) => write!(f, "unexpected Open-Meteo answer: {error}"),
            Self::LocationCount { expected, received } => write!(
                f,
                "Open-Meteo answered for {received} locations out of {expected}"
            ),
        }
    }
}

impl core::error::Error for ForecastError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::LocationCount { .. } => None,
        }
    }
}

impl From<serde_json::Error> for ForecastError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Reads the body of an Open-Meteo answer for `expected` locations, in the order of the request.
/// Open-Meteo answers with one object for a single location and with a list of objects for
/// several ("the JSON output changes to a list of structures", open-meteo.com/en/docs): both
/// shapes are read. No network here: the function is tested on recorded answers.
fn parse_forecasts(body: &str, expected: usize) -> Result<Vec<Forecast>, ForecastError> {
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

/// Open-Meteo forecast endpoint. The router keeps it in its state, so a test can point the
/// forecast routes at a local stand-in and never reach Open-Meteo.
pub(crate) const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

/// What every forecast request asks for: the series read into [`Forecast`], over 7 days, each
/// location in its own time zone.
const FORECAST_PARAMETERS: &str = "hourly=snow_depth\
    &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
    &forecast_days=7&timezone=auto";

/// Most locations sent to Open-Meteo in one request. Open-Meteo documents no maximum, but its
/// front server refuses a long URL: on 2026-12-15 a request for 500 locations (a URL of about
/// 7 kB) was answered and one for 1000 (about 14 kB) got `414 Request-URI Too Large`. With
/// coordinates of three decimals a station takes under 30 characters of the URL, so 100 stations
/// stay near 3 kB, well under that.
const MAX_LOCATIONS_PER_REQUEST: usize = 100;

/// URL of the forecast of `stations` at `endpoint`, the only place where the Open-Meteo query is
/// written. Latitudes, longitudes and elevations are comma separated lists in the same order, and
/// Open-Meteo answers in that order.
fn forecast_url(endpoint: &str, stations: &[&Station]) -> String {
    let list = |field: fn(&Station) -> String| {
        stations
            .iter()
            .map(|station| field(station))
            .collect::<Vec<_>>()
            .join(",")
    };
    format!(
        "{endpoint}?latitude={}&longitude={}&elevation={}&{FORECAST_PARAMETERS}",
        list(|station| station.lat.to_string()),
        list(|station| station.lon.to_string()),
        list(|station| station.alt.to_string()),
    )
}

/// Body of the answer to a GET request, when its status is a success.
async fn body(url: String) -> Result<String> {
    Ok(CLIENT
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?)
}

/// Forecasts of `stations`, in their order, asked at `endpoint` in requests of at most `size`
/// locations.
/// `fetch` answers the body of a URL: the network in the handlers, recorded answers in the tests.
/// The requests run one after the other: this needs neither threads nor a runtime, so it works
/// the same on the local server and on the Worker.
async fn forecasts_in_batches<F, Fut>(
    endpoint: &str,
    stations: &[&Station],
    size: usize,
    fetch: F,
) -> Result<Vec<Forecast>>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<String>>,
{
    let mut forecasts = Vec::with_capacity(stations.len());
    for batch in stations.chunks(size.max(1)) {
        let answer = fetch(forecast_url(endpoint, batch)).await?;
        forecasts.extend(parse_forecasts(&answer, batch.len())?);
    }
    Ok(forecasts)
}

/// Forecasts of `stations`, in their order, from the Open-Meteo API at `endpoint`.
async fn fetch_forecasts(endpoint: &str, stations: &[&Station]) -> Result<Vec<Forecast>> {
    forecasts_in_batches(endpoint, stations, MAX_LOCATIONS_PER_REQUEST, body).await
}

/// Jours que toutes les stations ont en commun. Avec `timezone=auto`, Open-Meteo compte les jours
/// de chaque station dans son propre fuseau : au même instant, le premier jour n'est pas le même
/// partout. Rend ces dates et, pour chaque station, la position de la première dans ses jours.
fn jours_communs(meteo: &[Forecast]) -> Result<(Vec<String>, Vec<usize>)> {
    let dates: Vec<String> = meteo
        .first()
        .context("aucune station dans la réponse")?
        .daily
        .time
        .iter()
        .filter(|date| meteo.iter().all(|m| m.daily.time.contains(date)))
        .cloned()
        .collect();
    let premiere = dates.first().context("aucun jour commun aux stations")?;
    let debuts = meteo
        .iter()
        .map(|m| m.daily.time.iter().position(|date| date == premiere))
        .collect::<Option<Vec<_>>>()
        .context("premier jour absent d'une station")?;
    Ok((dates, debuts))
}

/// Bulletins of `stations` from their `forecasts`, given in the same order. A measure that is
/// missing for one station on one day is `None` in its bulletin: the other figures are kept.
fn bulletins<'a>(stations: &[&'a Station], forecasts: &[Forecast]) -> Result<Reponse<'a>> {
    anyhow::ensure!(
        stations.len() == forecasts.len(),
        "{} forecasts for {} stations",
        forecasts.len(),
        stations.len()
    );
    let (dates, debuts) = jours_communs(forecasts)?;
    let stations = stations
        .iter()
        .zip(forecasts)
        .zip(&debuts)
        .map(|((station, forecast), debut)| Bulletin {
            station,
            jours: dates
                .iter()
                .enumerate()
                .map(|(jour, date)| forecast.day(date, debut + jour))
                .collect(),
        })
        .collect();
    Ok(Reponse { dates, stations })
}

/// Prévisions sur 7 jours de `stations`. Deux stations de fuseaux éloignés n'ont que 6 jours en
/// commun pendant une partie de la journée.
async fn previsions<'a>(endpoint: &str, stations: &[&'a Station]) -> Result<Reponse<'a>> {
    bulletins(stations, &fetch_forecasts(endpoint, stations).await?)
}

/// Bulletin of `stations` as an API answer; 502 when Open-Meteo cannot be read.
async fn bulletin_response(
    endpoint: &str,
    stations: &[&'static Station],
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    previsions(endpoint, stations)
        .await
        .map(|bulletin| cached(CACHE_FORECAST, Json(bulletin)))
        .map_err(|e| {
            journal(&format!("erreur : {e:#}"));
            StatusCode::BAD_GATEWAY
        })
}

/// Bulletin de toutes les stations : /api/stations.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api(
    State(upstream): State<Upstream>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations: Vec<&Station> = STATIONS.iter().collect();
    bulletin_response(&upstream.forecast_endpoint, &stations).await
}

/// Bulletin of the stations of one country: /api/stations/{code}. A country page asks for its own
/// stations only. A country without a station answers 404, before any call to Open-Meteo.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn api_country(
    State(upstream): State<Upstream>,
    Path(code): Path<String>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations = stations_in_country(&code);
    if stations.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    bulletin_response(&upstream.forecast_endpoint, &stations).await
}

/// Answer of /api/meteo/{slug}: the station and its forecast.
#[derive(Debug, Serialize)]
pub(crate) struct StationWeather<'a> {
    nom: &'a str,
    pays: &'a str,
    lat: f64,
    lon: f64,
    alt: u32,
    meteo: Forecast,
}

/// Météo détaillée d'une station, pour sa fiche : /api/meteo/{slug}.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn meteo(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<StationWeather<'static>>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let forecast = fetch_forecasts(&upstream.forecast_endpoint, &[station])
        .await
        .and_then(|forecasts| forecasts.into_iter().next().context("no forecast"))
        .map_err(|e| {
            journal(&format!("météo {} : {e:#}", station.nom));
            StatusCode::BAD_GATEWAY
        })?;
    Ok(cached(
        CACHE_FORECAST,
        Json(StationWeather {
            nom: &station.nom,
            pays: &station.pays,
            lat: station.lat,
            lon: station.lon,
            alt: station.alt,
            meteo: forecast,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::{Bulletin, Forecast, jours_communs};
    use crate::stations::station_par_slug;
    use serde_json::json;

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

    /// Réponse d'Open-Meteo pour une station, réduite à ses jours.
    fn jours(dates: &[&str]) -> Forecast {
        serde_json::from_value(json!({"hourly": {"time": []}, "daily": {"time": dates}}))
            .expect("should read the test forecast")
    }

    #[test]
    fn jours_communs_garde_tout_dans_un_meme_fuseau() {
        let meteo = [
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
        ];

        let (dates, debuts) = jours_communs(&meteo).expect("should find the common days");

        assert_eq!(dates, ["2026-12-14", "2026-12-15", "2026-12-16"]);
        assert_eq!(debuts, [0, 0]);
    }

    #[test]
    fn jours_communs_aligne_deux_fuseaux_decales_d_un_jour() {
        // Vers 17 h UTC, Tokyo est déjà au lendemain de Paris.
        let meteo = [
            jours(&["2026-12-14", "2026-12-15", "2026-12-16"]),
            jours(&["2026-12-15", "2026-12-16", "2026-12-17"]),
        ];

        let (dates, debuts) = jours_communs(&meteo).expect("should find the common days");

        assert_eq!(dates, ["2026-12-15", "2026-12-16"]);
        assert_eq!(debuts, [1, 0], "chaque station part de son propre jour");
    }

    #[test]
    fn jours_communs_refuse_une_reponse_sans_jour_commun() {
        assert!(jours_communs(&[]).is_err(), "aucune station");
        assert!(
            jours_communs(&[jours(&["2026-12-14"]), jours(&[])]).is_err(),
            "station sans jour"
        );
        assert!(
            jours_communs(&[jours(&["2026-12-14"]), jours(&["2026-12-16"])]).is_err(),
            "aucun jour commun"
        );
    }
}

/// Offline tests of the Open-Meteo reading, on answers recorded on 2026-12-15 with the URL of
/// `forecast_url`, for La Pierre Saint-Martin, Gourette and Baqueira Beret, in that order.
#[cfg(test)]
mod forecast_tests {
    use super::{
        FORECAST_ENDPOINT, Forecast, ForecastError, Hourly, MAX_LOCATIONS_PER_REQUEST, bulletins,
        forecast_url, forecasts_in_batches, parse_forecasts, snow_depth_at_noon,
    };
    use crate::stations::{Station, lire_stations, station_par_slug};
    use anyhow::Result;
    use serde_json::{Value, json};
    use std::cell::RefCell;

    /// Synthetic answers whose local days have 24, 23 and 25 hours. See its `description`.
    const DST: &str = include_str!("../tests/fixtures/open-meteo-dst.json");
    /// Recorded answer for the three stations: a list of three forecasts, without a gap.
    const THREE_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-three-stations.json");
    /// The answer above, edited by hand for Gourette: on 2026-12-17 `snowfall_sum`, `weather_code`
    /// and the 12:00 `snow_depth` are `null`, and the whole `wind_speed_10m_max` series is absent.
    const THREE_STATIONS_GAPS: &str =
        include_str!("../tests/fixtures/open-meteo-three-stations-gaps.json");
    /// Recorded answer for La Pierre Saint-Martin and Gourette only.
    const TWO_STATIONS: &str = include_str!("../tests/fixtures/open-meteo-two-stations.json");
    /// Recorded answer for Gourette alone, with `&models=meteofrance_arome_france` added: a single
    /// object, not a list, whose series hold real `null` values past the range of the model.
    const ONE_STATION_AROME: &str =
        include_str!("../tests/fixtures/open-meteo-one-station-arome.json");

    /// The three stations of the recorded answers, in the order of the request.
    fn three_stations() -> Vec<&'static Station> {
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
            .iter()
            .map(|slug| station_par_slug(slug).expect("should be a known station"))
            .collect()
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
    fn recorded_answer_gives_one_bulletin_per_station_in_order() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        assert_eq!(answer.dates.len(), 7);
        assert_eq!(answer.dates[0], "2026-12-15");
        let names: Vec<&str> = answer
            .stations
            .iter()
            .map(|b| b.station.nom.as_str())
            .collect();
        assert_eq!(
            names,
            ["La Pierre Saint-Martin", "Gourette", "Baqueira Beret"]
        );
        for bulletin in &answer.stations {
            assert_eq!(bulletin.jours.len(), 7, "{}", bulletin.station.nom);
        }
        let today = &answer.stations[0].jours[0];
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
        assert_eq!(answer.stations[2].jours[2].vent_kmh, Some(15.7));
        let json = serde_json::to_string(&answer).expect("should serialize the answer");
        assert!(!json.contains("null"), "a complete answer holds no null");
    }

    #[test]
    fn a_gap_for_one_station_does_not_fail_the_answer() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS_GAPS, 3).expect("should read the answer");
        let complete = parse_forecasts(THREE_STATIONS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        let expected = bulletins(&stations, &complete).expect("should build the bulletins");
        assert_eq!(answer.dates, expected.dates);
        let gourette = &answer.stations[1].jours;
        assert_eq!(answer.dates[2], "2026-12-17");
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
                answer.stations[other].jours, expected.stations[other].jours,
                "the other stations keep every figure"
            );
        }
    }

    #[test]
    fn a_missing_measure_is_written_as_null() {
        let stations = three_stations();
        let forecasts = parse_forecasts(THREE_STATIONS_GAPS, 3).expect("should read the answer");

        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");

        let json = serde_json::to_value(&answer).expect("should serialize the answer");
        let day = &json["stations"][1]["jours"][2];
        assert_eq!(json["stations"][1]["slug"], "gourette");
        assert_eq!(
            day,
            &json!({
                "neige_cm": null, "fraiche_cm": null, "vent_kmh": null,
                "temp_min": -3.6, "temp_max": 3.2, "code": null
            }),
            "the keys stay, the missing values are null"
        );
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
    fn bulletins_refuse_forecasts_that_do_not_match_the_stations() {
        let stations = three_stations();
        let forecasts = parse_forecasts(TWO_STATIONS, 2).expect("should read the answer");

        assert!(bulletins(&stations, &forecasts).is_err());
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

        let one = forecast_url(FORECAST_ENDPOINT, &[gourette]);
        let three = forecast_url(FORECAST_ENDPOINT, &three_stations());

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

    /// As many made-up stations as asked, each at its own latitude.
    fn many_stations(count: usize) -> Vec<Station> {
        let stations: Vec<Value> = (0..count)
            .map(|n| {
                json!({
                    "slug": format!("s{n}"), "nom": format!("S{n}"), "pays": "FR",
                    "lat": -89.0 + n as f64 / 8.0, "lon": -179.125, "alt": 8848
                })
            })
            .collect();
        lire_stations(&Value::from(stations).to_string()).expect("should read the stations")
    }

    /// Values of a comma separated parameter of a forecast URL.
    fn parameter(url: &str, name: &str) -> Vec<String> {
        let url = reqwest::Url::parse(url).expect("should be a URL");
        let (_, value) = url
            .query_pairs()
            .find(|(key, _)| key == name)
            .expect("should hold the parameter");
        value.split(',').map(str::to_owned).collect()
    }

    #[tokio::test]
    async fn no_request_holds_more_than_the_maximum_of_locations() {
        let owned = many_stations(2 * MAX_LOCATIONS_PER_REQUEST + 50);
        let stations: Vec<&Station> = owned.iter().collect();
        let urls = RefCell::new(Vec::new());
        // Answers a made-up list with one empty forecast per location of the URL.
        let fetch = |url: String| {
            let forecast = json!({"hourly": {"time": []}, "daily": {"time": []}});
            let answer = vec![forecast; parameter(&url, "latitude").len()];
            urls.borrow_mut().push(url);
            async move { Result::<String>::Ok(Value::from(answer).to_string()) }
        };

        let forecasts = forecasts_in_batches(
            FORECAST_ENDPOINT,
            &stations,
            MAX_LOCATIONS_PER_REQUEST,
            fetch,
        )
        .await
        .expect("should read every batch");

        assert_eq!(MAX_LOCATIONS_PER_REQUEST, 100);
        assert_eq!(forecasts.len(), 250);
        let urls = urls.into_inner();
        let latitudes: Vec<Vec<String>> =
            urls.iter().map(|url| parameter(url, "latitude")).collect();
        let sizes: Vec<usize> = latitudes.iter().map(Vec::len).collect();
        assert_eq!(sizes, [100, 100, 50]);
        let expected: Vec<String> = owned.iter().map(|s| s.lat.to_string()).collect();
        assert_eq!(latitudes.concat(), expected, "every station once, in order");
        for url in &urls {
            assert_eq!(
                parameter(url, "longitude").len(),
                parameter(url, "elevation").len()
            );
            assert!(url.len() < 4000, "URL of {} characters", url.len());
        }
    }

    #[tokio::test]
    async fn batches_are_requested_in_turn_and_joined_in_station_order() {
        let known = three_stations();
        // Five stations in batches of three: the three recorded ones, then the first two again.
        let stations = [known[0], known[1], known[2], known[0], known[1]];
        let urls = RefCell::new(Vec::new());
        let fetch = |url: String| {
            let body = if parameter(&url, "latitude").len() == 3 {
                THREE_STATIONS
            } else {
                TWO_STATIONS
            };
            urls.borrow_mut().push(url);
            async move { Result::<String>::Ok(body.to_owned()) }
        };

        let forecasts = forecasts_in_batches(FORECAST_ENDPOINT, &stations, 3, fetch)
            .await
            .expect("should read both batches");

        let urls = urls.into_inner();
        assert_eq!(urls.len(), 2, "one request per batch");
        assert_eq!(
            parameter(&urls[0], "latitude"),
            ["42.978", "42.958", "42.699"]
        );
        assert_eq!(parameter(&urls[1], "latitude"), ["42.978", "42.958"]);
        assert_eq!(parameter(&urls[1], "elevation"), ["1850", "1800"]);
        let winds: Vec<Option<f64>> = forecasts
            .iter()
            .map(|forecast| forecast.daily.wind_speed_10m_max[0])
            .collect();
        assert_eq!(
            winds,
            [Some(24.6), Some(5.0), Some(10.7), Some(24.6), Some(5.0)],
            "the forecasts follow the stations"
        );
        let answer = bulletins(&stations, &forecasts).expect("should build the bulletins");
        assert_eq!(answer.stations.len(), 5);
    }

    #[tokio::test]
    async fn a_failed_batch_fails_the_whole_request() {
        let stations = three_stations();
        let fetch = |url: String| async move {
            if parameter(&url, "latitude").len() == 2 {
                Ok(TWO_STATIONS.to_owned())
            } else {
                Err(anyhow::anyhow!("no network in tests"))
            }
        };

        let forecasts = forecasts_in_batches(FORECAST_ENDPOINT, &stations, 2, fetch).await;

        assert!(
            forecasts.is_err(),
            "a partial list would shift the stations"
        );
    }
}
