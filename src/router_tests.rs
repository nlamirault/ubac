// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The routes through `tower::ServiceExt::oneshot`, without a socket for the router itself. The
//! routes that call Open-Meteo, Overpass or Wikipedia ask a stand-in on a loopback port, which
//! answers a recorded answer and keeps what each request asked: no test here reaches another
//! host.
use crate::cache::{CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK};
use crate::router_with;
use crate::security::security_tests::assert_security_headers;
use crate::stations::{STATIONS, stations_in_country};
use crate::upstream::{USER_AGENT, Upstream};
use axum::Router;
use axum::body::Body;
use axum::extract::RawQuery;
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tower::ServiceExt as _;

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

/// The router with its pistes asked at `endpoint`, and no other service.
fn pistes_from(endpoint: &str) -> Router {
    router_with(Upstream {
        overpass_endpoint: endpoint.to_owned(),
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

/// Real Overpass answer for Gourette, recorded on 2026-12-15 and cut from 89 ways to 7: two
/// lifts, one piste of each difficulty and one without a difficulty. The ways are whole.
const OVERPASS_GOURETTE: &str = include_str!("../tests/fixtures/overpass-gourette-seven-ways.json");

/// Real answer of the French Wikipedia to the search for Gourette, recorded on 2026-12-15.
const WIKIPEDIA_GOURETTE: &str = include_str!("../tests/fixtures/wikipedia-gourette.json");

/// Whole answer of the French Wikipedia to a search without a result, recorded on 2026-12-15.
const WIKIPEDIA_NO_RESULT: &str = r#"{"batchcomplete":true}"#;

/// An Overpass answer whose query ran out of time, in the shape `Output_JSON::write_footer`
/// of the Overpass API source gives it: status 200, the elements found so far, a `remark`.
/// Written by hand: the public instance was too busy to record one on 2026-12-15.
const OVERPASS_TIMED_OUT: &str = r#"{"version": 0.6, "elements": [],
        "remark": "runtime error: Query timed out in \"query\" at line 1 after 26 seconds."}"#;

/// What a stand-in received with one request: its `User-Agent`, and the query string of a
/// GET or the form fields of a POST.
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

/// Names and values of `encoded`, a query string or the body of a POSTed form.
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

/// Serves a stand-in for the Overpass API, which takes a query as the `data` field of a
/// POSTed form. It answers `status` and `body`. Returns its endpoint and the calls it gets.
async fn overpass_stand_in(status: StatusCode, body: &'static str) -> (String, Calls) {
    let calls = Calls::default();
    let received = Arc::clone(&calls);
    let answer = move |headers: HeaderMap, form: String| {
        record(&received, &headers, decoded(&form));
        async move { (status, [(header::CONTENT_TYPE, "application/json")], body) }
    };
    let stand_in = Router::new().route("/api/interpreter", post(answer));
    (serve(stand_in, "/api/interpreter").await, calls)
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

#[tokio::test]
async fn pistes_of_a_known_slug_are_its_ways_and_their_lengths() {
    let (endpoint, calls) = overpass_stand_in(StatusCode::OK, OVERPASS_GOURETTE).await;

    let response = answer(pistes_from(&endpoint), "/api/pistes/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CONTENT_TYPE),
        Some("application/json")
    );
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        Some(CACHE_WEEK)
    );
    assert_security_headers(response.headers(), "/api/pistes/gourette");
    let domain = json(response).await;
    // Lengths computed from the recorded geometry with the formula of MapLibre, outside
    // this code: two lifts of 544.44 m and 76.03 m, then one piste for each other key.
    assert_eq!(
        domain["km"],
        serde_json::json!({
            "novice": 0.103,
            "easy": 0.116,
            "intermediate": 0.276,
            "advanced": 0.549,
            "autre": 0.013,
            "remontee": 0.62,
        })
    );
    let ways = domain["ways"].as_array().expect("should list the ways");
    let described: Vec<(Option<&str>, &str, usize)> = ways
        .iter()
        .map(|way| {
            (
                way["name"].as_str(),
                way["category"].as_str().expect("should have a category"),
                way["line"].as_array().expect("should have a line").len(),
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            (Some("Ley"), "remontee", 5),
            (Some("Pène Medaa"), "intermediate", 7),
            (Some("Lièvre"), "remontee", 2),
            (None, "easy", 4),
            (Some("La Balade"), "novice", 6),
            (Some("L'Edelweiss"), "advanced", 21),
            (None, "autre", 2),
        ]
    );
    let recorded: Value = serde_json::from_str(OVERPASS_GOURETTE).expect("should be JSON");
    let first = &recorded["elements"][0]["geometry"][0];
    assert_eq!(
        ways[0]["line"][0],
        serde_json::json!([first["lon"], first["lat"]]),
        "a point is not longitude then latitude"
    );
    let calls = calls_of(&calls);
    assert_eq!(calls.len(), 1, "one request for one station");
    assert_eq!(
        calls[0].fields.get("data").map(String::as_str),
        Some(
            "[out:json][timeout:25];\
             (way[\"piste:type\"=\"downhill\"](around:4000,42.958,-0.333);\
             way[\"aerialway\"](around:4000,42.958,-0.333););out tags geom;"
        )
    );
}

#[tokio::test]
async fn station_without_a_way_has_an_empty_domain() {
    let (endpoint, _) = overpass_stand_in(StatusCode::OK, r#"{"elements": []}"#).await;

    let response = answer(pistes_from(&endpoint), "/api/pistes/gourette").await;

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        json(response).await,
        serde_json::json!({"km": {}, "ways": []})
    );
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
async fn overpass_and_wikipedia_receive_a_user_agent_that_names_the_project() {
    let (overpass, overpass_calls) = overpass_stand_in(StatusCode::OK, OVERPASS_GOURETTE).await;
    let (wikipedia, wikipedia_calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

    answer(pistes_from(&overpass), "/api/pistes/gourette").await;
    answer(summaries_from(&wikipedia), "/api/resume/gourette").await;

    let expected = format!(
        "ubac/{} (https://github.com/nlamirault/ubac)",
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(USER_AGENT, expected);
    for calls in [overpass_calls, wikipedia_calls] {
        let agents: Vec<Option<String>> = calls_of(&calls)
            .into_iter()
            .map(|call| call.user_agent)
            .collect();
        assert_eq!(agents, [Some(expected.clone())]);
    }
}

#[tokio::test]
async fn unknown_slug_gives_404_without_a_call_to_overpass_or_wikipedia() {
    let (overpass, overpass_calls) = overpass_stand_in(StatusCode::OK, OVERPASS_GOURETTE).await;
    let (wikipedia, wikipedia_calls) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;
    let router = router_with(Upstream {
        overpass_endpoint: overpass,
        wikipedia_endpoint: wikipedia,
        ..offline()
    });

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
        calls_of(&overpass_calls).is_empty(),
        "Overpass was asked for an unknown station"
    );
    assert!(
        calls_of(&wikipedia_calls).is_empty(),
        "Wikipedia was asked for an unknown station"
    );
}

#[tokio::test]
async fn overpass_failure_gives_a_502_that_is_never_stored() {
    let (failing, _) = overpass_stand_in(StatusCode::BAD_GATEWAY, "at capacity").await;
    let (rate_limited, _) = overpass_stand_in(StatusCode::TOO_MANY_REQUESTS, "").await;
    let (unreadable, _) = overpass_stand_in(StatusCode::OK, "<html>not JSON</html>").await;
    let (other_json, _) = overpass_stand_in(StatusCode::OK, r#"{"batchcomplete":true}"#).await;
    let (timed_out, _) = overpass_stand_in(StatusCode::OK, OVERPASS_TIMED_OUT).await;

    for endpoint in [
        failing,
        rate_limited,
        unreadable,
        other_json,
        timed_out,
        NOWHERE.to_owned(),
    ] {
        let response = answer(pistes_from(&endpoint), "/api/pistes/gourette").await;

        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{endpoint}");
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(CACHE_NONE),
            "{endpoint}"
        );
        assert_security_headers(response.headers(), "/api/pistes/gourette");
    }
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

// One service down leaves the other route, and the page itself, as they are.
#[tokio::test]
async fn station_page_and_the_other_route_answer_when_one_service_fails() {
    let (overpass, _) = overpass_stand_in(StatusCode::OK, OVERPASS_GOURETTE).await;
    let (wikipedia, _) = wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;
    let without_overpass = summaries_from(&wikipedia);
    let without_wikipedia = pistes_from(&overpass);

    for (router, working, failing) in [
        (
            without_overpass,
            "/api/resume/gourette",
            "/api/pistes/gourette",
        ),
        (
            without_wikipedia,
            "/api/pistes/gourette",
            "/api/resume/gourette",
        ),
    ] {
        for (path, status) in [
            ("/station/gourette", StatusCode::OK),
            (working, StatusCode::OK),
            (failing, StatusCode::BAD_GATEWAY),
        ] {
            let response = answer(router.clone(), path).await;

            assert_eq!(response.status(), status, "status of {path}");
        }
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
    for expected in [
        "<h1 class=\"mot\">Gourette</h1>",
        "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>",
        "<div><span>Vent maximal</span><b>4 km/h</b></div>",
        "<small>mar. 15</small><b>+0 cm</b><strong>Nuages</strong><span>0 / 6 °C</span>",
        "<small>lun. 21</small><b>– cm</b><strong>–</strong>",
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
    assert_eq!(page.matches("<strong>").count(), 7, "one card per day");
    let queries = received(&queries);
    assert_eq!(queries.len(), 1, "one request for one station");
    assert!(queries[0].starts_with("latitude=42.958&longitude=-0.333&elevation=1800&"));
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
    assert!(page.contains("<p>Prévisions indisponibles</p>"));
    assert!(page.contains("<p>Description indisponible.</p>"));
}
