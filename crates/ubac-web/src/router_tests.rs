// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The routes through `tower::ServiceExt::oneshot`, without a socket for the router itself. The
//! routes that call Open-Meteo or Wikipedia ask a stand-in on a loopback port, which
//! answers a recorded answer and keeps what each request asked: no test here reaches another
//! host.
use crate::cache::{
    CACHE_BULLETINS, CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK,
};
use crate::forecast::{Altitudes, FetchTime, page_station_bulletin, station_forecast};
use crate::pages::tests_support::without_icons;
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
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt as _;
use ubac_core::USER_AGENT;
use ubac_core::stations::{FIRST_STATIONS, STATIONS, station_par_slug, stations_in_country};
use ubac_core::status::Timestamp;

/// Recorded answer for Gourette alone: a single object.
const ONE_STATION: &str = include_str!("../tests/fixtures/open-meteo-one-station-arome.json");

/// Queries received by a stand-in for Open-Meteo, in the order of the requests.
type Queries = Arc<Mutex<Vec<String>>>;

/// Number of locations a forecast query asks for.
/// How many requests the bulletins of `stations` stations take: Open-Meteo is asked a hundred
/// locations at most at a time.
const fn batches(stations: usize) -> usize {
    stations.div_ceil(100)
}

/// Number of locations of all of `queries` together.
fn all_locations(queries: &[String]) -> usize {
    queries.iter().map(|query| locations(query)).sum()
}

fn locations(query: &str) -> usize {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("latitude="))
        .map_or(0, |latitudes| latitudes.split(',').count())
}

/// Serves a stand-in for the Open-Meteo forecast API on a free loopback port. It answers
/// `status` and, as Open-Meteo does, one object for one location and a list for several, each
/// forecast being `forecast`. Returns its endpoint and the queries it receives.
async fn open_meteo_stand_in(status: StatusCode, forecast: &'static str) -> (String, Queries) {
    forecast_stand_in(status, move |count| {
        if count == 1 {
            forecast.to_owned()
        } else {
            format!("[{}]", vec![forecast; count].join(","))
        }
    })
    .await
}

/// Serves a stand-in for the Open-Meteo forecast API that answers `body` as it is, whatever
/// the number of locations asked: a recorded answer for several locations, or an answer that
/// does not hold the locations of the request.
async fn open_meteo_answering(body: &'static str) -> (String, Queries) {
    forecast_stand_in(StatusCode::OK, move |_| body.to_owned()).await
}

