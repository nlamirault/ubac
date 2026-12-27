// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The routes through `tower::ServiceExt::oneshot`, without a socket for the router itself. The
//! forecasts are read from what a test stored, as a forecast pass stores them: no route asks
//! Open-Meteo. The routes that call Wikipedia or Carto ask a stand-in on a loopback port, which
//! answers a recorded answer and keeps what each request asked: no test here reaches another
//! host.
use crate::ForecastFiles;
use crate::assets::PREVIEW_IMAGE;
use crate::cache::{
    CACHE_BULLETINS, CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK,
};
use crate::forecast::tests_support::{
    BOTTOM_TOP, FETCHED_AT, GOURETTE_ENDS, ONE_STATION, STATION_DETAIL, VAL_THORENS,
    VAL_THORENS_ENDS, bulletins_of_every_station, files_with, json as stored_json, stored_files,
    stored_gourette,
};
use crate::forecast::{Altitudes, FetchTime, page_station_bulletin};
use crate::pages::tests_support::{icon_names, without_icons};
use crate::router_with;
use crate::security::security_tests::{
    assert_security_headers, assert_security_headers_with_position,
};
use crate::upstream::Upstream;
use axum::Router;
use axum::body::Body;
use axum::extract::RawQuery;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use tower::ServiceExt as _;
use ubac_avalanche::{Level, RATINGS_VERSION, Ratings, RegionRating, Source};
use ubac_core::USER_AGENT;
use ubac_core::stations::{FIRST_STATIONS, STATIONS, station_par_slug, stations_in_country};
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::parse_forecasts;
use ubac_forecast::{BULLETINS_KEY, StationWeather, station_key};

/// What a pass stores when Open-Meteo answers `forecast`, a recorded answer for one location,
/// for every location it is asked: the bulletins of every station, and the detailed forecast of
/// Gourette at both ends of its pistes.
fn files_answering(forecast: &str) -> ForecastFiles {
    let one = parse_forecasts(forecast, 1)
        .expect("should read the answer")
        .remove(0);
    let gourette = station_par_slug("gourette").expect("should be a known station");
    files_with(&StationWeather::at(
        gourette,
        GOURETTE_ENDS,
        [one.clone(), one],
        FETCHED_AT,
    ))
}

/// A store where each object of a pass holds something that is not a forecast, as after a
/// deployment that changes the stored format.
fn unreadable_files() -> ForecastFiles {
    let not_a_forecast = "\"not a forecast\"".to_owned();
    ForecastFiles::Memory(Arc::new(HashMap::from([
        (BULLETINS_KEY.to_owned(), not_a_forecast.clone()),
        (station_key("gourette"), not_a_forecast),
    ])))
}

/// What a stand-in was asked, in the order of the requests.
type Queries = Arc<Mutex<Vec<String>>>;

fn received(queries: &Queries) -> Vec<String> {
    queries.lock().expect("should lock the queries").clone()
}

/// An address where nothing listens, for the services a test must not call: a call fails at
/// once and never leaves the machine.
const NOWHERE: &str = "http://127.0.0.1:1/not-called";

/// No service at all: every one is at an address where nothing listens, and no forecast is
/// stored.
fn offline() -> Upstream {
    Upstream::offline()
}

/// The router with its forecasts read from `forecasts` and its summaries asked at `summaries`,
/// as a station page needs them.
fn site_from(forecasts: &ForecastFiles, summaries: &str) -> Router {
    router_with(Upstream {
        forecasts: forecasts.clone(),
        wikipedia_endpoint: summaries.to_owned(),
        ..offline()
    })
}

/// Body of `response`, as text.
async fn text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("should read the body");
    String::from_utf8(bytes.to_vec()).expect("should be UTF-8")
}

/// The router with its forecasts read from `files`, and no other service.
fn forecasts_from(files: &ForecastFiles) -> Router {
    router_with(Upstream {
        forecasts: files.clone(),
        ..offline()
    })
}

/// The router with its summaries asked at `endpoint`, and no other service.
fn summaries_from(endpoint: &str) -> Router {
    router_with(Upstream {
        wikipedia_endpoint: endpoint.to_owned(),
        ..offline()
    })
}

/// The router with its forecasts read from `forecasts`, its summaries asked at `summaries` and
/// the photos of their articles at `photos`: Commons.
fn site_with_photos(forecasts: &ForecastFiles, summaries: &str, photos: &str) -> Router {
    router_with(Upstream {
        forecasts: forecasts.clone(),
        wikipedia_endpoint: summaries.to_owned(),
        commons_endpoint: photos.to_owned(),
        ..offline()
    })
}

/// Real answer of the French Wikipedia to the search for Gourette, recorded on 2026-12-15.
const WIKIPEDIA_GOURETTE: &str = include_str!("../tests/fixtures/wikipedia-gourette.json");

/// Whole answer of the French Wikipedia to a search without a result, recorded on 2026-12-15.
const WIKIPEDIA_NO_RESULT: &str = r#"{"batchcomplete":true}"#;

/// Real answer of the French Wikipedia to the search for Gourette, with the name of the page
/// image of the article, recorded on 2026-12-23 (issue #128).
const WIKIPEDIA_GOURETTE_PHOTO: &str =
    include_str!("../tests/fixtures/wikipedia-gourette-photo.json");

/// Real answer of Commons about that page image, `File:Cirque_de_Gourette_Pic_de_Ger.jpg`,
/// recorded on 2026-12-23.
const COMMONS_GOURETTE: &str = include_str!("../tests/fixtures/commons-gourette.json");

/// Address of the thumbnail of that photo, as the page writes it: on upload.wikimedia.org,
/// where the answer of Commons said thumb.wikimedia.org, and without its query.
const GOURETTE_PHOTO: &str = "https://upload.wikimedia.org/wikipedia/commons/thumb/2/22/\
                              Cirque_de_Gourette_Pic_de_Ger.jpg/500px-Cirque_de_Gourette_Pic_de_Ger.jpg";

/// What a stand-in received with one request: its `User-Agent` and its query string.
#[derive(Clone, Debug)]
struct Call {
    user_agent: Option<String>,
    fields: BTreeMap<String, String>,
}

/// Calls received by a stand-in, in the order of the requests.
type Calls = Arc<Mutex<Vec<Call>>>;

fn calls_of(calls: &Calls) -> Vec<Call> {
    calls.lock().expect("should lock the calls").clone()
}

fn record(calls: &Calls, headers: &HeaderMap, fields: BTreeMap<String, String>) {
    let user_agent = headers
        .get(header::USER_AGENT)
        .map(|value| value.to_str().expect("should be ASCII").to_owned());
    calls
        .lock()
        .expect("should lock the calls")
        .push(Call { user_agent, fields });
}

/// Names and values of `encoded`, a query string.
fn decoded(encoded: &str) -> BTreeMap<String, String> {
    reqwest::Url::parse(&format!("http://stand-in/?{encoded}"))
        .expect("should parse the fields")
        .query_pairs()
        .into_owned()
        .collect()
}

/// Serves `stand_in` on a free loopback port and returns the address of its `path`.
async fn serve(stand_in: Router, path: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("should bind a free loopback port");
    let address = listener
        .local_addr()
        .expect("should read the local address");
    tokio::spawn(async move { axum::serve(listener, stand_in).await });
    format!("http://{address}{path}")
}

/// Serves a stand-in for the MediaWiki Action API, which takes its parameters in the query
/// string. It answers `status` and `body`. Returns its endpoint and the calls it gets.
async fn wikipedia_stand_in(status: StatusCode, body: &'static str) -> (String, Calls) {
    let calls = Calls::default();
    let received = Arc::clone(&calls);
    let answer = move |headers: HeaderMap, RawQuery(query): RawQuery| {
        record(&received, &headers, decoded(&query.unwrap_or_default()));
        async move { (status, [(header::CONTENT_TYPE, "application/json")], body) }
    };
    let stand_in = Router::new().route("/w/api.php", get(answer));
    (serve(stand_in, "/w/api.php").await, calls)
}

/// Answer of `router` to a GET on `path`.
async fn answer(router: Router, path: &str) -> Response {
    let request = Request::builder()
        .uri(path)
        .header(header::HOST, "ubac.example")
        .body(Body::empty())
        .expect("should build the request");
    router
        .oneshot(request)
        .await
        .expect("should answer the request")
}

/// Value of the header `name` of `response`.
fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().expect("should be ASCII"))
}

/// Body of `response`, read as JSON.
async fn json(response: Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("should read the body");
    serde_json::from_slice(&bytes).expect("should be JSON")
}

// The fonts are left out: `police_servie_en_woff2_avec_un_cache_long` reads the four of them.
#[tokio::test]
async fn static_routes_answer_with_their_content_type() {
    let html = "text/html; charset=utf-8";
    let svg = "image/svg+xml";

    for (path, expected) in [
        ("/fr/", html),
        ("/en/", html),
        ("/es/", html),
        ("/en/about", html),
        ("/es/country/es", html),
        ("/en/resort/gourette", html),
        ("/fr/about", html),
        ("/fr/country/fr", html),
        ("/fr/resort/gourette", html),
        ("/style.css", "text/css; charset=utf-8"),
        ("/common.js", "text/javascript; charset=utf-8"),
        ("/country.js", "text/javascript; charset=utf-8"),
        ("/station.js", "text/javascript; charset=utf-8"),
        ("/map.js", "text/javascript; charset=utf-8"),
        ("/fr/map", html),
        ("/en/map/ground", html),
        ("/es/map/fresh/3", html),
        (
            "/maplibre-gl-csp-5.24.2.js",
            "text/javascript; charset=utf-8",
        ),
        (
            "/maplibre-gl-csp-worker-5.24.2.js",
            "text/javascript; charset=utf-8",
        ),
        (
            "/maplibre-contour-0.2.0.js",
            "text/javascript; charset=utf-8",
        ),
        ("/maplibre-gl-5.24.2.css", "text/css; charset=utf-8"),
        ("/logo.svg", svg),
        ("/favicon.svg", svg),
        ("/ubac-preview.png", "image/png"),
        ("/sitemap.xml", "application/xml; charset=utf-8"),
    ] {
        let response = answer(router_with(offline()), path).await;

        assert_eq!(response.status(), StatusCode::OK, "status of {path}");
        assert_eq!(
            header_value(&response, header::CONTENT_TYPE),
            Some(expected),
            "content type of {path}"
        );
    }
}

#[tokio::test]
async fn weather_of_a_known_slug_is_the_forecast_stored_for_its_station() {
    let files = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&files), "/api/forecast/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_FORECAST)
    );
    let weather = json(response).await;
    assert_eq!(weather["nom"], "Gourette");
    assert_eq!(weather["pays"], "FR");
    assert_eq!(weather["alt"], 1800, "the reference altitude stays");
    let recorded: Value = serde_json::from_str(ONE_STATION).expect("should be JSON");
    let levels = weather["levels"]
        .as_array()
        .expect("should list the levels");
    let asked: Vec<(&Value, &Value)> = levels
        .iter()
        .map(|level| (&level["level"], &level["altitude"]))
        .collect();
    assert_eq!(
        asked,
        [
            (&json!("bottom"), &json!(1353)),
            (&json!("top"), &json!(2455))
        ],
        "the ends of the pistes of the domain file of Gourette"
    );
    for level in levels {
        assert_eq!(
            level["meteo"]["daily"]["time"], recorded["daily"]["time"],
            "the forecast is not the one Open-Meteo answered"
        );
    }
}

// The detailed forecast is for /api/forecast/{slug} and the station page only: the bulletins keep
// the seven days they had.
#[tokio::test]
async fn station_weather_holds_fourteen_days_and_the_bulletins_keep_seven() {
    let files = files_answering(STATION_DETAIL);

    let weather = json(answer(forecasts_from(&files), "/api/forecast/gourette").await).await;
    let bulletin = json(answer(forecasts_from(&files), "/api/stations/fr").await).await;

    assert_eq!(weather["version"], 4);
    assert_eq!(
        weather.get("meteo"),
        None,
        "the single forecast of version 2"
    );
    let top = &weather["levels"][1]["meteo"];
    assert_eq!(top["daily"]["time"].as_array().map(Vec::len), Some(14));
    assert_eq!(top["current"]["wind_gusts_10m"], 58.7);
    assert_eq!(top["daily"]["wind_gusts_10m_max"][0], 67.6);
    let day = &bulletin["stations"][0]["jours"][0];
    let mut keys: Vec<&str> = day
        .as_object()
        .expect("should be an object")
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "code",
            "fraiche_cm",
            "neige_cm",
            "temp_max",
            "temp_min",
            "vent_kmh"
        ],
        "the days of /api/stations changed shape"
    );
    assert_eq!(bulletin["dates"].as_array().map(Vec::len), Some(7));
}

