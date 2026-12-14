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
