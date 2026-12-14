// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Integration tests for ubac

#[test]
fn test_basic() {
    // Basic integration test
    assert_eq!(2 + 2, 4);
}

/// Serves the router on a free local port and returns its base URL.
async fn serve(carto_key: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("should bind a free local port");
    let address = listener
        .local_addr()
        .expect("should read the local address");
    let router = ubac::routeur(carto_key);
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// HTTP client that follows no redirect, so a test can read one.
fn client_without_redirect() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .expect("should build the HTTP client")
}

#[tokio::test]
async fn station_page_is_reached_by_slug() {
    let base = serve("").await;

    let response = client_without_redirect()
        .get(format!("{base}/station/gourette"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let page = response.text().await.expect("should read the page");
    assert!(
        page.contains("<h1 class=\"mot\">Gourette</h1>"),
        "the page of another station was served"
    );
}

#[tokio::test]
async fn unknown_slug_gives_404() {
    let base = serve("").await;
    let client = client_without_redirect();

    for path in [
        "/station/inconnue",
        "/station/Gourette",
        "/station/11",
        "/api/meteo/inconnue",
        "/api/meteo/1",
    ] {
        let response = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(
            response.status(),
            reqwest::StatusCode::NOT_FOUND,
            "unexpected status for {path}"
        );
    }
}

#[tokio::test]
async fn old_numeric_station_url_redirects_to_the_slug() {
    let base = serve("").await;

    let response = client_without_redirect()
        .get(format!("{base}/station/1"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::PERMANENT_REDIRECT);
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .expect("should carry a Location header");
    assert_eq!(location, "/station/gourette");
}

/// The handler calls Open-Meteo. Without network the relay answers 502, which still shows that
/// the slug was resolved: an unknown slug answers 404 before any upstream call.
#[tokio::test]
async fn weather_api_is_reached_by_slug() {
    let base = serve("").await;

    let response = client_without_redirect()
        .get(format!("{base}/api/meteo/gourette"))
        .send()
        .await
        .expect("should reach the local server");

    let status = response.status();
    assert!(
        status == reqwest::StatusCode::OK || status == reqwest::StatusCode::BAD_GATEWAY,
        "unexpected status for a known slug: {status}"
    );
    if status == reqwest::StatusCode::OK {
        let weather: serde_json::Value = response.json().await.expect("should read the JSON");
        assert_eq!(weather["nom"], "Gourette");
    }
}

#[tokio::test]
async fn shared_script_holds_no_key_and_no_placeholder() {
    let key = "test-key-123";
    let base = serve(key).await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .expect("should build the HTTP client");

    let response = client
        .get(format!("{base}/commun.js"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let script = response.text().await.expect("should read commun.js");
    assert!(!script.contains(key), "the key is served to the browser");
    assert!(
        !script.contains("__CARTO_KEY__"),
        "the key placeholder is left"
    );
    assert!(!script.contains("key="), "a key parameter is left");
    assert!(
        script.contains("/map/style.json"),
        "the style must come from the relay"
    );
}

/// Asks the router for a path and returns the status it answers with.
async fn status(path: &str) -> reqwest::StatusCode {
    let base = serve("").await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .expect("should build the HTTP client");

    client
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("should reach the local server")
        .status()
}

// None of these paths reaches OpenSnowMap: the router answers before any upstream call.
#[tokio::test]
async fn tile_outside_the_grid_is_not_found() {
    let not_found = reqwest::StatusCode::NOT_FOUND;

    assert_eq!(status("/pistes/19/0/0").await, not_found, "z above 18");
    assert_eq!(status("/pistes/0/1/0").await, not_found, "x = 2^z");
    assert_eq!(status("/pistes/0/0/1").await, not_found, "y = 2^z");
    assert_eq!(
        status("/pistes/18/262144/0").await,
        not_found,
        "x = 2^18 at the deepest zoom"
    );
}

#[tokio::test]
async fn tile_path_that_is_not_a_number_is_a_bad_request() {
    let bad_request = reqwest::StatusCode::BAD_REQUEST;

    assert_eq!(status("/pistes/a/0/0").await, bad_request, "letters");
    assert_eq!(status("/pistes/1/-1/0").await, bad_request, "negative x");
    assert_eq!(status("/pistes/256/0/0").await, bad_request, "z above u8");
    assert_eq!(
        status("/pistes/1/4294967296/0").await,
        bad_request,
        "x above u32"
    );
}