// Issue #65: the page shows both ends of the pistes, from the one forecast stored for them.
#[tokio::test]
async fn station_page_shows_both_ends_of_its_pistes() {
    let response = answer(forecasts_from(&stored_files()), "/fr/resort/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_security_headers(response.headers(), "/fr/resort/gourette");
    let page = text(response).await;
    let page = without_icons(&page);
    for expected in [
        "<p class=\"ends\"><span>Haut des pistes <b>2\u{202f}455 m</b></span>\
         <span>Bas des pistes <b>1\u{202f}353 m</b></span></p>",
        "<div><span>Température</span><p class=\"pair\"><b>-3 °C\
         <span class=\"cache\"> à 2\u{202f}455 m</span></b><span class=\"lower\">4 °C\
         <span class=\"cache\"> à 1\u{202f}353 m</span></span></p></div>",
        "<p class=\"cumul\"><b>147 cm</b> en 7 jours, dont 46 cm lundi. Vent fort en altitude sur \
         6 jours (rafales jusqu’à 89 km/h). Neige à partir du mercredi 30, en tendance.</p>",
        "<div><span>Neige au sol</span><p class=\"pair\"><b>18 cm\
         <span class=\"cache\"> à 2\u{202f}455 m</span></b><span class=\"lower\">1 cm\
         <span class=\"cache\"> à 1\u{202f}353 m</span></span></p></div>",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
    assert!(
        !page.contains("data-label=\"Neige au sol\""),
        "the snow on the ground past today (issue #122)"
    );
}

/// What a pass stores from the answer recorded on 2026-12-23 for Val Thorens, at the bottom
/// (1 727 m) and at the top (3 181 m) of its pistes.
fn val_thorens_files() -> ForecastFiles {
    let forecasts = parse_forecasts(VAL_THORENS, 2).expect("should read the answer");
    let station = station_par_slug("val-thorens").expect("should be a known station");
    let stored = StationWeather::at(station, VAL_THORENS_ENDS, forecasts, FETCHED_AT);
    ForecastFiles::Memory(Arc::new(HashMap::from([
        (
            BULLETINS_KEY.to_owned(),
            stored_json(&bulletins_of_every_station()),
        ),
        (station_key("val-thorens"), stored_json(&stored)),
    ])))
}

// Issue #122. What a pass stores from the answer recorded on 2026-12-23 for Val Thorens, whose
// snow on the ground jumps where the model `best_match` picks changes: at the bottom, 37, 36, 5,
// 4, 3, 78 and 77 cm over the week without any snowfall. The page served shows the snow on the
// ground of today in its day card, and none of the days after.
#[tokio::test]
async fn station_page_shows_the_snow_on_the_ground_of_today_alone() {
    let files = val_thorens_files();

    let response = answer(forecasts_from(&files), "/fr/resort/val-thorens").await;

    assert_eq!(response.status(), StatusCode::OK);
    let page = without_icons(&text(response).await);
    let tile = "<div><span>Neige au sol</span><p class=\"pair\"><b>141 cm\
                <span class=\"cache\"> à 3\u{202f}181 m</span></b><span class=\"lower\">37 cm\
                <span class=\"cache\"> à 1\u{202f}727 m</span></span></p></div>";
    assert!(page.contains(tile), "the station page lacks: {tile}");
    assert_eq!(
        page.matches("Neige au sol").count(),
        1,
        "the tile of the day card alone"
    );
    assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
    assert!(
        page.contains(
            "<p class=\"cumul\">Aucune chute de neige prévue sur 7 jours. Vent fort en altitude \
             mercredi, jeudi et vendredi (rafales jusqu’à 107 km/h). Neige à partir du mercredi 30, \
             en tendance.</p>"
        ),
        "the sentence of the week reads the snowfall, then the wind and the coming snow at the \
         top (issue #126)"
    );
}

// Issue #125. The page served from the same answer: its day card gives the strongest gust of the
// day at both ends, 75 km/h at the top with the mark of a strong wind, as the first row of the
// week does, and not the strongest wind of 19 km/h; the 0 °C level of the query of the top
// once, 2 220 m at 12:00, in the card of the moment and in the first row of the week, where the
// query of the bottom gives 1 760 m; and its +0 cm of new snow in the colour of the others.
#[tokio::test]
async fn station_page_day_card_agrees_with_its_week_table() {
    let files = val_thorens_files();

    let response = answer(forecasts_from(&files), "/fr/resort/val-thorens").await;

    assert_eq!(response.status(), StatusCode::OK);
    let page = without_icons(&text(response).await);
    for expected in [
        "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>\
         <div><span>Rafale maximale</span><p class=\"pair\"><b>75 km/h\
         <span class=\"cache\"> à 3\u{202f}181 m</span></b><span class=\"lower\">18 km/h\
         <span class=\"cache\"> à 1\u{202f}727 m</span></span></p> \
         <strong class=\"alerte\">Vent fort</strong></div></div>",
        "<div><span>Isotherme 0\u{a0}°C</span><b>2\u{202f}220 m</b></div></div>",
        "<td role=\"cell\" data-label=\"Rafales\"><span class=\"upper\">75 km/h\
         <span class=\"cache\"> à 3\u{202f}181 m</span></span> \
         <strong class=\"alerte\">Vent fort</strong> <span class=\"lower\">18 km/h\
         <span class=\"cache\"> à 1\u{202f}727 m</span></span></td>\
         <td role=\"cell\" data-label=\"Isotherme 0\u{a0}°C\">2\u{202f}220 m</td></tr>",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    for absent in ["Vent maximal", "1\u{202f}760 m", "class=\"accent\""] {
        assert!(!page.contains(absent), "the station page holds: {absent}");
    }
}

// What is stored is not a forecast of the version of today, as between a deployment that
// changes the stored format and the next pass: it is never read as a forecast.
#[tokio::test]
async fn stored_forecast_of_another_version_is_no_forecast() {
    let mut stored = stored_gourette(BOTTOM_TOP, GOURETTE_ENDS);
    stored.version -= 1;
    let files = files_with(&stored);

    let api = answer(forecasts_from(&files), "/api/forecast/gourette").await;
    let page = answer(forecasts_from(&files), "/fr/resort/gourette").await;

    assert_eq!(api.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&api, header::CACHE_CONTROL), Some(CACHE_NONE));
    assert_eq!(page.status(), StatusCode::OK);

    assert_eq!(
        header_value(&page, header::CACHE_CONTROL),
        Some(CACHE_NONE),
        "a page without its forecast is kept"
    );
    let page = text(page).await;
    let page = without_icons(&page);
    assert!(page.contains("<p>Prévisions indisponibles pour le moment.</p>"));
    assert!(page.contains("<div><span>Neige au sol</span><b>– cm</b></div>"));
    assert!(
        !page.contains("class=\"previsions\""),
        "a table is written from the single forecast"
    );
}

// A station that does not hold both ends of its pistes: the pass stored one forecast, at its
// reference altitude, and the route and the page hold that one.
#[tokio::test]
async fn station_stored_at_its_reference_altitude_has_one_level() {
    let files = files_with(&stored_gourette(STATION_DETAIL, Altitudes::Reference(1800)));

    let weather = json(answer(forecasts_from(&files), "/api/forecast/gourette").await).await;
    let page = text(answer(forecasts_from(&files), "/fr/resort/gourette").await).await;

    let levels = &weather["levels"];
    assert_eq!(levels.as_array().map(Vec::len), Some(1));
    assert_eq!(levels[0]["level"], "reference");
    assert_eq!(levels[0]["altitude"], 1800);
    assert_eq!(levels[0]["meteo"]["current"]["wind_gusts_10m"], 58.7);
    assert!(page.contains("<p class=\"surtitre\">En ce moment</p>"));
    assert!(
        !page.contains("<p class=\"ends\">"),
        "two ends for one level"
    );
}

#[tokio::test]
async fn station_page_is_written_from_its_detailed_forecast() {
    let files = files_answering(STATION_DETAIL);

    let page = text(answer(forecasts_from(&files), "/fr/resort/gourette").await).await;

    let page = without_icons(&page);

    for expected in [
        "<p class=\"surtitre\">En ce moment</p>",
        "<div><span>Isotherme 0\u{a0}°C</span><b>2\u{202f}790 m</b></div>",
        "<p class=\"cumul\"><b>132 cm</b> en 7 jours, dont 47 cm lundi. Vent fort en altitude sur \
         6 jours (rafales jusqu’à 93 km/h). Neige à partir du mercredi 23, en tendance.</p>",
        "<summary>Jours 8 à 14, moins certains</summary>",
        "<strong class=\"alerte\">Vent fort</strong>",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
}

// Issue #120. What a pass stored before the query asked 10 variables: a forecast of version 4
// whose `current` holds the five measures of the query of 13, without their time. The route
// sends it as it is, and the page reads it until the next pass replaces it: its "now" card keeps
// the temperature, the sky of the day and the gusts, without the 0 °C level of the hour.
#[tokio::test]
async fn station_file_stored_before_the_ten_variables_still_renders() {
    let mut meteo: Value = serde_json::from_str(STATION_DETAIL).expect("should parse the fixture");
    meteo["current"] = json!({
        "temperature_2m": 4.8, "weather_code": 3, "wind_speed_10m": 26.0,
        "wind_gusts_10m": 58.7, "freezing_level_height": 2770.0
    });
    let stored = json!({
        "version": 4, "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333,
        "alt": 1800, "fetched_at": FETCHED_AT.0,
        "levels": [{"level": "reference", "altitude": 1800, "meteo": meteo}]
    })
    .to_string();
    let files = ForecastFiles::Memory(Arc::new(HashMap::from([
        (
            BULLETINS_KEY.to_owned(),
            stored_json(&bulletins_of_every_station()),
        ),
        (station_key("gourette"), stored.clone()),
    ])));

    let route = answer(forecasts_from(&files), "/api/forecast/gourette").await;
    let page = answer(forecasts_from(&files), "/fr/resort/gourette").await;

    assert_eq!(route.status(), StatusCode::OK);
    assert_eq!(text(route).await, stored, "sent as it is");
    assert_eq!(page.status(), StatusCode::OK);
    let page = without_icons(&text(page).await);
    let now = "<p class=\"surtitre\">En ce moment</p>\n<div class=\"tuiles calme\">\
               <div><span>Température</span><b>5 °C</b></div>\
               <div><span>Ciel du jour</span><b>Nuages</b></div>\
               <div><span>Rafales</span><b>59 km/h</b></div></div>";
    assert!(page.contains(now), "the station page lacks: {now}");
    assert!(
        page.contains(
            "<p class=\"cumul\"><b>132 cm</b> en 7 jours, dont 47 cm lundi. Vent fort en altitude \
             sur 6 jours (rafales jusqu’à 93 km/h). Neige à partir du mercredi 23, en tendance.</p>"
        ),
        "the days of the forecast"
    );
    assert!(!page.contains("2\u{202f}770 m"), "a measure no longer read");
}

// Issue #64 and issue #100. The time of the fetch is stored with the forecast by the pass: a
// page shows it whenever it is served, and a failed pass leaves the forecast of the pass before
// with its own time.
#[tokio::test]
async fn stored_forecast_keeps_the_time_of_its_fetch_whenever_it_is_served() {
    let files = stored_files();
    let station = station_par_slug("gourette").expect("should be a known station");

    let first = page_station_bulletin(&files, station)
        .await
        .expect("should read the stored forecast");
    let later = page_station_bulletin(&files, station)
        .await
        .expect("should read the stored forecast again");

    assert_eq!(
        first.fetched,
        Some(FetchTime {
            at: FETCHED_AT,
            utc_offset_seconds: 3600,
        })
    );
    assert_eq!(later.fetched, first.fetched);
    assert_eq!(later.dates, first.dates);
}

// The page and /api/forecast/{slug} date the forecast with the time the pass stored, in the zone
// the answer of Open-Meteo names.
#[tokio::test]
async fn station_page_and_its_forecast_route_carry_the_time_of_the_fetch() {
    let files = stored_files();
    let site = || forecasts_from(&files);

    let weather = json(answer(site(), "/api/forecast/gourette").await).await;
    let pages = [
        (
            "/fr/resort/gourette",
            "Prévision récupérée le 17 décembre à 10 h 05 (heure de la station).",
        ),
        (
            "/en/resort/gourette",
            "Forecast fetched on 17 December at 10:05 (resort time).",
        ),
        (
            "/es/resort/gourette",
            "Previsión obtenida el 17 de diciembre, 10:05 (hora de la estación).",
        ),
    ];

    assert_eq!(weather["fetched_at"], json!(FETCHED_AT.0));
    assert_eq!(weather["levels"][0]["meteo"]["utc_offset_seconds"], 3600);
    for (path, fetched) in pages {
        let page = text(answer(site(), path).await).await;

        assert_eq!(page.matches(fetched).count(), 2, "{path}");
    }
}

// A page without its forecast has nothing to date: it names no fetch.
#[tokio::test]
async fn station_page_without_its_forecast_shows_no_fetch_time() {
    let page = text(answer(router_with(offline()), "/fr/resort/gourette").await).await;

    assert!(
        !page.contains("récupérée"),
        "a fetch time without a forecast"
    );
    assert!(page.contains("Export OpenSkiData du 21 décembre 2026 (UTC)."));
}

#[tokio::test]
async fn unknown_slug_or_country_gives_404_whatever_is_stored() {
    let files = files_answering(ONE_STATION);

    for path in [
        "/api/forecast/unknown",
        "/api/forecast/Gourette",
        "/api/forecast/1",
        "/api/stations/zz",
        "/api/stations/france",
    ] {
        for files in [&files, &ForecastFiles::Nowhere] {
            let response = answer(forecasts_from(files), path).await;

            assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
        }
    }
}

#[tokio::test]
async fn country_bulletin_holds_the_stations_of_its_country_only() {
    let files = files_answering(ONE_STATION);

    let spanish = stations_in_country("es");
    assert!(
        !spanish.is_empty() && spanish.len() < STATIONS.len(),
        "the test needs stations in Spain and elsewhere"
    );

    let response = answer(forecasts_from(&files), "/api/stations/ES").await;

    assert_eq!(response.status(), StatusCode::OK);
    let bulletin = json(response).await;
    let names: Vec<&str> = bulletin["stations"]
        .as_array()
        .expect("should list the stations")
        .iter()
        .map(|station| station["nom"].as_str().expect("should name the station"))
        .collect();
    let expected: Vec<&str> = spanish.iter().map(|station| station.nom.as_str()).collect();
    assert_eq!(names, expected);
    assert_eq!(bulletin["dates"].as_array().map(Vec::len), Some(7));
}

/// The slugs of the Andorran catalogue, `data/stations/ad.json`, in its order (issue #93). They
/// are public addresses: a new build of the catalogue must keep them.
const ANDORRAN_SLUGS: [&str; 4] = ["canaro", "grandvalira", "ordino-arcalis", "pal-arinsal"];

#[tokio::test]
async fn andorra_bulletin_holds_its_four_stations() {
    let files = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&files), "/api/stations/AD").await;

    assert_eq!(response.status(), StatusCode::OK);
    let bulletin = json(response).await;
    let slugs: Vec<&str> = bulletin["stations"]
        .as_array()
        .expect("should list the stations")
        .iter()
        .map(|station| station["slug"].as_str().expect("should give the slug"))
        .collect();
    assert_eq!(slugs, ANDORRAN_SLUGS);
}

/// The slugs of the Spanish stations, in the order of the site (issue #92): Baqueira Beret,
/// written by hand in `data/stations.json`, then the catalogue `data/stations/es.json` without
/// its copy of Baqueira Beret. They are public addresses: a new build of the catalogue must keep
/// them.
const SPANISH_SLUGS: [&str; 32] = [
    "baqueira-beret",
    "alto-campoo",
    "astun",
    "boi-taull",
    "candanchu",
    "cerler",
    "espot",
    "estacion-invernal-y-de-montana-san-isidro-sector-cebolledo-y-requejines",
    "estacion-invernal-y-de-montana-san-isidro-sector-riopinos",
    "estacion-invernal-y-de-montana-san-isidro-sector-saliencias",
    "formigal",
    "fuentes-de-invierno",
    "javalambre",
    "la-covatilla",
    "la-molina",
    "la-pinilla",
    "leitariegos",
    "manzaneda",
    "masella",
    "panticosa",
    "port-aine",
    "port-del-comte",
    "rasos-de-peguera",
    "santa-ines",
    "sierra-nevada",
    "tavascan",
    "valdelinares",
    "valdesqui",
    "valdezcaray",
    "valgrande-pajares",
    "vall-de-nuria",
    "vallter-2000",
];

#[tokio::test]
async fn spain_bulletin_holds_every_spanish_station() {
    let files = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&files), "/api/stations/ES").await;

    assert_eq!(response.status(), StatusCode::OK);
    let bulletin = json(response).await;
    let slugs: Vec<&str> = bulletin["stations"]
        .as_array()
        .expect("should list the stations")
        .iter()
        .map(|station| station["slug"].as_str().expect("should give the slug"))
        .collect();
    assert_eq!(slugs, SPANISH_SLUGS);
}

#[tokio::test]
async fn bulletin_of_every_station_follows_the_order_of_the_stations() {
    let files = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&files), "/api/stations").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_BULLETINS)
    );
    let bulletin = json(response).await;
    let names: Vec<&str> = bulletin["stations"]
        .as_array()
        .expect("should list the stations")
        .iter()
        .map(|station| station["nom"].as_str().expect("should name the station"))
        .collect();
    let expected: Vec<&str> = STATIONS
        .iter()
        .map(|station| station.nom.as_str())
        .collect();
    assert_eq!(names, expected);
}

#[tokio::test]
async fn forecast_answers_carry_the_security_headers_with_and_without_a_forecast() {
    for (files, status) in [
        (files_answering(ONE_STATION), StatusCode::OK),
        (ForecastFiles::Nowhere, StatusCode::SERVICE_UNAVAILABLE),
    ] {
        for path in [
            "/api/forecast/gourette",
            "/api/stations/fr",
            "/api/stations",
        ] {
            let response = answer(forecasts_from(&files), path).await;

            assert_eq!(response.status(), status, "status of {path}");
            assert_security_headers(response.headers(), path);
        }
    }
}

// Before the first pass, or when what is stored is not a forecast: the routes say that the
// forecast is not there yet, and the answer is never kept. No route falls back on Open-Meteo.
#[tokio::test]
async fn forecast_that_is_not_stored_gives_a_503_that_is_never_stored() {
    for files in [ForecastFiles::Nowhere, unreadable_files()] {
        for path in [
            "/api/forecast/gourette",
            "/api/stations/fr",
            "/api/stations",
        ] {
            let response = answer(forecasts_from(&files), path).await;

            assert_eq!(
                response.status(),
                StatusCode::SERVICE_UNAVAILABLE,
                "status of {path}"
            );
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some(CACHE_NONE),
                "cache of {path}"
            );
        }
    }
}

