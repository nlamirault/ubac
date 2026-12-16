// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The routes through `tower::ServiceExt::oneshot`, without a socket for the router itself. The
//! routes that call Open-Meteo or Wikipedia ask a stand-in on a loopback port, which
//! answers a recorded answer and keeps what each request asked: no test here reaches another
//! host.
use crate::cache::{CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK};
use crate::pages::tests_support::without_icons;
use crate::router_with;
use crate::security::security_tests::assert_security_headers;
use crate::upstream::Upstream;
use axum::Router;
use axum::body::Body;
use axum::extract::RawQuery;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::Response;
use axum::routing::get;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt as _;
use ubac_core::USER_AGENT;
use ubac_core::stations::{STATIONS, stations_in_country};

/// Recorded answer for Gourette alone: a single object.
const ONE_STATION: &str = include_str!("../tests/fixtures/open-meteo-one-station-arome.json");

/// Queries received by a stand-in for Open-Meteo, in the order of the requests.
type Queries = Arc<Mutex<Vec<String>>>;

/// Number of locations a forecast query asks for.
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
    let queries = Queries::default();
    let received = Arc::clone(&queries);
    let answer = move |RawQuery(query): RawQuery| {
        let query = query.unwrap_or_default();
        let count = locations(&query);
        received
            .lock()
            .expect("should lock the queries")
            .push(query);
        let body = if count == 1 {
            forecast.to_owned()
        } else {
            format!("[{}]", vec![forecast; count].join(","))
        };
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
        ("/", html),
        ("/a-propos", html),
        ("/pays/fr", html),
        ("/pays/fr/sol", html),
        ("/pays/fr/fraiche/3", html),
        ("/station/gourette", html),
        ("/style.css", "text/css; charset=utf-8"),
        ("/commun.js", "text/javascript; charset=utf-8"),
        ("/country.js", "text/javascript; charset=utf-8"),
        ("/station.js", "text/javascript; charset=utf-8"),
        (
            "/maplibre-gl-csp-4.7.1.js",
            "text/javascript; charset=utf-8",
        ),
        (
            "/maplibre-gl-csp-worker-4.7.1.js",
            "text/javascript; charset=utf-8",
        ),
        ("/maplibre-gl-4.7.1.css", "text/css; charset=utf-8"),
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

    let response = answer(forecasts_from(&endpoint), "/api/meteo/gourette").await;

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
    assert_eq!(weather["alt"], 1800);
    let recorded: Value = serde_json::from_str(ONE_STATION).expect("should be JSON");
    assert_eq!(
        weather["meteo"]["daily"]["time"], recorded["daily"]["time"],
        "the forecast is not the one Open-Meteo answered"
    );
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request for one station");
    assert!(
        queries[0].starts_with("latitude=42.958&longitude=-0.333&elevation=1800&"),
        "the request is not for Gourette: {}",
        queries[0]
    );
}

/// Real answer for Gourette to the station query, recorded on 2026-12-16.
const STATION_DETAIL: &str = include_str!("../tests/fixtures/open-meteo-station-detail.json");

// The station query is for /api/meteo/{slug} and the station page only: the bulletins keep the
// request and the seven days they had.
#[tokio::test]
async fn station_weather_holds_fourteen_days_and_the_bulletins_keep_seven() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, STATION_DETAIL).await;

    let weather = json(answer(forecasts_from(&endpoint), "/api/meteo/gourette").await).await;
    let bulletin = json(answer(forecasts_from(&endpoint), "/api/stations/fr").await).await;

    assert_eq!(weather["version"], 2);
    assert_eq!(
        weather["meteo"]["daily"]["time"].as_array().map(Vec::len),
        Some(14)
    );
    assert_eq!(weather["meteo"]["current"]["wind_gusts_10m"], 58.7);
    assert_eq!(weather["meteo"]["daily"]["wind_gusts_10m_max"][0], 67.6);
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
    assert_eq!(queries.len(), 2, "one request per route");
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

#[tokio::test]
async fn station_page_asks_open_meteo_once_for_its_detailed_forecast() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, STATION_DETAIL).await;

    let page = text(answer(forecasts_from(&endpoint), "/station/gourette").await).await;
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

