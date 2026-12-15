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

/// Fetches a page of the local server and returns its HTML.
async fn page(url: &str) -> String {
    let response = client_without_redirect()
        .get(url)
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(
        response.status(),
        reqwest::StatusCode::OK,
        "status of {url}"
    );
    response.text().await.expect("should read the page")
}

/// Value of the `content` attribute of the first tag that carries `marker`.
fn head_content<'a>(page: &'a str, marker: &str) -> &'a str {
    let tag = page.split_once(marker).expect("should find the tag").1;
    let value = tag
        .split_once("content=\"")
        .expect("should carry a content attribute")
        .1;
    value.split_once('"').expect("should close the attribute").0
}

#[tokio::test]
async fn station_page_has_its_own_title() {
    let base = serve("").await;

    let page = page(&format!("{base}/station/gourette")).await;

    assert!(
        page.contains("<title>Ubac : Gourette, météo et pistes</title>"),
        "the title does not name the station"
    );
}

#[tokio::test]
async fn two_station_pages_have_different_titles_and_descriptions() {
    let base = serve("").await;

    let gourette = page(&format!("{base}/station/gourette")).await;
    let cauterets = page(&format!("{base}/station/cauterets")).await;

    assert!(gourette.contains("<title>Ubac : Gourette, météo et pistes</title>"));
    assert!(cauterets.contains("<title>Ubac : Cauterets, météo et pistes</title>"));
    let description = "name=\"description\"";
    assert!(head_content(&gourette, description).starts_with("Gourette (France)"));
    assert!(head_content(&cauterets, description).starts_with("Cauterets (France)"));
    assert_ne!(
        head_content(&gourette, description),
        head_content(&cauterets, description),
        "two stations share a description"
    );
}

// The server takes the origin from the Host header, which is the local address here.
#[tokio::test]
async fn station_and_country_pages_carry_an_absolute_canonical_url() {
    let base = serve("").await;

    let station = page(&format!("{base}/station/gourette")).await;
    let country = page(&format!("{base}/pays/FR")).await;

    let url = format!("{base}/station/gourette");
    assert!(station.contains(&format!("<link rel=\"canonical\" href=\"{url}\">")));
    assert_eq!(head_content(&station, "property=\"og:url\""), url);
    let url = format!("{base}/pays/fr");
    assert!(country.contains(&format!("<link rel=\"canonical\" href=\"{url}\">")));
    assert_eq!(head_content(&country, "property=\"og:url\""), url);
}