// The stations of the site and those of the last pass differ after a deployment: the bulletins
// of a station the pass did not know are days without a measure, never those of another station.
#[tokio::test]
async fn station_the_last_pass_did_not_know_has_days_without_a_measure() {
    let mut stored = bulletins_of_every_station();
    let left_out = stored.stations.remove(0).slug;
    let files = ForecastFiles::Memory(Arc::new(HashMap::from([(
        BULLETINS_KEY.to_owned(),
        stored_json(&stored),
    )])));

    let bulletin = json(answer(forecasts_from(&files), "/api/stations").await).await;

    let stations = bulletin["stations"]
        .as_array()
        .expect("should list the stations");
    assert_eq!(stations.len(), STATIONS.len());
    assert_eq!(stations[0]["slug"], json!(left_out));
    assert_eq!(stations[0]["jours"].as_array().map(Vec::len), Some(7));
    assert_eq!(stations[0]["jours"][0]["temp_max"], Value::Null);
    assert_eq!(stations[1]["jours"][0]["temp_max"], 5.7);
}

// Issue #50: the pistes come from the domain files, written from the OpenSkiData dump before the
// build. The offline router has no service to ask, so an answer proves that none is needed.
#[tokio::test]
async fn pistes_of_a_known_slug_are_its_domain_file_and_ask_no_other_service() {
    let response = answer(router_with(offline()), "/api/domain/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    assert_security_headers(response.headers(), "/api/domain/gourette");
    let body = text(response).await;
    assert_eq!(body, include_str!("../../../data/domains/gourette.json"));
}

// What `station.js` reads: `km` by category, `ways` with a name, a category and a line of
// [longitude, latitude] points, and `skimap` when the ski area has a page at Skimap.org. Without
// `skimap`, the shape is the one the route had before the domain files. The key figures of the
// header (issue #62) and the date of the dump (issue #64) are four more members, which the
// script does not read: the server writes them in the page.
#[tokio::test]
async fn pistes_of_every_station_keep_the_shape_the_station_page_reads() {
    let categories = [
        "novice",
        "easy",
        "intermediate",
        "advanced",
        "autre",
        "remontee",
    ];
    for station in FIRST_STATIONS.iter() {
        let path = format!("/api/domain/{}", station.slug);

        let response = answer(router_with(offline()), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let domain = json(response).await;
        let domain = domain.as_object().expect("should be an object");
        let members: Vec<&str> = domain.keys().map(String::as_str).collect();
        let members: Vec<&str> = members
            .into_iter()
            .filter(|member| *member != "skimap")
            .collect();
        assert_eq!(
            members,
            ["bottom_m", "dump_built_at", "km", "lifts", "top_m", "ways"],
            "members of {path}"
        );
        for figure in ["bottom_m", "top_m", "lifts"] {
            assert!(
                domain[figure].as_u64().is_some_and(|value| value > 0),
                "{figure} of {path}: {}",
                domain[figure]
            );
        }
        if let Some(skimap) = domain.get("skimap") {
            // The page puts it at the end of an address: digits, and nothing to escape.
            let skimap = skimap.as_str().expect("should be a text");
            assert!(
                !skimap.is_empty() && skimap.bytes().all(|byte| byte.is_ascii_digit()),
                "Skimap.org identifier of {path}: {skimap}"
            );
        }
        let km = domain["km"].as_object().expect("should have lengths");
        assert!(!km.is_empty(), "no length in {path}");
        for (category, length) in km {
            assert!(
                categories.contains(&category.as_str()),
                "{category} in {path}"
            );
            assert!(
                length.as_f64().is_some_and(|length| length >= 0.0),
                "length of {category} in {path}"
            );
        }
        let ways = domain["ways"].as_array().expect("should list the ways");
        assert!(!ways.is_empty(), "no way in {path}");
        for way in ways {
            let way = way.as_object().expect("should be an object");
            assert_eq!(
                way.keys().collect::<Vec<_>>(),
                ["category", "line", "name"],
                "members of a way of {path}"
            );
            assert!(
                way["name"].is_null() || way["name"].is_string(),
                "name of a way of {path}"
            );
            let category = way["category"].as_str().expect("should have a category");
            assert!(
                km.contains_key(category),
                "{category} has no length in {path}"
            );
            let line = way["line"].as_array().expect("should have a line");
            assert!(line.len() >= 2, "a way of {path} is not a line");
            for point in line {
                let point = point.as_array().expect("should be a point");
                assert_eq!(
                    point.len(),
                    2,
                    "a point of {path} is not [longitude, latitude]"
                );
                let longitude = point[0].as_f64().expect("should be a number");
                let latitude = point[1].as_f64().expect("should be a number");
                assert!(
                    (longitude - station.lon).abs() < 0.5 && (latitude - station.lat).abs() < 0.5,
                    "a point of {path} is far from the station, or latitude then longitude"
                );
            }
        }
    }
}

#[tokio::test]
async fn summary_of_a_known_slug_is_the_introduction_of_its_article() {
    let (endpoint, calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    let response = answer(summaries_from(&endpoint), "/api/summary/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_WEEK)
    );
    assert_security_headers(response.headers(), "/api/summary/gourette");
    let summary = json(response).await;
    let recorded: Value = serde_json::from_str(WIKIPEDIA_GOURETTE).expect("should be JSON");
    let page = &recorded["query"]["pages"][0];
    assert_eq!(
        summary,
        serde_json::json!({
            "title": "Gourette",
            "extract": page["extract"],
            "url": "https://fr.wikipedia.org/wiki/Gourette",
            "lang": "fr",
            "photo": null,
        })
    );
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "one request for one station");
    let expected: BTreeMap<String, String> = [
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("generator", "search"),
        ("gsrsearch", "Gourette station de ski"),
        ("gsrlimit", "1"),
        ("prop", "extracts|info|pageimages"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("inprop", "url"),
        ("piprop", "name"),
        ("pilicense", "free"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    assert_eq!(calls[0].fields, expected);
}

// Issue #128: the photo is the page image of the article the summary shows, read in the same
// request, and its file is described by one request to Commons.
#[tokio::test]
async fn summary_carries_the_photo_of_its_article_with_its_credit() {
    let (wikipedia, wikipedia_calls) =
        wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE_PHOTO).await;
    let (commons, commons_calls) = wikipedia_stand_in(StatusCode::OK, COMMONS_GOURETTE).await;
    let router = router_with(Upstream {
        wikipedia_endpoint: wikipedia,
        commons_endpoint: commons,
        ..offline()
    });

    let response = answer(router, "/api/summary/gourette/fr").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_WEEK)
    );
    let summary = json(response).await;
    assert_eq!(
        summary["photo"],
        serde_json::json!({
            "src": GOURETTE_PHOTO,
            "width": 500,
            "height": 338,
            "page": "https://commons.wikimedia.org/wiki/File:Cirque_de_Gourette_Pic_de_Ger.jpg",
            "author": "Myrabella",
            "licence": "cc-by-sa-3.0",
            "licence_url": "https://creativecommons.org/licenses/by-sa/3.0",
        })
    );
    assert_eq!(
        calls_of(&wikipedia_calls).len(),
        1,
        "one request to Wikipedia"
    );
    let calls = calls_of(&commons_calls);
    assert_eq!(calls.len(), 1, "one request to Commons");
    let expected: BTreeMap<String, String> = [
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("titles", "File:Cirque_de_Gourette_Pic_de_Ger.jpg"),
        ("prop", "imageinfo"),
        ("iiprop", "url|extmetadata"),
        ("iiurlwidth", "500"),
        ("iiextmetadatafilter", "Artist|License|LicenseUrl"),
        ("iiextmetadatalanguage", "en"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    assert_eq!(calls[0].fields, expected);
    // The User-Agent policy of Wikimedia covers Commons: the same one.
    assert_eq!(calls[0].user_agent.as_deref(), Some(USER_AGENT));
}

// An article without a page image asks Commons nothing.
#[tokio::test]
async fn article_without_a_page_image_asks_commons_nothing() {
    let (wikipedia, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;
    let (commons, commons_calls) = wikipedia_stand_in(StatusCode::OK, COMMONS_GOURETTE).await;
    let router = router_with(Upstream {
        wikipedia_endpoint: wikipedia,
        commons_endpoint: commons,
        ..offline()
    });

    let response = answer(router, "/api/summary/gourette/fr").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert!(json(response).await["photo"].is_null());
    assert!(calls_of(&commons_calls).is_empty(), "Commons was asked");
}

// Commons down leaves the summary without its photo, and the answer is never stored, so the
// photo shows at the next request. A file Commons does not hold is an answer: no photo, stored.
#[tokio::test]
async fn commons_failure_gives_the_summary_without_its_photo_and_never_stores_it() {
    let (wikipedia, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE_PHOTO).await;
    let (failing, _) = wikipedia_stand_in(StatusCode::SERVICE_UNAVAILABLE, "").await;
    let (unreadable, _) = wikipedia_stand_in(StatusCode::OK, "<html>not JSON</html>").await;
    let (missing, _) = wikipedia_stand_in(
        StatusCode::OK,
        r#"{"batchcomplete":true,"query":{"pages":[{"ns":6,"title":"File:A.jpg","missing":true}]}}"#,
    )
    .await;

    for (commons, cache) in [
        (failing, CACHE_NONE),
        (unreadable, CACHE_NONE),
        (NOWHERE.to_owned(), CACHE_NONE),
        (missing, CACHE_WEEK),
    ] {
        let router = router_with(Upstream {
            wikipedia_endpoint: wikipedia.clone(),
            commons_endpoint: commons.clone(),
            ..offline()
        });

        let response = answer(router, "/api/summary/gourette/fr").await;

        assert_eq!(response.status(), StatusCode::OK, "{commons}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(cache),
            "{commons}"
        );
        let summary = json(response).await;
        assert!(summary["photo"].is_null(), "{commons}");
        assert_eq!(summary["title"], "Gourette", "{commons}");
    }
}

#[tokio::test]
async fn wikipedia_receives_a_user_agent_that_names_the_project() {
    let (wikipedia, calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    answer(summaries_from(&wikipedia), "/api/summary/gourette").await;

    let expected = format!(
        "ubac/{} (https://github.com/nlamirault/ubac)",
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(USER_AGENT, expected);
    let agents: Vec<Option<String>> = calls_of(&calls)
        .into_iter()
        .map(|call| call.user_agent)
        .collect();
    assert_eq!(agents, [Some(expected)]);
}

#[tokio::test]
async fn unknown_slug_gives_404_without_a_call_to_wikipedia() {
    let (wikipedia, wikipedia_calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;
    let router = summaries_from(&wikipedia);

    for path in [
        "/api/domain/unknown",
        "/api/domain/Gourette",
        "/api/domain/1",
        "/api/summary/unknown",
        "/api/summary/Gourette",
        "/api/summary/1",
    ] {
        let response = answer(router.clone(), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "cache of {path}"
        );
    }
    assert!(
        calls_of(&wikipedia_calls).is_empty(),
        "Wikipedia was asked for an unknown station"
    );
}

#[tokio::test]
async fn wikipedia_failure_gives_a_502_that_is_never_stored() {
    let (failing, _) = wikipedia_stand_in(StatusCode::SERVICE_UNAVAILABLE, "").await;
    let (forbidden, _) = wikipedia_stand_in(StatusCode::FORBIDDEN, "").await;
    let (unreadable, _) = wikipedia_stand_in(StatusCode::OK, "<html>not JSON</html>").await;

    for endpoint in [failing, forbidden, unreadable, NOWHERE.to_owned()] {
        let response = answer(summaries_from(&endpoint), "/api/summary/gourette").await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{endpoint}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{endpoint}"
        );
        assert_security_headers(response.headers(), "/api/summary/gourette");
    }
}

#[tokio::test]
async fn station_without_an_article_gives_a_404_that_is_never_stored() {
    let no_text = r#"{"query": {"pages": [{"title": "Gourette", "extract": "",
            "fullurl": "https://fr.wikipedia.org/wiki/Gourette"}]}}"#;
    let no_safe_address = r#"{"query": {"pages": [{"title": "Gourette", "extract": "Text.",
            "fullurl": "javascript:alert(1)"}]}}"#;

    for body in [WIKIPEDIA_NO_RESULT, no_text, no_safe_address] {
        let (endpoint, _) = wikipedia_stand_in(StatusCode::OK, body).await;

        let response = answer(summaries_from(&endpoint), "/api/summary/gourette").await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{body}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{body}"
        );
    }
}

// Wikipedia down leaves the pistes, which ask no service, and the page itself as they are.
#[tokio::test]
async fn station_page_and_its_pistes_answer_when_wikipedia_fails() {
    let router = router_with(offline());

    for (path, status) in [
        ("/fr/resort/gourette", StatusCode::OK),
        ("/api/domain/gourette", StatusCode::OK),
        ("/api/summary/gourette", StatusCode::BAD_GATEWAY),
    ] {
        let response = answer(router.clone(), path).await;

        assert_eq!(response.status(), status, "status of {path}");
    }
}

// The pages below are written from the recorded answers: the store holds what a pass stores
// when Open-Meteo answers the forecast recorded for Gourette with the AROME model for every
// station.

#[tokio::test]
async fn home_page_is_written_with_the_forecast_of_every_station() {
    let files = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&files), "/fr/").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    assert_security_headers(response.headers(), "/fr/");
    let page = text(response).await;
    for expected in [
        "<p class=\"jour\">Mardi · Nuages</p>".to_owned(),
        format!(
            "<div><b>{}</b><span>Stations suivies</span></div>",
            STATIONS.len()
        ),
        "<div><span>Températures</span><b class=\"accent\">0 / 6 °C</b></div>".to_owned(),
        "Prévision de neige indisponible aujourd’hui.".to_owned(),
        format!("<span>{}<b>– cm</b></span>", STATIONS[0].nom),
    ] {
        assert!(page.contains(&expected), "the home page lacks: {expected}");
    }
    assert!(!page.contains("<script"), "the home page needs no script");
}

// The About page is the same whatever is stored and whatever the other services answer.
#[tokio::test]
async fn about_page_answers_without_a_call_to_another_service() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    let response = answer(site_from(&forecasts, &summaries), "/fr/about").await;
    let offline_response = answer(router_with(offline()), "/fr/about").await;

    for response in [&response, &offline_response] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(response, header::CONTENT_TYPE),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            header_value(response, header::CACHE_CONTROL),
            Some(CACHE_SITE),
            "the About page is kept like a file of the site"
        );
        assert_security_headers(response.headers(), "/fr/about");
    }
    let page = text(response).await;
    assert_eq!(
        page,
        text(offline_response).await,
        "the page depends on another service"
    );
    for expected in [
        "<title>Ubac : à propos, les sources de données</title>",
        "<link rel=\"canonical\" href=\"http://ubac.example/fr/about\">",
        "<h2 class=\"grand\">Les sources de données.</h2>",
        // Issue #128: the browser loads the photo of a resort page from Wikimedia.
        "<h3><a href=\"https://www.wikipedia.org/\">Wikipedia</a> · \
         <a href=\"https://commons.wikimedia.org/\">Wikimedia Commons</a></h3>",
        "le navigateur la charge auprès de Wikimedia",
    ] {
        assert!(page.contains(expected), "the About page lacks: {expected}");
    }
    assert!(!page.contains("role=\"alert\""));
    assert!(calls_of(&calls).is_empty(), "Wikipedia");
}