/// Serves a stand-in for the Open-Meteo forecast API on a free loopback port. It answers
/// `status` with the body `body` gives for the number of locations of the query. Returns its
/// endpoint and the queries it receives.
async fn forecast_stand_in(
    status: StatusCode,
    body: impl Fn(usize) -> String + Clone + Send + Sync + 'static,
) -> (String, Queries) {
    let queries = Queries::default();
    let received = Arc::clone(&queries);
    let answer = move |RawQuery(query): RawQuery| {
        let query = query.unwrap_or_default();
        let body = body(locations(&query));
        received
            .lock()
            .expect("should lock the queries")
            .push(query);
        async move { (status, body) }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("should bind a free loopback port");
    let address = listener
        .local_addr()
        .expect("should read the local address");
    let stand_in = Router::new().route("/v1/forecast", get(answer));
    tokio::spawn(async move { axum::serve(listener, stand_in).await });
    (format!("http://{address}/v1/forecast"), queries)
}

/// An address where nothing listens, for the services a test must not call: a call fails at
/// once and never leaves the machine.
const NOWHERE: &str = "http://127.0.0.1:1/not-called";

/// No service at all: every one is at an address where nothing listens.
fn offline() -> Upstream {
    Upstream::offline()
}

/// The router with its forecasts asked at `forecasts` and its summaries at `summaries`, as a
/// station page needs them.
fn site_from(forecasts: &str, summaries: &str) -> Router {
    router_with(Upstream {
        forecast_endpoint: forecasts.to_owned(),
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

/// The router with its forecasts asked at `endpoint`, and no other service.
fn forecasts_from(endpoint: &str) -> Router {
    router_with(Upstream {
        forecast_endpoint: endpoint.to_owned(),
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

/// Real answer of the French Wikipedia to the search for Gourette, recorded on 2026-12-15.
const WIKIPEDIA_GOURETTE: &str = include_str!("../tests/fixtures/wikipedia-gourette.json");

/// Whole answer of the French Wikipedia to a search without a result, recorded on 2026-12-15.
const WIKIPEDIA_NO_RESULT: &str = r#"{"batchcomplete":true}"#;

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

fn received(queries: &Queries) -> Vec<String> {
    queries.lock().expect("should lock the queries").clone()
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
        ("/es/country/es/ground/2", html),
        ("/en/resort/gourette", html),
        ("/fr/about", html),
        ("/fr/country/fr", html),
        ("/fr/country/fr/ground", html),
        ("/fr/country/fr/fresh/3", html),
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
        ("/maplibre-gl-5.24.2.css", "text/css; charset=utf-8"),
        ("/logo.svg", svg),
        ("/favicon.svg", svg),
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
async fn weather_of_a_known_slug_is_the_forecast_of_its_station() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    let response = answer(forecasts_from(&endpoint), "/api/forecast/gourette").await;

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
    let queries = received(&queries);
    assert_eq!(
        queries.len(),
        1,
        "one request for one station, whatever its altitudes"
    );
    assert!(
        queries[0]
            .starts_with("latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455&"),
        "the request is not for the two ends of Gourette: {}",
        queries[0]
    );
}

/// Real answer for Gourette to the station query, recorded on 2026-12-16.
const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");

// The station query is for /api/forecast/{slug} and the station page only: the bulletins keep the
// request and the seven days they had.
#[tokio::test]
async fn station_weather_holds_fourteen_days_and_the_bulletins_keep_seven() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, STATION_DETAIL).await;

    let weather = json(answer(forecasts_from(&endpoint), "/api/forecast/gourette").await).await;
    let bulletin = json(answer(forecasts_from(&endpoint), "/api/stations/fr").await).await;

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
    let queries = received(&queries);
    let french = stations_in_country("fr").len();
    assert_eq!(
        queries.len(),
        1 + batches(french),
        "one request for the station, and one for every hundred stations of the country"
    );
    assert!(queries[0].ends_with(
        "&current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
         &hourly=snow_depth,freezing_level_height\
         &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=14&timezone=auto"
    ));
    assert!(
        queries[1].ends_with(
            "&hourly=snow_depth\
             &daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
             &forecast_days=7&timezone=auto"
        ),
        "the request of the bulletins changed: {}",
        queries[1]
    );
}

/// Real answer for Gourette to the station query for two locations, the bottom (1 353 m) and the
/// top (2 455 m) of its pistes, recorded on 2026-12-17.
const BOTTOM_TOP: &str = include_str!("../tests/fixtures/open-meteo-station-bottom-top.json");

// Issue #65: the two ends of the pistes are two locations of one request, never two requests.
#[tokio::test]
async fn station_page_asks_both_ends_of_its_pistes_in_one_request() {
    let (endpoint, queries) = open_meteo_answering(BOTTOM_TOP).await;

    let response = answer(forecasts_from(&endpoint), "/fr/resort/gourette").await;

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
        "<p class=\"cumul\"><b>147 cm</b> en 7 jours, dont 46 cm lundi.</p>",
        "<td role=\"cell\" data-label=\"Neige au sol\"><span class=\"upper\">18 cm\
         <span class=\"cache\"> à 2\u{202f}455 m</span></span> <span class=\"lower\">1 cm\
         <span class=\"cache\"> à 1\u{202f}353 m</span></span></td>",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
    let queries = received(&queries);
    assert_eq!(
        queries.len(),
        1,
        "one request to Open-Meteo per station page, for both ends"
    );
    assert_eq!(locations(&queries[0]), 2);
    assert!(
        queries[0].starts_with(
            "latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455&current="
        ),
        "{}",
        queries[0]
    );
}

// Open-Meteo answers one forecast where two locations were asked: the answer is refused, never
// read as the forecast of one end or of both.
#[tokio::test]
async fn answer_with_the_wrong_number_of_locations_is_no_forecast() {
    let (endpoint, queries) = open_meteo_answering(STATION_DETAIL).await;

    let api = answer(forecasts_from(&endpoint), "/api/forecast/gourette").await;
    let page = answer(forecasts_from(&endpoint), "/fr/resort/gourette").await;

    assert_eq!(api.status(), StatusCode::BAD_GATEWAY);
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
    assert_eq!(
        received(&queries).len(),
        2,
        "one request per route, no second try"
    );
}

// A station whose domain file does not give both ends of its pistes: one location, at the
// reference altitude of `stations.json`, as before the two altitudes.
#[tokio::test]
async fn station_without_both_ends_is_asked_once_at_its_reference_altitude() {
    let (endpoint, queries) = open_meteo_answering(STATION_DETAIL).await;
    let gourette = station_par_slug("gourette").expect("should be a known station");
    let altitudes = Altitudes::new(gourette.alt, Some(1353), None);

    let levels = station_forecast(&endpoint, gourette, altitudes, None)
        .await
        .expect("should read the single forecast");

    assert_eq!(altitudes, Altitudes::Reference(1800));
    let levels = serde_json::to_value(&levels).expect("should serialize the forecasts");
    assert_eq!(levels.as_array().map(Vec::len), Some(1));
    assert_eq!(levels[0]["level"], "reference");
    assert_eq!(levels[0]["altitude"], 1800);
    assert_eq!(levels[0]["meteo"]["current"]["wind_gusts_10m"], 58.7);
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request");
    assert_eq!(
        queries[0],
        "latitude=42.958&longitude=-0.333&elevation=1800\
         &current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height\
         &hourly=snow_depth,freezing_level_height\
         &daily=weather_code,snowfall_sum,wind_speed_10m_max,wind_gusts_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=14&timezone=auto",
        "the request of a station page before its two altitudes"
    );
}

#[tokio::test]
async fn station_page_asks_open_meteo_once_for_its_detailed_forecast() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, STATION_DETAIL).await;

    let page = text(answer(forecasts_from(&endpoint), "/fr/resort/gourette").await).await;
    let page = without_icons(&page);

    for expected in [
        "<p class=\"surtitre\">En ce moment</p>",
        "<div><span>Isotherme 0 °C</span><b>2\u{202f}770 m</b></div>",
        "<p class=\"cumul\"><b>132 cm</b> en 7 jours, dont 47 cm lundi.</p>",
        "<summary>Jours 8 à 14, moins certains</summary>",
        "<strong class=\"alerte\">Vent fort</strong>",
    ] {
        assert!(
            page.contains(expected),
            "the station page lacks: {expected}"
        );
    }
    assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
    assert_eq!(
        received(&queries).len(),
        1,
        "one request to Open-Meteo per station page"
    );
}

/// 2026-12-17T09:05:00Z: the time of the clock a test dates its fetch with. 10:05 at Gourette,
/// whose recorded answers hold `"utc_offset_seconds":3600`.
const FETCHED_AT: Timestamp = Timestamp(1_797_498_300_000);

/// The clock of a test at the time of the fetch.
fn clock_at_the_fetch() -> Timestamp {
    FETCHED_AT
}

/// The clock of a test 25 minutes after [`FETCHED_AT`], while the forecast is still stored.
fn clock_later() -> Timestamp {
    Timestamp(FETCHED_AT.0 + 25 * 60 * 1000)
}

// Issue #64. The clocks are injected: no test waits. The store is the stand-in the tests have
// for the cache of the Worker, under a key only this test uses.
#[tokio::test]
async fn stored_forecast_served_later_keeps_the_time_of_its_fetch() {
    let (endpoint, queries) = open_meteo_answering(BOTTOM_TOP).await;
    let station = station_par_slug("gourette").expect("should be a known station");
    let key = Some("test://served-later/api/forecast/gourette");
    let fetched = Some(FetchTime {
        at: FETCHED_AT,
        utc_offset_seconds: 3600,
    });

    let first = page_station_bulletin(
        &endpoint,
        key,
        station,
        Altitudes::of(station),
        clock_at_the_fetch,
    )
    .await
    .expect("should fetch the forecast");
    let later = page_station_bulletin(&endpoint, key, station, Altitudes::of(station), clock_later)
        .await
        .expect("should read the stored forecast");
    // Without a key nothing is stored, as on the local server: the forecast is fetched again
    // and dated by the clock of that fetch.
    let again = page_station_bulletin(
        &endpoint,
        None,
        station,
        Altitudes::of(station),
        clock_later,
    )
    .await
    .expect("should fetch the forecast again");

    assert_eq!(first.fetched, fetched);
    assert_eq!(
        later.fetched, fetched,
        "the stored forecast took the time it was served at"
    );
    assert_eq!(later.dates, first.dates);
    assert_eq!(
        again.fetched,
        Some(FetchTime {
            at: clock_later(),
            utc_offset_seconds: 3600,
        })
    );
    assert_eq!(
        received(&queries).len(),
        2,
        "the stored forecast was asked again"
    );
}

// The page and /api/forecast/{slug} date the forecast with the clock of the router, in the zone
// the answer of Open-Meteo names.
#[tokio::test]
async fn station_page_and_its_forecast_route_carry_the_time_of_the_fetch() {
    let (endpoint, _) = open_meteo_answering(BOTTOM_TOP).await;
    let site = || {
        router_with(Upstream {
            forecast_endpoint: endpoint.clone(),
            clock: clock_at_the_fetch,
            ..offline()
        })
    };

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
    assert!(page.contains("Export OpenSkiData du 16 décembre 2026 (UTC)."));
}

#[tokio::test]
async fn unknown_slug_or_country_gives_404_without_an_upstream_call() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    for path in [
        "/api/forecast/unknown",
        "/api/forecast/Gourette",
        "/api/forecast/1",
        "/api/stations/zz",
        "/api/stations/france",
    ] {
        let response = answer(forecasts_from(&endpoint), path).await;

        assert_eq!(response.status(), StatusCode::NOT_FOUND, "status of {path}");
    }
    assert!(
        received(&queries).is_empty(),
        "Open-Meteo was asked for something unknown"
    );
}

#[tokio::test]
async fn country_bulletin_holds_the_stations_of_its_country_only() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
    let spanish = stations_in_country("es");
    assert!(
        !spanish.is_empty() && spanish.len() < STATIONS.len(),
        "the test needs stations in Spain and elsewhere"
    );

    let response = answer(forecasts_from(&endpoint), "/api/stations/ES").await;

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
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request for the whole country");
    assert_eq!(locations(&queries[0]), spanish.len());
}

#[tokio::test]
async fn bulletin_of_every_station_follows_the_order_of_the_stations() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    let response = answer(forecasts_from(&endpoint), "/api/stations").await;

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
    assert_eq!(received(&queries).len(), batches(STATIONS.len()));
}