#[tokio::test]
async fn unknown_slug_or_country_gives_404_without_an_upstream_call() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    for path in [
        "/api/meteo/unknown",
        "/api/meteo/Gourette",
        "/api/meteo/1",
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
        Some(CACHE_FORECAST)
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
    assert_eq!(received(&queries).len(), 1);
}

#[tokio::test]
async fn forecast_answers_carry_the_security_headers_on_success_and_on_failure() {
    let (working, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
    let (failing, _) = open_meteo_stand_in(StatusCode::INTERNAL_SERVER_ERROR, "{}").await;

    for (endpoint, status) in [
        (working, StatusCode::OK),
        (failing, StatusCode::BAD_GATEWAY),
    ] {
        for path in ["/api/meteo/gourette", "/api/stations/fr", "/api/stations"] {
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
        for path in ["/api/meteo/gourette", "/api/stations/fr", "/api/stations"] {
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
    let response = answer(router_with(offline()), "/api/pistes/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_DAY)
    );
    assert_security_headers(response.headers(), "/api/pistes/gourette");
    let body = text(response).await;
    assert_eq!(body, include_str!("../../../data/domains/gourette.json"));
}

// What `station.js` reads: `km` by category, `ways` with a name, a category and a line of
// [longitude, latitude] points, and `skimap` when the ski area has a page at Skimap.org. Without
// `skimap`, the shape is the one the route had before the domain files.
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
    for station in STATIONS.iter() {
        let path = format!("/api/pistes/{}", station.slug);

        let response = answer(router_with(offline()), &path).await;

        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let domain = json(response).await;
        let domain = domain.as_object().expect("should be an object");
        let members: Vec<&str> = domain.keys().map(String::as_str).collect();
        assert!(
            members == ["km", "ways"] || members == ["km", "skimap", "ways"],
            "members of {path}: {members:?}"
        );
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

    let response = answer(summaries_from(&endpoint), "/api/resume/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_WEEK)
    );
    assert_security_headers(response.headers(), "/api/resume/gourette");
    let summary = json(response).await;
    let recorded: Value = serde_json::from_str(WIKIPEDIA_GOURETTE).expect("should be JSON");
    let page = &recorded["query"]["pages"][0];
    assert_eq!(
        summary,
        serde_json::json!({
            "title": "Gourette",
            "extract": page["extract"],
            "url": "https://fr.wikipedia.org/wiki/Gourette",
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

    answer(summaries_from(&wikipedia), "/api/resume/gourette").await;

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
        "/api/pistes/unknown",
        "/api/pistes/Gourette",
        "/api/pistes/1",
        "/api/resume/unknown",
        "/api/resume/Gourette",
        "/api/resume/1",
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
        let response = answer(summaries_from(&endpoint), "/api/resume/gourette").await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{endpoint}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{endpoint}"
        );
        assert_security_headers(response.headers(), "/api/resume/gourette");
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

        let response = answer(summaries_from(&endpoint), "/api/resume/gourette").await;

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
        ("/station/gourette", StatusCode::OK),
        ("/api/pistes/gourette", StatusCode::OK),
        ("/api/resume/gourette", StatusCode::BAD_GATEWAY),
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

    let response = answer(forecasts_from(&endpoint), "/").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    assert_security_headers(response.headers(), "/");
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
    assert_eq!(queries.len(), 1, "one request for every station");
    assert_eq!(locations(&queries[0]), STATIONS.len());
}

// The About page is the same whatever the other services answer: it asks none of them.
#[tokio::test]
async fn about_page_answers_without_a_call_to_another_service() {
    let (forecasts, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;
    let (summaries, calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    let response = answer(site_from(&forecasts, &summaries), "/a-propos").await;
    let offline_response = answer(router_with(offline()), "/a-propos").await;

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
        assert_security_headers(response.headers(), "/a-propos");
    }
    let page = text(response).await;
    assert_eq!(
        page,
        text(offline_response).await,
        "the page depends on another service"
    );
    for expected in [
        "<title>Ubac : à propos, les sources de données</title>",
        "<link rel=\"canonical\" href=\"http://ubac.example/a-propos\">",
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

    let response = answer(forecasts_from(&endpoint), "/pays/ES").await;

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
                "<a class=\"station\" href=\"/station/{}\">",
                station.slug
            )),
            "no card for {}",
            station.slug
        );
    }
    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/pays/es\">",
        "<a href=\"/pays/es\" aria-current=\"page\">Espagne</a>",
        "<p class=\"jour\">Mardi · Nuages</p>",
        "<a href=\"/pays/es\" aria-current=\"true\">Neige fraîche</a>\
         <a href=\"/pays/es/sol\">Neige au sol</a>",
        "<a href=\"/pays/es/fraiche/6\"><span>lun. 21</span><b>– cm</b></a>",
        "<b>+0<small>cm attendus</small></b><span>Nuages</span>",
        "<div><span>Vent</span><b>4 km/h</b></div>",
    ] {
        assert!(
            page.contains(expected),
            "the country page lacks: {expected}"
        );
    }
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request for the whole country");
    assert_eq!(locations(&queries[0]), spanish.len());
}

#[tokio::test]
async fn country_page_of_another_measure_and_day_is_a_page_of_its_own() {
    let (endpoint, _) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    let default = text(answer(forecasts_from(&endpoint), "/pays/fr").await).await;
    let response = answer(forecasts_from(&endpoint), "/pays/fr/sol/2").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    let page = text(response).await;
    for expected in [
        "<link rel=\"canonical\" href=\"http://ubac.example/pays/fr\">",
        "<meta property=\"og:url\" content=\"http://ubac.example/pays/fr\">",
        "<p class=\"jour\">Jeudi · –</p>",
        "<a href=\"/pays/fr/sol/2\" aria-current=\"true\">Neige au sol</a>",
        "<a href=\"/pays/fr/sol/2\" aria-current=\"true\"><span>jeu. 17</span>",
        "<a href=\"/pays/fr/sol\"><span>mar. 15</span>",
        "<small>cm au sol</small>",
        "data-tri=\"neige au sol, jeudi\"",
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

    let plain = text(answer(forecasts_from(&endpoint), "/pays/fr").await).await;
    let with_query =
        text(answer(forecasts_from(&endpoint), "/pays/fr?jour=3&mesure=sol").await).await;

    assert_eq!(plain, with_query);
}

#[tokio::test]
async fn other_writing_of_a_country_view_redirects_to_its_one_address() {
    let (endpoint, queries) = open_meteo_stand_in(StatusCode::OK, ONE_STATION).await;

    for (path, address) in [
        ("/pays/fr/fraiche", "/pays/fr"),
        ("/pays/fr/fraiche/0", "/pays/fr"),
        ("/pays/FR/fraiche", "/pays/fr"),
        ("/pays/fr/sol/0", "/pays/fr/sol"),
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
        "/pays/zz",
        "/pays/zz/sol",
        "/pays/france",
        "/pays/fr/vent",
        "/pays/fr/Sol",
        "/pays/fr/sol/7",
        "/pays/fr/sol/01",
        "/pays/fr/sol/-1",
        "/pays/fr/sol/demain",
        "/pays/fr/sol/1/2",
        "/station/unknown",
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

    let response = answer(site_from(&forecasts, &summaries), "/station/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_SITE)
    );
    assert_security_headers(response.headers(), "/station/gourette");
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
        "<p>Gourette (en occitan béarnais : Goreta) est une station de sports d&#39;hiver",
        "<a href=\"https://fr.wikipedia.org/wiki/Gourette\">Source : Wikipédia, « Gourette » \
         (CC BY-SA)</a>",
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
    assert!(queries[0].starts_with("latitude=42.958&longitude=-0.333&elevation=1800&"));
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

    let response = answer(site_from(&forecasts, &summaries), "/station/gourette").await;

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
            ("/", "<h2 class=\"grand\">Choisir un pays.</h2>"),
            (
                "/pays/fr",
                "<h1 class=\"accroche\">France : le bulletin neige",
            ),
            (
                "/pays/fr/sol/3",
                "<div class=\"carte\" id=\"carte\">Carte indisponible.</div>",
            ),
            (
                "/station/gourette",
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
        let response = answer(site_from(&forecasts, &endpoint), "/station/gourette").await;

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

    let response = answer(site_from(&endpoint, &endpoint), "/station/gourette").await;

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