#[tokio::test]
async fn country_page_is_written_with_the_forecast_of_its_stations_only() {
    let endpoint = files_answering(ONE_STATION);
    let spanish = stations_in_country("es");

    let response = answer(forecasts_from(&endpoint), "/fr/country/ES").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    let page = text(response).await;
    assert_eq!(
        page.matches("<li data-lat=").count(),
        spanish.len(),
        "one card per station of the country"
    );
    for station in &spanish {
        assert!(
            page.contains(&format!(
                "<a class=\"station\" href=\"/fr/resort/{}\">",
                station.slug
            )),
            "no card for {}",
            station.slug
        );
    }
    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/fr/country/es\">",
        "<a href=\"/fr/country/es\" aria-current=\"page\">Espagne</a>",
        "data-sorted=\"neige fraîche, mardi\"",
        "<b>+0<small>cm attendus</small></b><span>Nuages</span>",
        "<div><span>Vent</span><b>4 km/h</b></div>",
    ] {
        assert!(
            page.contains(expected),
            "the country page lacks: {expected}"
        );
    }
    assert!(spanish.len() < STATIONS.len());
}

// Issue #93: the page of Andorra lists every station of its catalogue in each language of the
// site, under the name the CLDR gives the country in that language.
#[tokio::test]
async fn andorra_country_page_lists_its_four_stations_in_every_language() {
    let files = files_answering(ONE_STATION);

    for (lang, country) in [("fr", "Andorre"), ("en", "Andorra"), ("es", "Andorra")] {
        let path = format!("/{lang}/country/ad");

        let response = answer(forecasts_from(&files), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "status of {path}");
        let page = text(response).await;
        assert_eq!(
            page.matches("<li data-lat=").count(),
            ANDORRAN_SLUGS.len(),
            "{path}: one card per Andorran station"
        );
        for slug in ANDORRAN_SLUGS {
            let card = format!("<a class=\"station\" href=\"/{lang}/resort/{slug}\">");
            assert!(page.contains(&card), "{path} lacks: {card}");
        }
        let current = format!("<a href=\"{path}\" aria-current=\"page\">{country}</a>");
        assert!(page.contains(&current), "{path} lacks: {current}");
    }
}

// Each Andorran station has its page in every language, which leads back to the page of its
// country, even before a forecast pass or a domain file knows the station.
#[tokio::test]
async fn andorra_station_pages_answer_in_every_language() {
    for slug in ANDORRAN_SLUGS {
        let station =
            station_par_slug(slug).expect("should be a station of the Andorran catalogue");
        for lang in ["fr", "en", "es"] {
            let path = format!("/{lang}/resort/{slug}");

            let response = answer(router_with(offline()), &path).await;

            assert_eq!(response.status(), StatusCode::OK, "status of {path}");
            let page = text(response).await;
            let name = format!("<h1 class=\"mot\">{}</h1>", station.nom);
            assert!(page.contains(&name), "{path} lacks: {name}");
            let back = format!("<a class=\"retour\" href=\"/{lang}/country/ad\">");
            assert!(page.contains(&back), "{path} lacks: {back}");
        }
    }
}

// Issue #92: the page of Spain lists every Spanish station in each language of the site, under
// the name the CLDR gives the country in that language.
#[tokio::test]
async fn spain_country_page_lists_every_spanish_station_in_every_language() {
    let files = files_answering(ONE_STATION);

    for (lang, country) in [("fr", "Espagne"), ("en", "Spain"), ("es", "España")] {
        let path = format!("/{lang}/country/es");

        let response = answer(forecasts_from(&files), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "status of {path}");
        let page = text(response).await;
        assert_eq!(
            page.matches("<li data-lat=").count(),
            SPANISH_SLUGS.len(),
            "{path}: one card per Spanish station"
        );
        for slug in SPANISH_SLUGS {
            let card = format!("<a class=\"station\" href=\"/{lang}/resort/{slug}\">");
            assert!(page.contains(&card), "{path} lacks: {card}");
        }
        let current = format!("<a href=\"{path}\" aria-current=\"page\">{country}</a>");
        assert!(page.contains(&current), "{path} lacks: {current}");
    }
}

// Each Spanish station has its page in every language, which leads back to the page of Spain,
// even before a forecast pass or a domain file knows the station.
#[tokio::test]
async fn spain_station_pages_answer_in_every_language() {
    for slug in SPANISH_SLUGS {
        let station = station_par_slug(slug).expect("should be a Spanish station");
        for lang in ["fr", "en", "es"] {
            let path = format!("/{lang}/resort/{slug}");

            let response = answer(router_with(offline()), &path).await;

            assert_eq!(response.status(), StatusCode::OK, "status of {path}");
            let page = text(response).await;
            let name = format!("<h1 class=\"mot\">{}</h1>", station.nom);
            assert!(page.contains(&name), "{path} lacks: {name}");
            let back = format!("<a class=\"retour\" href=\"/{lang}/country/es\">");
            assert!(page.contains(&back), "{path} lacks: {back}");
        }
    }
}

// Baqueira Beret keeps its address and the name written by hand in `data/stations.json`: its
// copy in the Spanish catalogue is left out as a duplicate.
#[tokio::test]
async fn baqueira_beret_keeps_its_page_and_its_name() {
    for lang in ["fr", "en", "es"] {
        let path = format!("/{lang}/resort/baqueira-beret");

        let response = answer(router_with(offline()), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "status of {path}");
        let page = text(response).await;
        for expected in [
            "<h1 class=\"mot\">Baqueira Beret</h1>".to_owned(),
            format!("<a class=\"retour\" href=\"/{lang}/country/es\">"),
        ] {
            assert!(page.contains(&expected), "{path} lacks: {expected}");
        }
    }
}

/// `name` as a page writes it: the Swiss names hold apostrophes, such as `L'Abbaye`.
fn escaped(name: &str) -> String {
    name.replace('&', "&#38;").replace('\'', "&#39;")
}

// Issue #94: the bulletin of Switzerland holds its 298 stations, each with the slug the lock
// `data/slugs.json` keeps for its ski area (the test `every_station_has_the_slug_of_the_lock`
// of `ubac-core` pins them).
#[tokio::test]
async fn switzerland_bulletin_holds_every_swiss_station() {
    let files = files_answering(ONE_STATION);
    let expected: Vec<&str> = stations_in_country("ch")
        .iter()
        .map(|station| station.slug.as_str())
        .collect();

    let response = answer(forecasts_from(&files), "/api/stations/CH").await;

    assert_eq!(response.status(), StatusCode::OK);
    let bulletin = json(response).await;
    let slugs: Vec<&str> = bulletin["stations"]
        .as_array()
        .expect("should list the stations")
        .iter()
        .map(|station| station["slug"].as_str().expect("should give the slug"))
        .collect();
    assert_eq!(slugs.len(), 298);
    assert_eq!(slugs, expected);
}

// The page of Switzerland lists every Swiss station in each language of the site, in the 23
// cantons, each under its name in the language of the page.
#[tokio::test]
async fn switzerland_country_page_groups_every_swiss_station_by_canton() {
    let files = files_answering(ONE_STATION);
    let swiss = stations_in_country("ch");

    for (lang, country, graubunden) in [
        ("fr", "Suisse", "Grisons"),
        ("en", "Switzerland", "Graubünden"),
        ("es", "Suiza", "Grisones"),
    ] {
        let path = format!("/{lang}/country/ch");

        let response = answer(forecasts_from(&files), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "status of {path}");
        let page = text(response).await;
        assert_eq!(
            page.matches("<li data-lat=").count(),
            298,
            "{path}: one card per Swiss station"
        );
        assert_eq!(
            page.matches("<section class=\"region\" id=\"region-ch-")
                .count(),
            23,
            "{path}: one group per canton"
        );
        for station in &swiss {
            let card = format!(
                "<a class=\"station\" href=\"/{lang}/resort/{}\">",
                station.slug
            );
            assert!(page.contains(&card), "{path} lacks: {card}");
        }
        for expected in [
            format!("<a href=\"{path}\" aria-current=\"page\">{country}</a>"),
            format!(
                "<section class=\"region\" id=\"region-ch-gr\">\n<h3 class=\"moyen\">\
                 <svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-region\"/></svg>\
                 {graubunden}<span>"
            ),
        ] {
            assert!(page.contains(&expected), "{path} lacks: {expected}");
        }
    }
}

// Each Swiss station has its page in every language, which leads back to the page of
// Switzerland, even before a forecast pass or a domain file knows the station.
#[tokio::test]
async fn switzerland_station_pages_answer_in_every_language() {
    for station in stations_in_country("ch") {
        for lang in ["fr", "en", "es"] {
            let path = format!("/{lang}/resort/{}", station.slug);

            let response = answer(router_with(offline()), &path).await;

            assert_eq!(response.status(), StatusCode::OK, "status of {path}");
            let page = text(response).await;
            let name = format!("<h1 class=\"mot\">{}</h1>", escaped(&station.nom));
            assert!(page.contains(&name), "{path} lacks: {name}");
            let back = format!("<a class=\"retour\" href=\"/{lang}/country/ch\">");
            assert!(page.contains(&back), "{path} lacks: {back}");
        }
    }
}

// Issue #94: the slugs of the ski areas left out of the catalogue by the exclusions of the
// generator, and the long slugs replaced before they became public, lead nowhere.
#[tokio::test]
async fn excluded_and_replaced_swiss_slugs_have_no_page() {
    for slug in [
        "grindelwald-mannlichen-schlittelpiste",
        "les-pleiades-ch",
        "oberwil-rossberg",
        "pradaschier",
        "4-vallees-verbier-la-tzoumaz-nendaz-veysonnaz-thyon",
        "grindelwald-wengen-kleine-scheidegg-mannlichen",
        "schonried-saanenmoser-zweisimmen-st-stephan",
    ] {
        let path = format!("/en/resort/{slug}");

        let response = answer(router_with(offline()), &path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
    }
}

/// Classes and ids of the blocks a country page no longer has (issue #137): the card of the
/// day, the measure toggle and the day tabs.
const REMOVED_COUNTRY_BLOCKS: [&str; 6] = [
    "class=\"fiche\"",
    "class=\"jour\"",
    "id=\"detail\"",
    "class=\"reglages\"",
    "class=\"filtres\"",
    "class=\"onglets\"",
];

// Issue #137: in every language, with and without a stored forecast, a country page shows today
// only: its figures, its ribbon, its resorts and its map, without the card of the day, the
// measure toggle or the day tabs.
#[tokio::test]
async fn country_page_shows_today_only_in_every_language_with_and_without_a_forecast() {
    let stored = files_answering(ONE_STATION);
    let french = stations_in_country("fr");

    for (forecasts, with_forecast) in [(stored, true), (ForecastFiles::Nowhere, false)] {
        for (lang, sorted, map) in [
            ("fr", "neige fraîche, mardi", "Carte indisponible."),
            ("en", "fresh snow, Tuesday", "Map unavailable."),
            ("es", "nieve nueva, martes", "Mapa no disponible."),
        ] {
            let path = format!("/{lang}/country/fr");

            let response = answer(forecasts_from(&forecasts), &path).await;

            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let page = text(response).await;
            for block in REMOVED_COUNTRY_BLOCKS {
                assert!(!page.contains(block), "{path} still holds {block}");
            }
            assert!(
                !page.contains(&format!("{path}/")),
                "{path} links to a view of another measure or day"
            );
            assert!(page.contains("<div class=\"stats\">"), "{path}");
            assert!(page.contains("<section id=\"map\""), "{path}");
            assert_eq!(
                page.matches("<div class=\"page ruban\">").count(),
                1,
                "{path}"
            );
            assert_eq!(
                page.matches("<div").count(),
                page.matches("</div>").count(),
                "{path}: an element is left open"
            );
            if with_forecast {
                assert_eq!(
                    page.matches("<li data-lat=").count(),
                    french.len(),
                    "{path}: one card per resort"
                );
                assert!(
                    page.contains("<span class=\"bis\" aria-hidden=\"true\">"),
                    "{path}"
                );
                assert!(
                    page.contains(&format!("data-sorted=\"{sorted}\"")),
                    "{path}"
                );
                assert!(!page.contains("role=\"alert\""), "{path}");
            } else {
                assert!(page.contains("<div class=\"defile\"></div>"), "{path}");
                assert!(page.contains("<div role=\"alert\">"), "{path}");
                assert!(
                    page.contains(&format!("<div class=\"carte\" id=\"carte\">{map}</div>")),
                    "{path}"
                );
            }
        }
    }
}

// Issue #137: the views of a country of before lead for good to its page, in the language of
// their path, whatever their measure and their day. The address is the one of the catalogue,
// never a segment of the path.
#[tokio::test]
async fn country_views_redirect_for_good_to_the_page_of_the_country() {
    let endpoint = files_answering(ONE_STATION);

    for (path, address) in [
        ("/fr/country/fr/fresh", "/fr/country/fr"),
        ("/fr/country/fr/fresh/0", "/fr/country/fr"),
        ("/fr/country/FR/fresh", "/fr/country/fr"),
        ("/en/country/fr/ground", "/en/country/fr"),
        ("/es/country/Es/ground/2", "/es/country/es"),
        ("/fr/country/fr/ground/6", "/fr/country/fr"),
        ("/fr/country/fr/wind", "/fr/country/fr"),
        ("/fr/country/fr/Ground", "/fr/country/fr"),
        ("/en/country/fr/sol", "/en/country/fr"),
        ("/fr/country/fr/ground/7", "/fr/country/fr"),
        ("/fr/country/fr/ground/01", "/fr/country/fr"),
        ("/fr/country/fr/ground/demain", "/fr/country/fr"),
        ("/en/country/ch/%3Cscript%3E/1", "/en/country/ch"),
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT, "{path}");
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(address),
            "{path}"
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_DAY),
            "{path}"
        );
        assert_security_headers(response.headers(), path);
        // The page it leads to is the one page of the country, which never redirects again.
        let status = answer(forecasts_from(&endpoint), address).await.status();
        assert_eq!(status, StatusCode::OK, "{path} leads to {address}");
    }
}

// A query string names no view: the page is the one of the path.
#[tokio::test]
async fn query_string_does_not_change_a_country_page() {
    let endpoint = files_answering(ONE_STATION);

    let plain = text(answer(forecasts_from(&endpoint), "/fr/country/fr").await).await;
    let with_query = text(
        answer(
            forecasts_from(&endpoint),
            "/fr/country/fr?jour=3&mesure=sol",
        )
        .await,
    )
    .await;

    assert_eq!(plain, with_query);
}

#[tokio::test]
async fn unknown_country_or_language_gives_404() {
    let endpoint = files_answering(ONE_STATION);

    for path in [
        "/fr/country/zz",
        "/fr/country/zz/ground",
        "/fr/country/zz/ground/2",
        "/fr/country/france",
        "/de/country/fr/ground",
        "/de/country/fr/ground/2",
        "/fr/country/fr/ground/1/2",
        "/fr/resort/unknown",
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{path}"
        );
    }
}

#[tokio::test]
async fn station_page_is_written_with_its_forecast_and_its_summary() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    let response = answer(site_from(&forecasts, &summaries), "/fr/resort/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    assert_security_headers(response.headers(), "/fr/resort/gourette");
    let page = text(response).await;
    let page = without_icons(&page);
    for expected in [
        "<h1 class=\"mot\">Gourette</h1>",
        "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>",
        "<th scope=\"row\" role=\"rowheader\">mar. 15</th>\
         <td role=\"cell\" data-label=\"Ciel\">Nuages</td>\
         <td role=\"cell\" data-label=\"Maxi\">6 °C</td>",
        "<th scope=\"row\" role=\"rowheader\">lun. 21</th><td role=\"cell\" data-label=\"Ciel\"></td>",
        "<p lang=\"fr\">Gourette (en occitan béarnais : Goreta) est une station de sports d&#39;hiver",
        "<a href=\"https://fr.wikipedia.org/wiki/Gourette\" hreflang=\"fr\">Source : Wikipédia, \
         « Gourette » (CC BY-SA)</a>",
        "data-slug=\"gourette\" data-lat=\"42.958\" data-lon=\"-0.333\"",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    assert_eq!(page.matches("scope=\"row\"").count(), 7, "one row per day");
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "one request to Wikipedia");
    assert_eq!(calls[0].fields["gsrsearch"], "Gourette station de ski");
    assert_eq!(calls[0].user_agent.as_deref(), Some(USER_AGENT));
}