#[tokio::test]
async fn forecast_answers_carry_the_security_headers_on_success_and_on_failure() {
    let (working, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
    let (failing, _) = open_meteo_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "{}").await;

    for (endpoint, status) in [
        (working, StatusCode::OK),
        (failing, StatusCode::BAD_GATEWAY),
    ] {
        for path in [
            "/api/forecast/gourette",
            "/api/stations/fr",
            "/api/stations",
        ] {
            let response = answer(forecasts_from(&endpoint), path).await;

            assert_eq!(response.status(), status, "status of {path}");
            assert_security_headers(response.headers(), path);
        }
    }
}

#[tokio::test]
async fn upstream_failure_gives_a_502_that_is_never_stored() {
    let (failing, _) = open_meteo_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "{}").await;
    let (unreadable, _) = open_meteo_stand_in(StatusCode::OK, "\"not a forecast\"").await;

    for endpoint in [failing, unreadable] {
        for path in [
            "/api/forecast/gourette",
            "/api/stations/fr",
            "/api/stations",
        ] {
            let response = answer(forecasts_from(&endpoint), path).await;

            assert_eq!(
                response.status(),
                StatusCode::BAD_GATEWAY,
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
        ("prop", "extracts|info"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("inprop", "url"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    assert_eq!(calls[0].fields, expected);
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

// The pages below are written from the recorded answers: the stand-in for Open-Meteo answers the
// forecast recorded for Gourette with the AROME model for every station it is asked about.

#[tokio::test]
async fn home_page_is_written_with_the_forecast_of_every_station() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    let response = answer(forecasts_from(&endpoint), "/fr/").await;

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
        "<div><span>Températures</span><b>0 / 6 °C</b></div>".to_owned(),
        "Prévision de neige indisponible aujourd’hui.".to_owned(),
        format!("<span>{}<b>– cm</b></span>", STATIONS[0].nom),
    ] {
        assert!(page.contains(&expected), "the home page lacks: {expected}");
    }
    assert!(!page.contains("<script"), "the home page needs no script");
    let queries = received(&queries);
    assert_eq!(
        queries.len(),
        batches(STATIONS.len()),
        "one request for every hundred stations"
    );
    assert_eq!(all_locations(&queries), STATIONS.len());
}

// The About page is the same whatever the other services answer: it asks none of them.
#[tokio::test]
async fn about_page_answers_without_a_call_to_another_service() {
    let (forecasts, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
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
    ] {
        assert!(page.contains(expected), "the About page lacks: {expected}");
    }
    assert!(!page.contains("role=\"alert\""));
    assert_eq!(received(&queries), Vec::<String>::new(), "Open-Meteo");
    assert!(calls_of(&calls).is_empty(), "Wikipedia");
}

#[tokio::test]
async fn country_page_is_written_with_the_forecast_of_its_stations_only() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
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
        "<p class=\"jour\">Mardi · Nuages</p>",
        "<a href=\"/fr/country/es\" aria-current=\"true\">Neige fraîche</a>\
         <a href=\"/fr/country/es/ground\">Neige au sol</a>",
        "<a href=\"/fr/country/es/fresh/6\"><span>lun. 21</span><b>– cm</b></a>",
        "<b>+0<small>cm attendus</small></b><span>Nuages</span>",
        "<div><span>Vent</span><b>4 km/h</b></div>",
    ] {
        assert!(
            page.contains(expected),
            "the country page lacks: {expected}"
        );
    }
    // The page shares the bulletins of every station with the home page and the map.
    let queries = received(&queries);
    assert_eq!(
        queries.len(),
        batches(STATIONS.len()),
        "the request of the bulletins of every station"
    );
    assert_eq!(all_locations(&queries), STATIONS.len());
    assert!(spanish.len() < STATIONS.len());
}

#[tokio::test]
async fn country_page_of_another_measure_and_day_is_a_page_of_its_own() {
    let (endpoint, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    let default = text(answer(forecasts_from(&endpoint), "/fr/country/fr").await).await;
    let response = answer(forecasts_from(&endpoint), "/fr/country/fr/ground/2").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    let page = text(response).await;
    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/fr/country/fr\">",
        "<meta property=\"og:url\" content=\"http://ubac.example/fr/country/fr\">",
        "<p class=\"jour\">Jeudi · –</p>",
        "<a href=\"/fr/country/fr/ground/2\" aria-current=\"true\">Neige au sol</a>",
        "<a href=\"/fr/country/fr/ground/2\" aria-current=\"true\"><span>jeu. 17</span>",
        "<a href=\"/fr/country/fr/ground\"><span>mar. 15</span>",
        "<small>cm au sol</small>",
        "data-sorted=\"neige au sol, jeudi\"",
    ] {
        assert!(
            page.contains(expected),
            "the country page lacks: {expected}"
        );
    }
    assert_ne!(page, default);
    assert!(default.contains("<p class=\"jour\">Mardi · Nuages</p>"));
}

// A query string names no view: the page is the one of the path.
#[tokio::test]
async fn query_string_does_not_change_a_country_page() {
    let (endpoint, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
async fn other_writing_of_a_country_view_redirects_to_its_one_address() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    for (path, address) in [
        ("/fr/country/fr/fresh", "/fr/country/fr"),
        ("/fr/country/fr/fresh/0", "/fr/country/fr"),
        ("/fr/country/FR/fresh", "/fr/country/fr"),
        ("/fr/country/fr/ground/0", "/fr/country/fr/ground"),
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
    }
    assert!(received(&queries).is_empty(), "a redirect asks no forecast");
}

#[tokio::test]
async fn unknown_country_measure_or_day_gives_404_without_an_upstream_call() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    for path in [
        "/fr/country/zz",
        "/fr/country/zz/ground",
        "/fr/country/france",
        "/fr/country/fr/wind",
        "/fr/country/fr/Ground",
        "/fr/country/fr/ground/7",
        "/fr/country/fr/ground/01",
        "/fr/country/fr/ground/-1",
        "/fr/country/fr/ground/demain",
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
    assert!(received(&queries).is_empty(), "Open-Meteo was asked");
}

#[tokio::test]
async fn station_page_is_written_with_its_forecast_and_its_summary() {
    let (forecasts, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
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
        "<div><span>Vent maximal</span><b>4 km/h</b></div>",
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
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request for one station");
    assert!(
        queries[0]
            .starts_with("latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455&"),
        "the request is not for the two ends of Gourette: {}",
        queries[0]
    );
    assert!(
        queries[0].ends_with("&forecast_days=14&timezone=auto")
            && queries[0].contains("&current=temperature_2m,")
            && queries[0].contains(",wind_gusts_10m_max,"),
        "the page did not send the station query: {}",
        queries[0]
    );
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "one request to Wikipedia");
    assert_eq!(calls[0].fields["gsrsearch"], "Gourette station de ski");
    assert_eq!(calls[0].user_agent.as_deref(), Some(USER_AGENT));
}

#[tokio::test]
async fn station_without_an_article_has_a_whole_page_that_says_so() {
    let (forecasts, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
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
    assert!(page.contains("<div><span>Vent maximal</span><b>4 km/h</b></div>"));
}

// Open-Meteo down: every page still answers with its frame and says so, and is never kept.
#[tokio::test]
async fn pages_answer_with_their_frame_when_open_meteo_fails() {
    let (failing, _) = open_meteo_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "{}").await;
    let (unreadable, _) = open_meteo_stand_in(StatusCode::OK, "\"not a forecast\"").await;
    let (summaries, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    for endpoint in [failing, unreadable, NOWHERE.to_owned()] {
        for (path, kept) in [
            ("/fr/", "<h2 class=\"grand\">Choisir un pays.</h2>"),
            (
                "/fr/country/fr",
                "<h1 class=\"accroche\">France : le bulletin neige",
            ),
            (
                "/fr/country/fr/ground/3",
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
    let (forecasts, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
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
        assert!(page.contains("<div><span>Vent maximal</span><b>4 km/h</b></div>"));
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

    let response = answer(site_from(&endpoint, &endpoint), "/fr/resort/gourette").await;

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
    (
        "/pays/{code}/{measure}",
        "/pays/fr/sol",
        "/fr/country/fr/ground",
    ),
    (
        "/pays/{code}/{measure}/{day}",
        "/pays/es/fraiche/3",
        "/fr/country/es/fresh/3",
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
        // fails for the service this router cannot reach.
        let status = answer(router_with(offline()), address).await.status();
        assert!(
            status == StatusCode::OK || status == StatusCode::BAD_GATEWAY,
            "{path} leads to {address}, which answers {status}"
        );
    }
}

// An old address leads at once to the one address of its view: never through a second redirect.
#[tokio::test]
async fn old_address_in_another_writing_leads_to_the_one_address_of_its_view() {
    for (path, address) in [
        ("/pays/FR", "/fr/country/fr"),
        ("/pays/fr/fraiche", "/fr/country/fr"),
        ("/pays/fr/fraiche/0", "/fr/country/fr"),
        ("/pays/FR/sol/0", "/fr/country/fr/ground"),
        ("/pays/fr/sol/6", "/fr/country/fr/ground/6"),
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
        "/en/country/fr/sol",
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
        ("/country/es/ground/2", "/country/es", "/fr/country/es"),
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
    let (endpoint, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
                "<title>Ubac: snow report, France</title>",
                "<a href=\"/en/country/fr/ground\">",
                "<a class=\"station\" href=\"/en/resort/gourette\">",
                "Tue 15",
            ],
            vec!["mar. 15", "Neige fraîche", "stations, triées"],
        ),
        (
            "/es/country/fr/ground",
            vec![
                "<title>Ubac: parte de nieve, Francia</title>",
                "<a href=\"/es/country/fr\">",
                "<a class=\"station\" href=\"/es/resort/gourette\">",
                "mar 15",
            ],
            vec!["mar. 15", "Neige fraîche", "Tue 15"],
        ),
        (
            "/en/resort/gourette",
            vec![
                "<title>Ubac: Gourette, weather and pistes</title>",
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
        let page = text(answer(site_from(NOWHERE, &endpoint), path).await).await;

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

    let english = text(answer(site_from(NOWHERE, &endpoint), "/en/resort/gourette").await).await;
    let spanish = text(answer(site_from(NOWHERE, &endpoint), "/es/resort/gourette").await).await;
    let french = text(answer(site_from(NOWHERE, &endpoint), "/fr/resort/gourette").await).await;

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

    let response = answer(site_from(NOWHERE, &endpoint), "/en/resort/gourette").await;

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
// is: one request to Open-Meteo for every station of every country, and no other.
#[tokio::test]
async fn map_page_is_written_with_the_forecast_of_every_station_in_one_request() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
    let queries = received(&queries);
    assert_eq!(
        queries.len(),
        batches(STATIONS.len()),
        "one request for every hundred stations"
    );
    assert_eq!(all_locations(&queries), STATIONS.len());
}

// The measure and the day are in the path, in the form of the country pages: a view is a page
// of its own, with the one canonical URL of the map, and a query string names no view.
#[tokio::test]
async fn map_page_of_another_measure_and_day_is_a_page_of_its_own() {
    let (endpoint, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
    assert!(received(&queries).is_empty(), "a redirect asks no forecast");
}

// The French word of the issue, /carte, was never an address: the page is /{lang}/map.
#[tokio::test]
async fn unknown_map_measure_day_or_language_gives_404_without_an_upstream_call() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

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
    assert!(received(&queries).is_empty(), "Open-Meteo was asked");
}

// Without Open-Meteo the map still lists every station as a link, says that the forecast is
// unavailable, and is never kept.
#[tokio::test]
async fn map_page_lists_every_station_when_open_meteo_fails() {
    let (failing, _) = open_meteo_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "{}").await;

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
// language of each; a country page leads to the view it shows.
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
            "/es/country/es/ground/2",
            vec![
                format!("<a href=\"/es/map/ground/2\">{ICON}Mapa de estaciones</a>"),
                format!(
                    "<a class=\"bouton\" href=\"/es/map/ground/2\">{ICON}\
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

// A station of the catalogue has no embedded file either for its key figures: its page and its
// forecast read the bottom and the top of its pistes from the file kept out of the binary.
// Without that file the station is still a page, with a forecast at its reference altitude.
#[tokio::test]
async fn catalogue_station_reads_its_key_figures_from_the_directory_given() {
    let station = station_par_slug("abondance").expect("should be a station of the catalogue");
    let directory = std::env::temp_dir().join(format!("ubac-key-figures-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("should create the directory");
    std::fs::write(
        directory.join("abondance.json"),
        r#"{"km":{"easy":5.5,"remontee":6.2},"bottom_m":920,"top_m":1689,"lifts":9,"ways":[]}"#,
    )
    .expect("should write the file");
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
    let with_file = router_with(Upstream {
        forecast_endpoint: endpoint.clone(),
        domains: crate::DomainFiles::Directory(directory.clone()),
        ..offline()
    });

    let page = answer(with_file.clone(), "/fr/resort/abondance").await;
    let forecast = answer(with_file, "/api/forecast/abondance").await;
    let bare_page = answer(router_with(offline()), "/fr/resort/abondance").await;
    let bare_forecast = answer(forecasts_from(&endpoint), "/api/forecast/abondance").await;

    assert_eq!(page.status(), StatusCode::OK);
    assert_eq!(bare_page.status(), StatusCode::OK);
    let (page, bare_page) = (text(page).await, text(bare_page).await);
    assert!(
        page.contains("920"),
        "the page lacks the bottom of the pistes"
    );
    assert!(!bare_page.contains("920"), "a figure without a domain file");
    assert!(bare_page.contains("Abondance"));
    assert_eq!(forecast.status(), StatusCode::OK);
    assert_eq!(bare_forecast.status(), StatusCode::OK);
    let queries = received(&queries);
    let elevations: Vec<&str> = queries
        .iter()
        .filter_map(|query| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix("elevation="))
        })
        .collect();
    let reference = station.alt.to_string();
    assert_eq!(elevations, ["920,1689", "920,1689", reference.as_str()]);
    std::fs::remove_dir_all(&directory).expect("should remove the directory");
}