// A Host header that is no plain host is not written into the page: the URL falls back to the
// path alone.
#[tokio::test]
async fn unsound_host_header_is_not_written_into_the_page() {
    let base = serve("").await;

    let response = client_without_redirect()
        .get(format!("{base}/station/gourette"))
        .header(reqwest::header::HOST, "evil.example/\"><script>")
        .send()
        .await
        .expect("should reach the local server");

    let page = response.text().await.expect("should read the page");
    assert!(!page.contains("evil.example"), "the Host header is echoed");
    assert_eq!(
        head_content(&page, "property=\"og:url\""),
        "/station/gourette"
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

// The router answers before any call to Open-Meteo: a country without a station is not found.
#[tokio::test]
async fn country_bulletin_of_an_unknown_country_is_not_found() {
    assert_eq!(
        status("/api/stations/xx").await,
        reqwest::StatusCode::NOT_FOUND
    );
    assert_eq!(
        status("/api/stations/france").await,
        reqwest::StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn country_page_asks_for_the_stations_of_its_country_only() {
    let base = serve("").await;

    let country = page(&format!("{base}/pays/es")).await;

    assert!(
        country.contains("lire('/api/stations/' + code.toLowerCase())"),
        "the country page does not ask for its own stations"
    );
    assert!(
        !country.contains("lire('/api/stations')"),
        "the country page still asks for every station"
    );
}

/// A measure can be `null` in the API answers: the pages write figures through the helpers of
/// the shared script, which show a dash for it.
#[tokio::test]
async fn pages_show_a_dash_for_a_missing_value() {
    let base = serve("").await;

    let script = page(&format!("{base}/commun.js")).await;

    assert!(
        script.contains("const nb = n => n == null ? '–' :"),
        "a missing figure would be written as a zero"
    );
    assert!(
        script.contains("const ciel = c => c == null ? '–' :"),
        "a missing weather code would be written as a word"
    );
    for path in ["/", "/pays/fr", "/station/gourette"] {
        let html = page(&format!("{base}{path}")).await;
        assert!(
            !html.contains("'+' + nb(") && !html.contains("+${nb("),
            "{path} writes a sign in front of a value that can be missing"
        );
        assert!(
            !html.contains("Math.max("),
            "{path} compares values that can be missing as if they were zeros"
        );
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

/// Les quatre fichiers de polices que `style.css` déclare.
const POLICES: [&str; 4] = [
    "/fonts/bricolage-grotesque-1.001-latin.woff2",
    "/fonts/bricolage-grotesque-1.001-latin-ext.woff2",
    "/fonts/dm-sans-4.004-latin.woff2",
    "/fonts/dm-sans-4.004-latin-ext.woff2",
];

#[tokio::test]
async fn police_servie_en_woff2_avec_un_cache_long() {
    let base = serve("").await;
    let client = client_without_redirect();

    for chemin in POLICES {
        let reponse = client
            .get(format!("{base}{chemin}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(
            reponse.status(),
            reqwest::StatusCode::OK,
            "statut inattendu pour {chemin}"
        );
        let entetes = reponse.headers();
        assert_eq!(
            entetes
                .get(reqwest::header::CONTENT_TYPE)
                .expect("should carry a Content-Type header"),
            "font/woff2",
            "type de contenu de {chemin}"
        );
        assert_eq!(
            entetes
                .get(reqwest::header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            "public, max-age=31536000, immutable",
            "cache de {chemin}"
        );
        let octets = reponse.bytes().await.expect("should read the font");
        assert!(
            octets.starts_with(b"wOF2"),
            "{chemin} n'est pas un fichier WOFF2"
        );
    }
}

#[tokio::test]
async fn police_inconnue_donne_404() {
    assert_eq!(
        status("/fonts/inconnue.woff2").await,
        reqwest::StatusCode::NOT_FOUND
    );
}

/// Aucune page ni feuille de style servie ne renvoie le navigateur vers Google Fonts, et chaque
/// police déclarée dans `style.css` est un fichier que le routeur sert.
#[tokio::test]
async fn aucune_page_n_appelle_google_fonts() {
    let base = serve("").await;
    let client = client_without_redirect();

    for chemin in ["/", "/pays/fr", "/station/gourette", "/style.css"] {
        let reponse = client
            .get(format!("{base}{chemin}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(
            reponse.status(),
            reqwest::StatusCode::OK,
            "statut inattendu pour {chemin}"
        );
        let contenu = reponse.text().await.expect("should read the body");
        for hote in ["fonts.googleapis.com", "fonts.gstatic.com"] {
            assert!(!contenu.contains(hote), "{chemin} appelle encore {hote}");
        }
        if chemin == "/style.css" {
            let declarees: std::collections::BTreeSet<&str> = contenu
                .split("src:url(")
                .skip(1)
                .filter_map(|suite| suite.split(')').next())
                .collect();
            let servies: std::collections::BTreeSet<&str> = POLICES.into_iter().collect();
            assert_eq!(
                declarees, servies,
                "style.css et le routeur ne nomment pas les mêmes polices"
            );
        }
    }
}

/// Status and `Cache-Control` header of the answer of the local server to `path`.
async fn cache_control(base: &str, path: &str) -> (reqwest::StatusCode, Option<String>) {
    let response = client_without_redirect()
        .get(format!("{base}{path}"))
        .send()
        .await
        .expect("should reach the local server");
    let value = response
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .map(|value| value.to_str().expect("should be ASCII").to_owned());
    (response.status(), value)
}

// None of these paths calls another service: the local server answers them by itself, and it
// has no Cache API.
#[tokio::test]
async fn every_answer_of_the_local_server_carries_a_cache_control() {
    let base = serve("").await;
    let ok = reqwest::StatusCode::OK;
    let not_found = reqwest::StatusCode::NOT_FOUND;
    let site = "public, max-age=300";
    let day = "public, max-age=86400";

    for (path, status, expected) in [
        ("/", ok, site),
        ("/pays/fr", ok, site),
        ("/station/gourette", ok, site),
        ("/style.css", ok, site),
        ("/commun.js", ok, site),
        ("/logo.svg", ok, day),
        ("/favicon.svg", ok, day),
        ("/station/1", reqwest::StatusCode::PERMANENT_REDIRECT, day),
        ("/unknown", not_found, "no-store"),
        ("/station/unknown", not_found, "no-store"),
        ("/api/stations/zz", not_found, "no-store"),
        ("/api/meteo/unknown", not_found, "no-store"),
        ("/pistes/19/0/0", not_found, "no-store"),
        (
            "/pistes/a/0/0",
            reqwest::StatusCode::BAD_REQUEST,
            "no-store",
        ),
    ] {
        assert_eq!(
            cache_control(&base, path).await,
            (status, Some(expected.to_owned())),
            "{path}"
        );
    }
}

#[tokio::test]
async fn local_server_has_no_worker_cache_header() {
    let base = serve("").await;

    let response = client_without_redirect()
        .get(format!("{base}/api/stations/zz"))
        .send()
        .await
        .expect("should reach the local server");

    assert!(response.headers().get("x-ubac-cache").is_none());
}