#[tokio::test]
async fn station_without_an_article_has_a_whole_page_that_says_so() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_NO_RESULT).await;

    let response = answer(site_from(&forecasts, &summaries), "/fr/resort/gourette").await;

    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE),
        "no article is an answer, not a failure"
    );
    let page = text(response).await;
    let page = without_icons(&page);
    assert!(page.contains("<p>Description indisponible.</p>"));
    assert!(page.contains("<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>"));
}

// Issue #128: under its name, the page says where the resort is; next to its text, the photo
// of its article with its credit; under them, the resorts nearest to it.
#[tokio::test]
async fn station_page_shows_its_region_its_photo_and_its_nearby_resorts() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE_PHOTO).await;
    let (photos, photo_calls) = wikipedia_stand_in(StatusCode::OK, COMMONS_GOURETTE).await;

    let response = answer(
        site_with_photos(&forecasts, &summaries, &photos),
        "/fr/resort/gourette",
    )
    .await;

    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    let page = text(response).await;
    assert_eq!(calls_of(&photo_calls).len(), 1, "one request to Commons");
    let icons = icon_names(&page);
    for icon in ["region", "photo", "voisines"] {
        assert!(icons.iter().any(|name| name == icon), "no {icon} icon");
    }
    let page = without_icons(&page);
    for expected in [
        "<h1 class=\"mot\">Gourette</h1>\n<p class=\"lieu\">France · \
         <a href=\"/fr/country/fr#region-fr-64\">Pyrénées-Atlantiques</a></p>"
            .to_owned(),
        format!(
            "<figure class=\"photo\"><img src=\"{GOURETTE_PHOTO}\" width=\"500\" height=\"338\" \
             loading=\"lazy\" alt=\"Image de l’article Wikipédia « Gourette »\">"
        ),
        "<figcaption class=\"note\">Photo : Myrabella, \
         <a href=\"https://creativecommons.org/licenses/by-sa/3.0\">CC BY-SA 3.0</a>, \
         <a href=\"https://commons.wikimedia.org/wiki/File:Cirque_de_Gourette_Pic_de_Ger.jpg\">\
         Wikimedia Commons</a></figcaption></figure>"
            .to_owned(),
        "<h3 class=\"voisines-titre\">Stations voisines</h3>".to_owned(),
        "<p class=\"note\">Distances à vol d’oiseau.</p>".to_owned(),
    ] {
        assert!(
            page.contains(&expected),
            "the station page lacks: {expected}"
        );
    }
    assert!(
        !page.contains("hors de la liste"),
        "Gourette leaves out no part"
    );
    let nearby = page
        .split_once("<ul class=\"voisines\">")
        .and_then(|(_, rest)| rest.split_once("</ul>"))
        .map(|(list, _)| list)
        .expect("should list the nearby resorts");
    assert_eq!(
        nearby.matches("<li><a href=\"/fr/resort/").count(),
        5,
        "{nearby}"
    );
    assert_eq!(nearby.matches(" km</b></li>").count(), 5, "{nearby}");
    assert!(!nearby.contains("/fr/resort/gourette\""), "{nearby}");
    // The region links to its group on the page of the country.
    let country = text(answer(forecasts_from(&forecasts), "/fr/country/fr").await).await;
    assert!(country.contains("<section class=\"region\" id=\"region-fr-64\">"));
}

// The parts of its own ski area the list leaves out are named under it, in the language of the
// page: GrandValira on the page of Canaro, Méribel on the page of Les Trois Vallées.
#[tokio::test]
async fn station_page_names_the_parts_of_its_ski_area_it_leaves_out() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_NO_RESULT).await;

    for (path, note) in [
        (
            "/fr/resort/canaro",
            "<p class=\"note\">Distances à vol d’oiseau. \
             Du même domaine skiable, hors de la liste : GrandValira.</p>",
        ),
        (
            "/en/resort/les-trois-vallees",
            "<p class=\"note\">Distances as the crow flies. \
             Same ski area, left out of the list: Méribel.</p>",
        ),
        (
            "/es/resort/grandvalira",
            "<p class=\"note\">Distancias en línea recta. \
             Del mismo dominio esquiable, fuera de la lista: Canaro.</p>",
        ),
    ] {
        let page = text(answer(site_from(&forecasts, &summaries), path).await).await;

        assert!(page.contains(note), "{path} lacks: {note}");
    }
}

// The page in English names the country and the region in English, and its resorts link to
// their pages in English.
#[tokio::test]
async fn station_page_writes_its_region_and_its_nearby_resorts_in_its_language() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_NO_RESULT).await;

    for (path, region, link) in [
        (
            "/en/resort/gourette",
            "<p class=\"lieu\">France · <a href=\"/en/country/fr#region-fr-64\">\
             Pyrénées-Atlantiques</a></p>",
            "<li><a href=\"/en/resort/",
        ),
        (
            "/es/resort/gourette",
            "<p class=\"lieu\">Francia · <a href=\"/es/country/fr#region-fr-64\">\
             Pirineos Atlánticos</a></p>",
            "<li><a href=\"/es/resort/",
        ),
    ] {
        let response = answer(site_from(&forecasts, &summaries), path).await;
        let page = without_icons(&text(response).await);

        assert!(page.contains(region), "{path} lacks: {region}");
        assert_eq!(page.matches(link).count(), 5, "{path}");
        assert!(!page.contains("class=\"photo\""), "{path} shows a photo");
    }
}

// A failure of Commons leaves the page without the photo, and out of the caches, so the photo
// shows at the next request.
#[tokio::test]
async fn station_page_without_its_photo_because_commons_failed_is_never_kept() {
    let forecasts = files_answering(ONE_STATION);
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE_PHOTO).await;

    let response = answer(
        site_with_photos(&forecasts, &summaries, NOWHERE),
        "/fr/resort/gourette",
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_NONE)
    );
    let page = text(response).await;
    assert!(
        page.contains("Gourette (en occitan béarnais"),
        "the text is shown"
    );
    assert!(!page.contains("class=\"photo\""), "a photo is shown");
}

// No forecast stored, before the first pass or in a format the site does not read: every page
// still answers with its frame and says so, and is never kept.
#[tokio::test]
async fn pages_answer_with_their_frame_when_no_forecast_is_stored() {
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    for endpoint in [ForecastFiles::Nowhere, unreadable_files()] {
        for (path, kept) in [
            ("/fr/", "<h2 class=\"grand\">Choisir un pays.</h2>"),
            (
                "/fr/country/fr",
                "<h1 class=\"accroche\">France : le bulletin neige",
            ),
            (
                "/fr/country/es",
                "<div class=\"carte\" id=\"carte\">Carte indisponible.</div>",
            ),
            (
                "/fr/resort/gourette",
                "Source : Wikipédia, « Gourette » (CC BY-SA)",
            ),
        ] {
            let response = answer(site_from(&endpoint, &summaries), path).await;

            assert_eq!(response.status(), StatusCode::OK, "status of {path}");
            assert_eq!(
                header_value(&response, header::CACHE_CONTROL),
                Some(CACHE_NONE),
                "a page without its forecast is kept: {path}"
            );
            assert_security_headers(response.headers(), path);
            let page = text(response).await;
            let page = without_icons(&page);
            for expected in [
                "<div role=\"alert\"><p>Prévisions indisponibles</p>\
                 <p>Le chargement a échoué. Réessayez dans un instant.</p></div>",
                "<a class=\"bouton clair\" href=\"\">Réessayer</a>",
                kept,
            ] {
                assert!(page.contains(expected), "{path} lacks: {expected}");
            }
        }
    }
}

// Wikipedia down: the station page keeps its forecast, says that the description is
// unavailable, and is never kept.
#[tokio::test]
async fn station_page_keeps_its_forecast_when_wikipedia_fails() {
    let forecasts = files_answering(ONE_STATION);
    let (failing, _) = wikipedia_stand_in(StatusCode::SERVICE_UNAVAILABLE, "").await;
    let (unreadable, _) = wikipedia_stand_in(StatusCode::OK, "<html>not JSON</html>").await;

    for endpoint in [failing, unreadable, NOWHERE.to_owned()] {
        let response = answer(site_from(&forecasts, &endpoint), "/fr/resort/gourette").await;

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "a page without its summary is kept"
        );
        let page = text(response).await;
        let page = without_icons(&page);
        assert!(page.contains("<p>Description indisponible.</p>"));
        assert!(page.contains("<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>"));
        assert!(!page.contains("role=\"alert\""), "the forecast is there");
    }
}

// A page waits a few seconds at most for a service that does not answer.
#[tokio::test]
async fn page_does_not_wait_long_for_a_service_that_hangs() {
    let hanging = Router::new().fallback(|| async {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        StatusCode::OK
    });
    let endpoint = serve(hanging, "/").await;
    let started = std::time::Instant::now();

    let response = answer(
        site_from(&ForecastFiles::Nowhere, &endpoint),
        "/fr/resort/gourette",
    )
    .await;

    assert!(
        started.elapsed() < std::time::Duration::from_secs(8),
        "the page waited {:?}",
        started.elapsed()
    );
    assert_eq!(response.status(), StatusCode::OK);
    let page = text(response).await;
    let page = without_icons(&page);
    assert!(page.contains("<p>Prévisions indisponibles</p>"));
    assert!(page.contains("<p>Description indisponible.</p>"));
}

/// A Carto style cut to what the relay reads: its sources, and layers the relay must keep.
const CARTO_STYLE: &str = r#"{"version": 8,
    "sources": {"carto": {"type": "vector", "url": "https://tiles.example/carto.json"}},
    "layers": [{"id": "background", "type": "background"},
        {"id": "place", "type": "symbol", "source": "carto"}]}"#;

/// Serves a stand-in for the Carto style, which answers `status` and `body`. Returns its
/// endpoint and the calls it gets.
async fn carto_stand_in(status: StatusCode, body: &'static str) -> (String, Calls) {
    let calls = Calls::default();
    let received = Arc::clone(&calls);
    let answer = move |headers: HeaderMap, RawQuery(query): RawQuery| {
        record(&received, &headers, decoded(&query.unwrap_or_default()));
        async move { (status, [(header::CONTENT_TYPE, "application/json")], body) }
    };
    let stand_in = Router::new().route("/style.json", get(answer));
    (serve(stand_in, "/style.json").await, calls)
}

/// The router with its map style asked at `endpoint` with these two keys, and no other service.
fn style_from(endpoint: &str, carto_key: &str, maptiler_key: &str) -> Router {
    router_with(Upstream {
        style_endpoint: endpoint.to_owned(),
        carto_key: carto_key.to_owned(),
        maptiler_key: maptiler_key.to_owned(),
        ..offline()
    })
}

#[tokio::test]
async fn map_style_with_a_maptiler_key_holds_the_satellite_source() {
    let (endpoint, calls) = carto_stand_in(StatusCode::OK, CARTO_STYLE).await;

    let response = answer(
        style_from(&endpoint, "carto-secret", "maptiler-public"),
        "/map/style.json",
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_security_headers(response.headers(), "/map/style.json");
    let body = text(response).await;
    assert!(
        !body.contains("carto-secret"),
        "the Carto key left the server"
    );
    let style: Value = serde_json::from_str(&body).expect("should be JSON");
    let satellite = &style["sources"]["satellite"];
    assert_eq!(satellite["type"], "raster");
    assert_eq!(
        satellite["tiles"],
        serde_json::json!([
            "https://api.maptiler.com/tiles/satellite-v2/{z}/{x}/{y}.jpg?key=maptiler-public"
        ])
    );
    assert_eq!(satellite["tileSize"], 512);
    assert_eq!(satellite["maxzoom"], 22);
    let attribution = satellite["attribution"]
        .as_str()
        .expect("should credit the imagery");
    for credit in [
        "href=\"https://www.maptiler.com/copyright/\"",
        "&copy; MapTiler",
        "href=\"https://www.openstreetmap.org/copyright\"",
        "&copy; OpenStreetMap contributors",
    ] {
        assert!(attribution.contains(credit), "the credit lacks {credit}");
    }
    // The rest of the Carto style is relayed, and the imagery is no layer of its own yet.
    let carto: Value = serde_json::from_str(CARTO_STYLE).expect("should be JSON");
    assert_eq!(style["sources"]["carto"], carto["sources"]["carto"]);
    assert_eq!(style["layers"], carto["layers"]);
    // Carto alone receives the Carto key, and never the MapTiler key.
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "calls to Carto");
    assert_eq!(
        calls[0].fields,
        BTreeMap::from([("key".to_owned(), "carto-secret".to_owned())])
    );
}

#[tokio::test]
async fn map_style_without_a_maptiler_key_is_the_carto_style_as_it_came() {
    let (endpoint, calls) = carto_stand_in(StatusCode::OK, CARTO_STYLE).await;

    let response = answer(style_from(&endpoint, "", ""), "/map/style.json").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    let body = text(response).await;
    assert_eq!(body, CARTO_STYLE, "the style is relayed byte for byte");
    assert!(
        !body.contains("satellite"),
        "a satellite source without a key"
    );
    assert!(!body.contains("maptiler"), "the style names MapTiler");
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "calls to Carto");
    assert!(calls[0].fields.is_empty(), "no key parameter without a key");
}

#[tokio::test]
async fn map_style_that_cannot_hold_the_satellite_source_gives_a_502_that_is_never_stored() {
    for body in ["<html>not a style</html>", r#"{"version": 8}"#] {
        let (endpoint, _) = carto_stand_in(StatusCode::OK, body).await;

        let response = answer(
            style_from(&endpoint, "", "maptiler-public"),
            "/map/style.json",
        )
        .await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{body}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{body}"
        );
    }
}

#[tokio::test]
async fn carto_failure_gives_a_502_that_is_never_stored() {
    let (endpoint, _) = carto_stand_in(StatusCode::SERVICE_UNAVAILABLE, "").await;

    let response = answer(
        style_from(&endpoint, "carto-secret", "maptiler-public"),
        "/map/style.json",
    )
    .await;

    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_NONE)
    );
    assert_security_headers(response.headers(), "/map/style.json");
}

/// Every old address of the site with an example of it and the address of today the example
/// leads to. `every_old_address_redirects_for_good_to_its_address_of_today` fails when a route
/// of [`crate::legacy::routes`] has no line here.
const OLD_ADDRESSES: [(&str, &str, &str); 9] = [
    ("/a-propos", "/a-propos", "/fr/about"),
    ("/pays/{code}", "/pays/fr", "/fr/country/fr"),
    ("/pays/{code}/{measure}", "/pays/fr/sol", "/fr/country/fr"),
    (
        "/pays/{code}/{measure}/{day}",
        "/pays/es/fraiche/3",
        "/fr/country/es",
    ),
    (
        "/station/{slug}",
        "/station/gourette",
        "/fr/resort/gourette",
    ),
    (
        "/api/meteo/{slug}",
        "/api/meteo/gourette",
        "/api/forecast/gourette",
    ),
    (
        "/api/pistes/{slug}",
        "/api/pistes/gourette",
        "/api/domain/gourette",
    ),
    (
        "/api/resume/{slug}",
        "/api/resume/gourette",
        "/api/summary/gourette",
    ),
    ("/commun.js", "/commun.js", "/common.js"),
];

/// Asserts that `path` answers a permanent redirect to `address`, kept a day.
async fn assert_moved(path: &str, address: &str) {
    let response = answer(router_with(offline()), path).await;

    assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT, "{path}");
    assert_eq!(
        header_value(&response, header::LOCATION),
        Some(address),
        "{path}"
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY),
        "{path}"
    );
    assert_eq!(header_value(&response, header::VARY), None, "{path}");
    assert_security_headers(response.headers(), path);
}

#[tokio::test]
async fn every_old_address_redirects_for_good_to_its_address_of_today() {
    let served: Vec<&str> = crate::legacy::routes()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    let listed: Vec<&str> = OLD_ADDRESSES.iter().map(|(route, _, _)| *route).collect();
    assert_eq!(served, listed, "an old route has no address of today here");

    for (_, path, address) in OLD_ADDRESSES {
        assert_moved(path, address).await;
        // The address of today is a route of the site: it never redirects again, and it only
        // fails for the service this router cannot reach or the forecast it has not stored.
        let status = answer(router_with(offline()), address).await.status();
        assert!(
            [
                StatusCode::OK,
                StatusCode::BAD_GATEWAY,
                StatusCode::SERVICE_UNAVAILABLE
            ]
            .contains(&status),
            "{path} leads to {address}, which answers {status}"
        );
    }
}

// An old address leads at once to the one address of its page: never through a second redirect.
// A country page shows today only (issue #137): every old view of a country leads to its page.
#[tokio::test]
async fn old_address_in_another_writing_leads_to_the_one_address_of_its_page() {
    for (path, address) in [
        ("/pays/FR", "/fr/country/fr"),
        ("/pays/fr/fraiche", "/fr/country/fr"),
        ("/pays/fr/fraiche/0", "/fr/country/fr"),
        ("/pays/FR/sol/0", "/fr/country/fr"),
        ("/pays/fr/sol/6", "/fr/country/fr"),
        ("/station/1", "/fr/resort/gourette"),
    ] {
        assert_moved(path, address).await;
    }
}

// An old address that named nothing is still not found: no redirect to a page that is not.
#[tokio::test]
async fn old_address_of_nothing_is_not_found() {
    for path in [
        "/pays/zz",
        "/pays/fr/vent",
        "/pays/fr/ground",
        "/pays/fr/sol/7",
        "/pays/fr/sol/demain",
        "/station/nowhere",
        "/station/99",
        "/api/meteo/nowhere",
        "/api/pistes/nowhere",
        "/api/resume/nowhere",
        "/a-propos/autre",
        "/pays",
        "/station",
    ] {
        let response = answer(router_with(offline()), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

/// Answer of the offline router to a GET on / with the `Accept-Language` header `accepted`.
async fn root_answer(accepted: Option<&str>) -> Response {
    let mut request = Request::builder()
        .uri("/")
        .header(header::HOST, "ubac.example");
    if let Some(accepted) = accepted {
        request = request.header(header::ACCEPT_LANGUAGE, accepted);
    }
    router_with(offline())
        .oneshot(
            request
                .body(Body::empty())
                .expect("should build the request"),
        )
        .await
        .expect("should answer the request")
}

#[tokio::test]
async fn root_redirects_to_the_language_the_browser_asks_for() {
    for (accepted, address) in [
        (None, "/fr/"),
        (Some(""), "/fr/"),
        (Some("fr-FR,fr;q=0.9,en;q=0.8"), "/fr/"),
        (Some("en-GB,en;q=0.9"), "/en/"),
        (Some("en-US"), "/en/"),
        (Some("es-ES,es;q=0.9,en;q=0.8"), "/es/"),
        (Some("es-419"), "/es/"),
        (Some("de-DE,de;q=0.9,es;q=0.6,en;q=0.7"), "/en/"),
        (Some("de-DE,de;q=0.9"), "/fr/"),
        (Some("en;q=0,es"), "/es/"),
        (Some("*"), "/fr/"),
        (Some("not a header ;;; q=x"), "/fr/"),
    ] {
        let response = root_answer(accepted).await;

        assert_eq!(
            response.status(),
            StatusCode::TEMPORARY_REDIRECT,
            "{accepted:?}"
        );
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(address),
            "{accepted:?}"
        );
        // The answer depends on the header and says so; it is never stored.
        assert_eq!(
            header_value(&response, header::VARY),
            Some("Accept-Language"),
            "{accepted:?}"
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{accepted:?}"
        );
        assert_security_headers(response.headers(), "/");
    }
}

// The language is in the path of every other answer: none depends on `Accept-Language`.
#[tokio::test]
async fn only_the_root_varies_on_the_language_of_the_browser() {
    for path in [
        "/fr/",
        "/en/",
        "/es/about",
        "/en/country/fr",
        "/es/resort/gourette",
        "/fr",
        "/api/domain/gourette",
        "/style.css",
        "/common.js",
        "/a-propos",
        "/de/",
    ] {
        let request = Request::builder()
            .uri(path)
            .header(header::HOST, "ubac.example")
            .header(header::ACCEPT_LANGUAGE, "es")
            .body(Body::empty())
            .expect("should build the request");
        let response = router_with(offline())
            .oneshot(request)
            .await
            .expect("should answer the request");

        assert_eq!(header_value(&response, header::VARY), None, "{path}");
    }
    // The header does not change a page either: the path alone names its language.
    let request = Request::builder()
        .uri("/fr/about")
        .header(header::HOST, "ubac.example")
        .header(header::ACCEPT_LANGUAGE, "es")
        .body(Body::empty())
        .expect("should build the request");
    let page = text(
        router_with(offline())
            .oneshot(request)
            .await
            .expect("should answer the request"),
    )
    .await;
    assert!(page.contains("<html lang=\"fr\">"));
}

#[tokio::test]
async fn language_without_its_slash_redirects_and_an_unknown_one_is_not_found() {
    for lang in ["fr", "en", "es"] {
        assert_moved(&format!("/{lang}"), &format!("/{lang}/")).await;
    }
    for path in [
        "/de",
        "/de/",
        "/FR/",
        "/fra/",
        "/de/about",
        "/de/country/fr",
        "/de/country/fr/ground",
        "/de/country/fr/ground/2",
        "/de/resort/gourette",
        "/fr/pays/fr",
        "/fr/station/gourette",
        "/fr/a-propos",
        "/about",
        "/country/fr",
        "/resort/gourette",
        "/api/summary/gourette/de",
    ] {
        let response = answer(router_with(offline()), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

/// What the head of a page in each language holds: its `lang`, its Open Graph locale and the
/// locales of the two other languages.
const LOCALES: [(&str, &str, [&str; 2]); 3] = [
    ("fr", "fr_FR", ["en_GB", "es_ES"]),
    ("en", "en_GB", ["fr_FR", "es_ES"]),
    ("es", "es_ES", ["fr_FR", "en_GB"]),
];

// The four pages in the three languages: each names its language, its one canonical URL, the
// same page in every language and where a visitor of another language goes.
#[tokio::test]
async fn every_page_names_its_language_and_the_same_page_in_the_others() {
    let origin = "http://ubac.example";
    // The path after the language, the canonical one, and the x-default address.
    for (suffix, canonical, x_default) in [
        ("/", "/", "/"),
        ("/about", "/about", "/fr/about"),
        ("/country/fr", "/country/fr", "/fr/country/fr"),
        ("/map", "/map", "/fr/map"),
        ("/map/ground/2", "/map", "/fr/map"),
        (
            "/resort/gourette",
            "/resort/gourette",
            "/fr/resort/gourette",
        ),
    ] {
        for (lang, locale, others) in LOCALES {
            let path = format!("/{lang}{suffix}");
            let response = answer(router_with(offline()), &path).await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let page = text(response).await;

            let mut expected = vec![
                format!("<html lang=\"{lang}\">"),
                format!("<link rel=\"canonical\" href=\"{origin}/{lang}{canonical}\">"),
                format!("<meta property=\"og:url\" content=\"{origin}/{lang}{canonical}\">"),
                format!("<meta property=\"og:locale\" content=\"{locale}\">"),
                format!(
                    "<link rel=\"alternate\" hreflang=\"x-default\" href=\"{origin}{x_default}\">"
                ),
            ];
            for other in others {
                expected.push(format!(
                    "<meta property=\"og:locale:alternate\" content=\"{other}\">"
                ));
            }
            for (other, _, _) in LOCALES {
                // Every version lists itself and the others, with whole URLs.
                expected.push(format!(
                    "<link rel=\"alternate\" hreflang=\"{other}\" \
                     href=\"{origin}/{other}{canonical}\">"
                ));
                // The switch keeps the visitor on the view they read, not on the canonical one.
                let current = if other == lang {
                    " aria-current=\"true\""
                } else {
                    ""
                };
                expected.push(format!(
                    "<a href=\"/{other}{suffix}\" lang=\"{other}\" hreflang=\"{other}\"{current}>"
                ));
            }
            for text in expected {
                assert!(page.contains(&text), "{path} lacks: {text}");
            }
            assert_eq!(page.matches("rel=\"alternate\"").count(), 4, "{path}");
            assert_eq!(page.matches("rel=\"canonical\"").count(), 1, "{path}");
            assert_eq!(page.matches("<nav class=\"langues\"").count(), 1, "{path}");
            // The quick switch of the band: the code of each language, its name in the title.
            assert_eq!(
                page.matches("<div class=\"langues\" role=\"group\"")
                    .count(),
                1,
                "{path}"
            );
            for (other, _, _) in LOCALES {
                let code = other.to_uppercase();
                assert!(
                    page.contains(&format!(
                        "<a href=\"/{other}{suffix}\" lang=\"{other}\" hreflang=\"{other}\" title="
                    )),
                    "{path} lacks the quick switch to {other}"
                );
                assert!(
                    page.contains(&format!(">{code}</a>")),
                    "{path} lacks {code}"
                );
            }
            // No link of the page leaves its language but the switch, and none is an old path.
            for old in [
                "href=\"/pays/",
                "href=\"/station/",
                "href=\"/a-propos",
                "commun.js",
            ] {
                assert!(!page.contains(old), "{path} still links to {old}");
            }
        }
    }
}

// The same page in two languages is two texts: nothing of one language is left in another.
#[tokio::test]
async fn pages_are_written_in_the_language_of_their_path() {
    let endpoint = files_answering(ONE_STATION);

    for (path, texts, absent) in [
        (
            "/en/",
            vec![
                "<title>Ubac: every ski resort, piste by piste</title>",
                "<p class=\"surtitre\">Today’s report</p>",
                "<a href=\"/en/country/fr\"><b>France</b>",
                "<b>Spain</b>",
                "<a href=\"/en/about\">About</a>",
                "<nav class=\"langues\" aria-label=\"Language\">",
            ],
            vec!["Bulletin du jour", "<b>Espagne</b>", "Voir"],
        ),
        (
            "/es/",
            vec![
                "<title>Ubac: todas las estaciones de esquí, pista a pista</title>",
                "<p class=\"surtitre\">Parte del día</p>",
                "<b>Francia</b>",
                "<b>España</b>",
                "<a href=\"/es/about\">Acerca de</a>",
                "<nav class=\"langues\" aria-label=\"Idioma\">",
            ],
            vec!["Bulletin du jour", "<b>Espagne</b>", "Today"],
        ),
        (
            "/en/country/fr",
            vec![
                "<title>France: snow report of the ski resorts · Ubac</title>",
                "<a href=\"/en/country/fr\" aria-current=\"page\">France</a>",
                "<a class=\"station\" href=\"/en/resort/gourette\">",
                "data-sorted=\"fresh snow, Tuesday\"",
            ],
            vec!["neige fraîche", "Neige fraîche", "stations, triées"],
        ),
        (
            "/es/country/fr",
            vec![
                "<title>Francia: parte de nieve de las estaciones de esquí · Ubac</title>",
                "<a href=\"/es/country/fr\" aria-current=\"page\">Francia</a>",
                "<a class=\"station\" href=\"/es/resort/gourette\">",
                "data-sorted=\"nieve nueva, martes\"",
            ],
            vec!["neige fraîche", "Neige fraîche", "Fresh snow"],
        ),
        (
            "/en/resort/gourette",
            vec![
                "<title>Gourette: snow and weather, top and foot of the pistes · Ubac</title>",
                "<a href=\"/en/country/fr\">France</a>",
                "<p>Description unavailable.</p>",
            ],
            vec!["Description indisponible", "Prévisions"],
        ),
        (
            "/es/about",
            vec!["<title>Ubac: acerca de, las fuentes de datos</title>"],
            vec!["À propos", "About"],
        ),
        (
            "/fr/map",
            vec![
                "<title>Ubac : la carte de toutes les stations de ski</title>",
                "<h1 class=\"moyen\">Toutes les stations, sur une carte.</h1>",
                "Neige fraîche de chaque station, mardi.",
                "<a class=\"station\" href=\"/fr/resort/gourette\">",
                "Près de moi</button>",
                "Fermer</button>",
            ],
            vec!["Every resort", "Todas las"],
        ),
        (
            "/en/map/ground",
            vec![
                "<title>Ubac: the map of every ski resort</title>",
                "<h1 class=\"moyen\">Every resort, on one map.</h1>",
                "Snow depth of each resort, Tuesday.",
                "<a class=\"station\" href=\"/en/resort/gourette\">",
                "<a href=\"/en/map/ground/1\">",
                "Near me</button>",
                "Close</button>",
                "Tue 15",
            ],
            vec!["Toutes les stations", "Neige fraîche", "mar. 15"],
        ),
        (
            "/es/map/fresh/1",
            vec![
                "<title>Ubac: el mapa de todas las estaciones de esquí</title>",
                "<h1 class=\"moyen\">Todas las estaciones, en un mapa.</h1>",
                "<a class=\"station\" href=\"/es/resort/gourette\">",
                "<a href=\"/es/map/ground/1\">",
                "Cerca de mí</button>",
                "Cerrar</button>",
            ],
            vec!["Toutes les stations", "Every resort", "Near me"],
        ),
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let page = text(response).await;

        for text in texts {
            assert!(page.contains(text), "{path} lacks: {text}");
        }
        for text in absent {
            assert!(!page.contains(text), "{path} holds: {text}");
        }
    }
}

/// Real answers of the English and the Spanish Wikipedia to the search for Gourette, recorded
/// on 2026-12-17.
const WIKIPEDIA_GOURETTE_EN: &str = include_str!("../tests/fixtures/wikipedia-gourette-en.json");
const WIKIPEDIA_GOURETTE_ES: &str = include_str!("../tests/fixtures/wikipedia-gourette-es.json");

/// Serves a stand-in for the Wikipedia of each language, as the real ones are apart by their
/// host: here by the first segment of the path, which the endpoint names `{lang}`. `answers`
/// gives the body of a language; a language without one finds no article. Returns the endpoint
/// and the languages asked, in the order of the requests.
async fn wikipedias_stand_in(
    answers: &'static [(&'static str, &'static str)],
) -> (String, Queries) {
    let asked = Queries::default();
    let received = Arc::clone(&asked);
    let answer = move |axum::extract::Path(lang): axum::extract::Path<String>| {
        let body = answers
            .iter()
            .find(|(language, _)| *language == lang)
            .map_or(WIKIPEDIA_NO_RESULT, |(_, body)| body);
        received
            .lock()
            .expect("should lock the languages")
            .push(lang);
        async move { ([(header::CONTENT_TYPE, "application/json")], body) }
    };
    let stand_in = Router::new().route("/{lang}/w/api.php", get(answer));
    (serve(stand_in, "/{lang}/w/api.php").await, asked)
}

#[tokio::test]
async fn summary_comes_from_the_wikipedia_of_the_language_asked() {
    static EVERY: [(&str, &str); 3] = [
        ("fr", WIKIPEDIA_GOURETTE),
        ("en", WIKIPEDIA_GOURETTE_EN),
        ("es", WIKIPEDIA_GOURETTE_ES),
    ];
    let (endpoint, asked) = wikipedias_stand_in(&EVERY).await;

    for (path, lang, start) in [
        (
            "/api/summary/gourette",
            "fr",
            "Gourette (en occitan béarnais",
        ),
        (
            "/api/summary/gourette/fr",
            "fr",
            "Gourette (en occitan béarnais",
        ),
        ("/api/summary/gourette/en", "en", "Gourette (French: "),
        ("/api/summary/gourette/es", "es", "Gourette (en occitano"),
    ] {
        let response = answer(summaries_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_WEEK),
            "{path}"
        );
        let summary = json(response).await;
        assert_eq!(summary["lang"], lang, "{path}");
        assert_eq!(
            summary["url"],
            format!("https://{lang}.wikipedia.org/wiki/Gourette"),
            "{path}"
        );
        let extract = summary["extract"].as_str().expect("should hold a text");
        assert!(extract.starts_with(start), "{path}: {extract}");
    }
    assert_eq!(
        received(&asked),
        ["fr", "fr", "en", "es"],
        "one request each"
    );
}

#[tokio::test]
async fn station_page_shows_the_summary_of_its_language() {
    static EVERY: [(&str, &str); 3] = [
        ("fr", WIKIPEDIA_GOURETTE),
        ("en", WIKIPEDIA_GOURETTE_EN),
        ("es", WIKIPEDIA_GOURETTE_ES),
    ];
    let (endpoint, _) = wikipedias_stand_in(&EVERY).await;

    for (path, texts) in [
        (
            "/en/resort/gourette",
            [
                "<p lang=\"en\">Gourette (French: ",
                "<p class=\"note\"><a href=\"https://en.wikipedia.org/wiki/Gourette\" \
                 hreflang=\"en\">Source: Wikipedia, “Gourette” (CC BY-SA)</a></p>",
            ],
        ),
        (
            "/es/resort/gourette",
            [
                "<p lang=\"es\">Gourette (en occitano",
                "<p class=\"note\"><a href=\"https://es.wikipedia.org/wiki/Gourette\" \
                 hreflang=\"es\">Fuente: Wikipedia, «Gourette» (CC BY-SA)</a></p>",
            ],
        ),
    ] {
        let page = text(answer(site_from(&ForecastFiles::Nowhere, &endpoint), path).await).await;

        for text in texts {
            assert!(page.contains(text), "{path} lacks: {text}");
        }
        assert!(!page.contains("Wikipedia has no article"), "{path}");
        assert!(!page.contains("Wikipedia no tiene"), "{path}");
    }
}

// Without an article in the language of the page, the text of another Wikipedia is shown and
// the page says which language it is in: a visitor is never left to guess.
#[tokio::test]
async fn station_page_labels_a_summary_in_another_language() {
    static FRENCH_ONLY: [(&str, &str); 1] = [("fr", WIKIPEDIA_GOURETTE)];
    let (endpoint, asked) = wikipedias_stand_in(&FRENCH_ONLY).await;

    let english = text(
        answer(
            site_from(&ForecastFiles::Nowhere, &endpoint),
            "/en/resort/gourette",
        )
        .await,
    )
    .await;
    let spanish = text(
        answer(
            site_from(&ForecastFiles::Nowhere, &endpoint),
            "/es/resort/gourette",
        )
        .await,
    )
    .await;
    let french = text(
        answer(
            site_from(&ForecastFiles::Nowhere, &endpoint),
            "/fr/resort/gourette",
        )
        .await,
    )
    .await;

    for (page, texts) in [
        (
            &english,
            [
                "<p lang=\"fr\">Gourette (en occitan béarnais",
                "<p class=\"note\">Text in French: Wikipedia has no article in English. \
                 <a href=\"https://fr.wikipedia.org/wiki/Gourette\" hreflang=\"fr\">\
                 Source: Wikipedia, “Gourette” (CC BY-SA)</a></p>",
            ],
        ),
        (
            &spanish,
            [
                "<p lang=\"fr\">Gourette (en occitan béarnais",
                "<p class=\"note\">Texto en francés: Wikipedia no tiene artículo en español. \
                 <a href=\"https://fr.wikipedia.org/wiki/Gourette\" hreflang=\"fr\">\
                 Fuente: Wikipedia, «Gourette» (CC BY-SA)</a></p>",
            ],
        ),
        (
            &french,
            [
                "<p lang=\"fr\">Gourette (en occitan béarnais",
                "<p class=\"note\"><a href=\"https://fr.wikipedia.org/wiki/Gourette\" \
                 hreflang=\"fr\">Source : Wikipédia, « Gourette » (CC BY-SA)</a></p>",
            ],
        ),
    ] {
        for text in texts {
            assert!(page.contains(text), "the station page lacks: {text}");
        }
    }
    // Each page asks its own Wikipedia first, then the one of the country of the station.
    assert_eq!(received(&asked), ["en", "fr", "es", "fr", "fr"]);
    // The summary route says the language of the text it found.
    let summary = json(answer(summaries_from(&endpoint), "/api/summary/gourette/en").await).await;
    assert_eq!(summary["lang"], "fr");
}

// A Wikipedia that fails is not "no article": the page does not fall back to another language
// because of an error, it says that the description is unavailable and is not stored.
#[tokio::test]
async fn failing_wikipedia_does_not_lead_to_another_language() {
    let (endpoint, calls) = wikipedia_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "").await;

    let response = answer(
        site_from(&ForecastFiles::Nowhere, &endpoint),
        "/en/resort/gourette",
    )
    .await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_NONE)
    );
    assert!(
        text(response)
            .await
            .contains("<p>Description unavailable.</p>")
    );
    assert_eq!(calls_of(&calls).len(), 1, "one request, no other language");
}

// An answer of the wrong Wikipedia is refused: a page in English never links to another host
// than en.wikipedia.org for a text it calls English.
#[tokio::test]
async fn summary_of_another_host_than_the_wikipedia_asked_is_refused() {
    let (endpoint, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    let response = answer(summaries_from(&endpoint), "/api/summary/gourette/en").await;
    let summary = json(response).await;

    // The stand-in gives the French article to every language: only the French request keeps it.
    assert_eq!(summary["lang"], "fr");
    assert_eq!(summary["url"], "https://fr.wikipedia.org/wiki/Gourette");
}

// The map of every station is written from the bulletins of /api/stations, as the home page
// is: one read of what the last pass stored.
#[tokio::test]
async fn map_page_is_written_with_the_forecast_of_every_station() {
    let endpoint = files_answering(ONE_STATION);

    let response = answer(forecasts_from(&endpoint), "/fr/map").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE),
        "the map is kept like a country page"
    );
    assert_security_headers_with_position(response.headers(), "/fr/map");
    let page = text(response).await;
    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/fr/map\">".to_owned(),
        "<meta property=\"og:title\" content=\"Ubac : la carte de toutes les stations de ski\">"
            .to_owned(),
        "<a href=\"/fr/map\" aria-current=\"true\"><svg class=\"icone\" aria-hidden=\"true\">\
         <use href=\"#i-flocon\"/></svg>Neige fraîche</a>"
            .to_owned(),
        "<a href=\"/fr/map\" aria-current=\"true\"><span>mar. 15</span><b>+0 cm</b></a>\
         <a href=\"/fr/map/fresh/1\"><span>mer. 16</span>"
            .to_owned(),
        format!(
            "<p id=\"compte\">{} stations, triées par neige fraîche, mardi</p>",
            STATIONS.len()
        ),
        "<script src=\"/map.js\"></script>".to_owned(),
    ] {
        assert!(page.contains(&expected), "the map page lacks: {expected}");
    }
    assert_eq!(
        page.matches("<li data-lat=").count(),
        STATIONS.len(),
        "one item per station, whatever its country"
    );
    for station in STATIONS.iter() {
        let link = format!("<a class=\"station\" href=\"/fr/resort/{}\">", station.slug);
        assert!(page.contains(&link), "the map page lacks: {link}");
    }
    let countries: Vec<&str> = STATIONS.iter().map(|s| s.pays.as_str()).collect();
    assert!(
        countries.contains(&"FR") && countries.contains(&"ES"),
        "the list holds several countries"
    );
}

// The measure and the day are in the path: a view is a page of its own, with the one canonical
// URL of the map, and a query string names no view.
#[tokio::test]
async fn map_page_of_another_measure_and_day_is_a_page_of_its_own() {
    let endpoint = files_answering(ONE_STATION);

    let default = text(answer(forecasts_from(&endpoint), "/fr/map").await).await;
    let view = text(answer(forecasts_from(&endpoint), "/fr/map/ground/2").await).await;
    let with_query =
        text(answer(forecasts_from(&endpoint), "/fr/map?measure=ground&day=2").await).await;

    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/fr/map\">",
        "<a href=\"/fr/map/fresh/2\">",
        "<a href=\"/fr/map/ground/2\" aria-current=\"true\"><span>jeu. 17</span>",
        "Neige au sol de chaque station, jeudi.",
        "data-icon=\"sol\"",
        "<a href=\"/en/map/ground/2\" lang=\"en\" hreflang=\"en\">",
    ] {
        assert!(
            view.contains(expected),
            "/fr/map/ground/2 lacks: {expected}"
        );
    }
    assert_ne!(view, default);
    assert_eq!(with_query, default, "a query string changed the map");
}

#[tokio::test]
async fn other_writing_of_a_map_view_redirects_to_its_one_address() {
    let endpoint = files_answering(ONE_STATION);

    for (path, address) in [
        ("/fr/map/fresh", "/fr/map"),
        ("/en/map/fresh/0", "/en/map"),
        ("/es/map/ground/0", "/es/map/ground"),
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT, "{path}");
        assert_eq!(
            header_value(&response, header::LOCATION),
            Some(address),
            "{path}"
        );
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_DAY),
            "{path}"
        );
        assert_security_headers(response.headers(), path);
    }
}

// The French word of the issue, /carte, was never an address: the page is /{lang}/map.
#[tokio::test]
async fn unknown_map_measure_day_or_language_gives_404() {
    let endpoint = files_answering(ONE_STATION);

    for path in [
        "/fr/map/wind",
        "/fr/map/Ground",
        "/fr/map/ground/7",
        "/fr/map/ground/01",
        "/fr/map/ground/demain",
        "/fr/map/ground/1/2",
        "/de/map",
        "/map",
        "/carte",
        "/fr/carte",
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{path}"
        );
        assert_security_headers(response.headers(), path);
    }
}

// Without a stored forecast the map still lists every station as a link, says that the forecast
// is unavailable, and is never kept.
#[tokio::test]
async fn map_page_lists_every_station_when_no_forecast_is_stored() {
    let failing = ForecastFiles::Nowhere;

    for lang in ["fr", "en", "es"] {
        let path = format!("/{lang}/map/ground/3");
        let response = answer(forecasts_from(&failing), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "a map without its forecast is kept: {path}"
        );
        assert_security_headers_with_position(response.headers(), &path);
        let page = text(response).await;
        assert!(page.contains("<div role=\"alert\">"), "{path}");
        assert!(!page.contains("class=\"reglages\""), "{path}");
        assert_eq!(
            page.matches("<li data-lat=").count(),
            STATIONS.len(),
            "{path}"
        );
        assert_eq!(page.matches("data-value=\"– cm\"").count(), STATIONS.len());
        for station in STATIONS.iter() {
            let link = format!(
                "<a class=\"station\" href=\"/{lang}/resort/{}\">",
                station.slug
            );
            assert!(page.contains(&link), "{path} lacks: {link}");
        }
    }
}

// The map is one click away from the home page, a country page and a resort page, in the
// language of each.
#[tokio::test]
async fn home_country_and_resort_pages_link_to_the_map() {
    const ICON: &str = "<svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-carte\"/></svg>";

    for (path, links) in [
        (
            "/fr/",
            vec![
                format!("<a href=\"/fr/map\">{ICON}Carte des stations</a>"),
                format!(
                    "<a class=\"bouton clair\" href=\"/fr/map\">{ICON}\
                     Voir toutes les stations sur la carte</a>"
                ),
            ],
        ),
        (
            "/en/country/fr",
            vec![
                format!("<a href=\"/en/map\">{ICON}Resort map</a>"),
                format!(
                    "<a class=\"bouton\" href=\"/en/map\">{ICON}See every resort on the map ›</a>"
                ),
            ],
        ),
        (
            "/es/country/es",
            vec![
                format!("<a href=\"/es/map\">{ICON}Mapa de estaciones</a>"),
                format!(
                    "<a class=\"bouton\" href=\"/es/map\">{ICON}\
                     Ver todas las estaciones en el mapa ›</a>"
                ),
            ],
        ),
        (
            "/en/resort/gourette",
            vec![format!("<a href=\"/en/map\">{ICON}Resort map</a>")],
        ),
    ] {
        let response = answer(router_with(offline()), path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_security_headers(response.headers(), path);
        let page = text(response).await;

        for link in links {
            assert!(page.contains(&link), "{path} lacks: {link}");
        }
    }
}

// A station of the catalogue has no embedded file: its domain is read from where the router is
// told, here a directory as on the local server.
#[tokio::test]
async fn domain_without_an_embedded_file_is_read_from_the_directory_given() {
    let directory = std::env::temp_dir().join(format!("ubac-domains-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("should create the directory");
    std::fs::write(directory.join("val-thorens.json"), r#"{"km":{},"ways":[]}"#)
        .expect("should write the file");
    let router = router_with(crate::upstream::Upstream {
        domains: crate::DomainFiles::Directory(directory.clone()),
        ..offline()
    });

    let found = answer(router.clone(), "/api/domain/val-thorens").await;
    let missing = answer(router.clone(), "/api/domain/unknown").await;
    let outside = answer(router, "/api/domain/..%2Fval-thorens").await;

    assert_eq!(found.status(), StatusCode::OK);
    assert_eq!(header_value(&found, header::CACHE_CONTROL), Some(CACHE_DAY));
    assert_eq!(text(found).await, r#"{"km":{},"ways":[]}"#);
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(outside.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&directory).expect("should remove the directory");
}

// Issue #101. A station of the catalogue holds the figures of its domain: its page shows them
// when no domain file can be read, and never those of a file kept out of the binary, which only
// the map reads. Its forecast is the one a pass stored at the ends of its pistes.
#[tokio::test]
async fn catalogue_station_shows_its_key_figures_without_its_domain_file() {
    let station = station_par_slug("abondance").expect("should be a station of the catalogue");
    let ends = Altitudes::for_station(station);
    let forecasts = parse_forecasts(BOTTOM_TOP, 2).expect("should read the answer");
    let stored = StationWeather::at(station, ends, forecasts, FETCHED_AT);
    let files = ForecastFiles::Memory(Arc::new(HashMap::from([(
        station_key("abondance"),
        stored_json(&stored),
    )])));
    // A domain file whose figures are not those of the station.
    let other = r#"{"km":{"easy":1.5},"bottom_m":1111,"top_m":2222,"lifts":3,"ways":[]}"#;
    let directory = tempfile::tempdir().expect("should create a directory");
    std::fs::write(directory.path().join("abondance.json"), other).expect("should write the file");
    let without_file = router_with(Upstream {
        forecasts: files.clone(),
        ..offline()
    });
    let beside_file = router_with(Upstream {
        forecasts: files,
        domains: crate::DomainFiles::Directory(directory.path().to_path_buf()),
        ..offline()
    });

    let page = answer(without_file.clone(), "/fr/resort/abondance").await;
    let page_beside_file = answer(beside_file.clone(), "/fr/resort/abondance").await;
    let forecast = answer(without_file, "/api/forecast/abondance").await;
    let map = answer(beside_file, "/api/domain/abondance").await;

    assert_eq!(
        ends,
        Altitudes::BottomAndTop {
            bottom: 920,
            top: 1689
        }
    );
    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(page_beside_file.status(), StatusCode::OK);
    let (page, page_beside_file) = (text(page).await, text(page_beside_file).await);
    for page in [&page, &page_beside_file] {
        for figure in [
            "<dd>920 m</dd>",
            "<dd>1\u{202f}689 m</dd>",
            "<dd>10 km</dd>",
            "<dd>9</dd>",
        ] {
            assert!(page.contains(figure), "the page lacks {figure}");
        }
        assert!(page.contains("Export OpenSkiData du 21 décembre 2026 (UTC)."));
        assert!(
            !page.contains("1\u{202f}111") && !page.contains("2\u{202f}222"),
            "a figure of the domain file"
        );
    }
    assert_eq!(forecast.status(), StatusCode::OK);
    let forecast = json(forecast).await;
    assert_eq!(forecast["levels"][0]["altitude"], 920);
    assert_eq!(forecast["levels"][1]["altitude"], 1689);
    assert_eq!(map.status(), StatusCode::OK, "the map still reads the file");
    assert_eq!(text(map).await, other);
}

/// The object a page writes in `data-messages` for its scripts, read back from the attribute.
fn script_messages(page: &str) -> Value {
    let marker = "data-messages=\"";
    let start = page
        .find(marker)
        .expect("should give its scripts their messages")
        + marker.len();
    let end = start + page[start..].find('"').expect("should close the attribute");
    let attribute = page[start..end]
        .replace("&#34;", "\"")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    serde_json::from_str(&attribute).expect("should be JSON")
}

// Each page with a map gives `common.js` every message it reads. MapLibre takes some of them
// as its own texts (the full screen button, the two-finger notice): a page that left one out
// would hand it an undefined text.
#[tokio::test]
async fn every_map_page_gives_common_js_the_messages_it_reads() {
    let read: Vec<String> = crate::assets::SCRIPT_COMMON
        .split("T.")
        .skip(1)
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect()
        })
        .collect();
    assert!(read.iter().any(|key| key == "map_fullscreen"));

    for path in ["/en/resort/gourette", "/fr/country/fr", "/es/map"] {
        let page = text(answer(router_with(offline()), path).await).await;
        let messages = script_messages(&page);
        for key in &read {
            assert!(
                messages
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|message| !message.is_empty()),
                "{path} does not give T.{key}"
            );
        }
    }
}

/// The whole URLs `sitemap` lists, in its order.
fn listed(sitemap: &str) -> Vec<&str> {
    sitemap
        .split("<loc>")
        .skip(1)
        .map(|rest| rest.split_once("</loc>").expect("should close the URL").0)
        .collect()
}

/// The addresses of the alternates `sitemap` gives its pages.
fn alternates(sitemap: &str) -> Vec<&str> {
    sitemap
        .split("<xhtml:link rel=\"alternate\" hreflang=\"")
        .skip(1)
        .map(|rest| {
            rest.split_once(" href=\"")
                .and_then(|(_, href)| href.split_once('"'))
                .expect("should give an address")
                .0
        })
        .collect()
}

// Issue #127: the sitemap is written for the site that answers it, is kept a day as the logos
// are, and carries the headers of every answer.
#[tokio::test]
async fn sitemap_is_xml_for_the_origin_of_the_request() {
    let response = answer(router_with(offline()), "/sitemap.xml").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/xml; charset=utf-8")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    assert_security_headers(response.headers(), "/sitemap.xml");
    let sitemap = text(response).await;
    assert!(sitemap.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert_eq!(listed(&sitemap)[0], "http://ubac.example/fr/");
}

// A sitemap lists whole URLs only: without a host to build them from, there is none to give.
#[tokio::test]
async fn sitemap_without_a_host_is_a_bad_request() {
    let request = Request::builder()
        .uri("/sitemap.xml")
        .body(Body::empty())
        .expect("should build the request");

    let response = router_with(offline())
        .oneshot(request)
        .await
        .expect("should answer the request");

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_security_headers(response.headers(), "/sitemap.xml without a host");
}

// Issue #127, rule 1: the sitemap lists exactly the pages the router answers, read from the same
// catalogue, whether a pass stored the forecasts or not. A country without a stored forecast
// keeps its page, which says that the forecast is unavailable.
#[tokio::test]
async fn every_page_of_the_sitemap_answers_whatever_the_stored_forecasts() {
    let origin = "http://ubac.example";
    let countries = STATIONS
        .iter()
        .map(|station| station.pays.as_str())
        .collect::<BTreeSet<_>>()
        .len();
    let slugs: BTreeSet<&str> = STATIONS
        .iter()
        .map(|station| station.slug.as_str())
        .collect();
    assert_eq!(slugs.len(), STATIONS.len(), "two stations share a slug");

    for (forecasts, store) in [
        (ForecastFiles::Nowhere, "no forecast"),
        (stored_files(), "stored forecasts"),
    ] {
        let router = forecasts_from(&forecasts);
        let sitemap = text(answer(router.clone(), "/sitemap.xml").await).await;
        let pages = listed(&sitemap);

        assert_eq!(
            pages.iter().collect::<BTreeSet<_>>().len(),
            pages.len(),
            "{store}: a page is listed twice"
        );
        assert_eq!(
            pages.len(),
            3 * (3 + countries + STATIONS.len()),
            "{store}: the home page, About, the map, each country and each station, in three \
             languages"
        );
        for station in STATIONS.iter() {
            let url = format!("{origin}/en/resort/{}", station.slug);
            assert!(pages.contains(&url.as_str()), "{store}: lacks {url}");
        }
        for page in &pages {
            let path = page
                .strip_prefix(origin)
                .expect("should be a URL of the site");

            let response = answer(router.clone(), path).await;

            assert_eq!(response.status(), StatusCode::OK, "{store}: {page}");
        }
        for href in alternates(&sitemap) {
            assert!(
                pages.contains(&href) || href == format!("{origin}/"),
                "{store}: the alternate {href} is not a page of the sitemap"
            );
        }
    }
}

// Issue #127, rule 4: Cloudflare answers /robots.txt with its Content Signals Policy while the
// site has none of its own, and would no longer give it if the site served one.
#[tokio::test]
async fn robots_txt_is_left_to_cloudflare() {
    let response = answer(router_with(offline()), "/robots.txt").await;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

// Issue #127: the preview image is the PNG the head of every page names, kept a day.
#[tokio::test]
async fn preview_image_is_the_png_every_page_names() {
    let response = answer(router_with(offline()), "/ubac-preview.png").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("image/png")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    assert_security_headers(response.headers(), "/ubac-preview.png");
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("should read the body");
    assert_eq!(bytes.as_ref(), PREVIEW_IMAGE);

    for path in [
        "/fr/",
        "/en/about",
        "/es/country/fr",
        "/fr/resort/gourette",
        "/en/map/ground",
        "/fr/search?q=gourette",
    ] {
        let page = text(answer(router_with(offline()), path).await).await;

        for tag in [
            "<meta property=\"og:image\" content=\"http://ubac.example/ubac-preview.png\">",
            "<meta property=\"og:image:width\" content=\"1200\">",
            "<meta property=\"og:image:height\" content=\"630\">",
            "<meta name=\"twitter:card\" content=\"summary_large_image\">",
        ] {
            assert!(page.contains(tag), "{path} lacks {tag}");
        }
    }
}

/// A store that holds the ratings of the SLF given and nothing else, valid from the epoch until
/// `valid_until`.
fn slf_ratings(regions: &[(&str, Option<Level>)], valid_until: Timestamp) -> ForecastFiles {
    let since_the_epoch = Timestamp(0);
    let ratings = Ratings {
        version: RATINGS_VERSION,
        fetched_at: since_the_epoch,
        regions: regions
            .iter()
            .map(|(region, level)| {
                let rating = RegionRating {
                    level: *level,
                    published: since_the_epoch,
                    valid_from: since_the_epoch,
                    valid_until,
                };
                ((*region).to_owned(), rating)
            })
            .collect(),
    };
    let text = ratings.to_json().expect("should write the ratings");
    ForecastFiles::Memory(Arc::new(HashMap::from([(Source::Slf.key(), text)])))
}

/// 2100-01-01T00:00:00Z: a bulletin valid until then is valid when the tests run.
const FAR_AHEAD: Timestamp = Timestamp(4_102_444_800_000);

// Issue #124: the page of a Swiss station shows the level of its area, with its number, its
// word, its swatch, the name of the area, the credit of the SLF and the link to the full
// bulletin, which replaces the link to Météo-France.
#[tokio::test]
async fn station_page_shows_the_avalanche_danger_of_its_area() {
    let files = slf_ratings(&[("CH-5221", Some(Level::Considerable))], FAR_AHEAD);

    for (path, word, bulletin) in [
        (
            "/fr/resort/arosa-lenzerheide",
            "Marqué",
            "https://www.slf.ch/fr/bulletin-davalanches-et-situation-nivologique/",
        ),
        (
            "/en/resort/arosa-lenzerheide",
            "Considerable",
            "https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/",
        ),
        (
            "/es/resort/arosa-lenzerheide",
            "Notable",
            "https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/",
        ),
    ] {
        let response = answer(forecasts_from(&files), path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let page = text(response).await;
        assert!(page.contains("<use href=\"#i-avalanche\"/>"), "{path}");
        assert!(page.contains("<symbol id=\"i-avalanche\""), "{path}");
        for expected in [
            "<span class=\"pastille danger-3\" aria-hidden=\"true\"></span><b>3</b> ".to_owned(),
            format!("<strong>{word}</strong>"),
            "Domleschg - Lenzerheide.".to_owned(),
            "<a href=\"https://www.slf.ch/\">WSL Institute for Snow and Avalanche Research SLF</a>, \
             CC\u{a0}BY\u{a0}4.0."
                .to_owned(),
            format!("<a href=\"{bulletin}\">"),
        ] {
            assert!(page.contains(&expected), "{path} lacks: {expected}");
        }
        assert!(!page.contains("meteofrance.com"), "{path}");
    }
}

// Issue #124: an area its service leaves out of the bulletin is not rated, never level 1; a
// bulletin past its validity, or one not stored yet, is never shown, and the page of a Swiss
// station still links to the full bulletin of the SLF. A station no source rates keeps the
// sentence that sends the reader to Météo-France.
#[tokio::test]
async fn station_page_never_shows_a_level_it_does_not_have() {
    let left_out = slf_ratings(&[("CH-4115", Some(Level::Low))], FAR_AHEAD);
    let expired = slf_ratings(&[("CH-5221", Some(Level::Low))], Timestamp(1));
    let lenzerheide = "/en/resort/arosa-lenzerheide";

    let not_rated = text(answer(forecasts_from(&left_out), lenzerheide).await).await;
    let past = text(answer(forecasts_from(&expired), lenzerheide).await).await;
    let not_stored = text(answer(forecasts_from(&ForecastFiles::Nowhere), lenzerheide).await).await;
    let elsewhere = text(answer(forecasts_from(&left_out), "/en/resort/gourette").await).await;

    assert!(not_rated.contains(
        "<span class=\"pastille danger-none\" aria-hidden=\"true\"></span><strong>Not rated</strong>"
    ));
    assert!(!not_rated.contains("danger-1"));
    for page in [&past, &not_stored] {
        assert!(!page.contains("class=\"danger"));
        assert!(page.contains(
            "Before going off-piste, read the \
             <a href=\"https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/\">\
             full avalanche bulletin</a>."
        ));
        assert!(!page.contains("meteofrance.com"));
    }
    assert!(!elsewhere.contains("class=\"danger"));
    assert!(elsewhere.contains(
        "Before going off-piste, read the <a href=\"https://meteofrance.com/meteo-montagne\">\
         Météo-France avalanche bulletin</a>."
    ));
}

// Issue #124: a store that holds what this version cannot read leaves the level out, and the
// page out of the caches, as a page that lacks its forecast. The forecast of the station is
// stored: only the ratings keep the page out.
#[tokio::test]
async fn station_page_whose_ratings_cannot_be_read_is_not_kept() {
    let station = station_par_slug("arosa-lenzerheide").expect("should be a known station");
    let altitudes = Altitudes::for_station(station);
    let forecast = parse_forecasts(STATION_DETAIL, 1)
        .expect("should read the answer")
        .remove(0);
    let forecasts = vec![forecast; altitudes.levels().len()];
    let weather = StationWeather::at(station, altitudes, forecasts, FETCHED_AT);
    let stored = |ratings: &str| {
        ForecastFiles::Memory(Arc::new(HashMap::from([
            (
                BULLETINS_KEY.to_owned(),
                stored_json(&bulletins_of_every_station()),
            ),
            (station_key(&station.slug), stored_json(&weather)),
            (Source::Slf.key(), ratings.to_owned()),
        ])))
    };
    let readable = slf_ratings(&[("CH-5221", Some(Level::Moderate))], FAR_AHEAD);
    let ForecastFiles::Memory(readable) = readable else {
        unreachable!("slf_ratings stores in memory");
    };
    let path = "/en/resort/arosa-lenzerheide";
    // No article is an answer: the summary leaves the page complete.
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_NO_RESULT).await;

    let kept = answer(
        site_from(&stored(&readable[&Source::Slf.key()]), &summaries),
        path,
    )
    .await;
    let refused = answer(site_from(&stored("\"not ratings\""), &summaries), path).await;

    assert_eq!(header_value(&kept, header::CACHE_CONTROL), Some(CACHE_SITE));
    assert_eq!(refused.status(), StatusCode::OK);
    assert_eq!(
        header_value(&refused, header::CACHE_CONTROL),
        Some(CACHE_NONE)
    );
    assert!(!text(refused).await.contains("class=\"danger"));
}

/// The stored forecasts of Gourette, with the measures a measure pass stored: post 07950 of
/// Météo-France, the one of Gourette, measured `hours_ago` hours ago.
fn files_with_measure(hours_ago: u64) -> ForecastFiles {
    let ForecastFiles::Memory(stored) = stored_files() else {
        unreachable!("the stored files of the tests are in memory");
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("should be after 1970")
        .as_millis();
    let measured_at = now - u128::from(hours_ago) * 3_600_000;
    let measures = json!({
        "version": 1,
        "networks": {
            "meteo-france": {
                "fetched_at": now,
                "readings": {"07950": {"depth_cm": 64, "measured_at": measured_at}},
            },
        },
    });
    let mut files = (*stored).clone();
    files.insert(ubac_measures::stored::KEY.to_owned(), measures.to_string());
    ForecastFiles::Memory(Arc::new(files))
}

// The snow measured near a station is on its page, beside the modelled one, with its sensor,
// its time and its source; a measure too old, or none stored, leaves the page as before
// (issue #123).
#[tokio::test]
async fn station_page_shows_the_snow_measured_near_it_while_the_measure_is_young() {
    let fresh = text(
        answer(
            forecasts_from(&files_with_measure(30)),
            "/fr/resort/gourette",
        )
        .await,
    )
    .await;
    let stale = text(
        answer(
            forecasts_from(&files_with_measure(73)),
            "/fr/resort/gourette",
        )
        .await,
    )
    .await;
    let none = text(answer(forecasts_from(&stored_files()), "/fr/resort/gourette").await).await;

    let fresh = without_icons(&fresh);
    for expected in [
        "<p class=\"surtitre\">Relevé près du domaine</p>",
        "<div><span>Neige au sol mesurée</span><b>64 cm</b></div>",
        "Gourette, 1\u{202f}590 m, à 0,9 km de la station.",
        "(UTC). Source : <a href=\"https://www.data.gouv.fr/datasets/archive-reseau-nivo-meteorologique\">Météo-France</a>.",
        "Neige naturelle relevée à un poste d’observation près du domaine, pas sur les pistes.",
        "Prévision d’un modèle Open-Meteo, pas un relevé.",
    ] {
        assert!(fresh.contains(expected), "the page lacks: {expected}");
    }
    for page in [&stale, &none] {
        assert!(
            !page.contains("Relevé près du domaine"),
            "a measure is shown"
        );
    }
    assert_eq!(
        without_icons(&stale),
        without_icons(&none),
        "a measure too old changes the page"
    );
}
