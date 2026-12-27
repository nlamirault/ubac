// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Integration tests for ubac

/// Serves `router` on a free local port and returns its base URL.
async fn serve_router(router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("should bind a free local port");
    let address = listener
        .local_addr()
        .expect("should read the local address");
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// Serves the site without any other service and returns its base URL. The server writes the
/// forecast into the pages: with the real router, reading a page would call Open-Meteo. Here a
/// page is written without its forecast, and no test reaches another host.
async fn serve() -> String {
    serve_router(ubac_web::offline_router()).await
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
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/fr/resort/gourette"))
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
    let base = serve().await;

    let page = page(&format!("{base}/fr/resort/gourette")).await;

    assert!(
        page.contains(
            "<title>Gourette : neige et météo en haut et en bas des pistes · Ubac</title>"
        ),
        "the title does not name the station"
    );
}

#[tokio::test]
async fn two_station_pages_have_different_titles_and_descriptions() {
    let base = serve().await;

    let gourette = page(&format!("{base}/fr/resort/gourette")).await;
    let cauterets = page(&format!("{base}/fr/resort/cauterets")).await;

    assert!(
        gourette.contains(
            "<title>Gourette : neige et météo en haut et en bas des pistes · Ubac</title>"
        )
    );
    assert!(
        cauterets.contains(
            "<title>Cauterets : neige et météo en haut et en bas des pistes · Ubac</title>"
        )
    );
    let description = "name=\"description\"";
    assert!(head_content(&gourette, description).starts_with("Gourette (France)"));
    assert!(head_content(&cauterets, description).starts_with("Cauterets (France)"));
    assert_ne!(
        head_content(&gourette, description),
        head_content(&cauterets, description),
        "two stations share a description"
    );
}

// Issue #128: the region under the name links to its group on the page of the country, and
// each nearby resort links to its page in the language of the page: every link leads somewhere.
#[tokio::test]
async fn region_and_nearby_resorts_of_a_station_page_link_to_pages_that_answer() {
    let base = serve().await;

    for lang in ["fr", "en", "es"] {
        let station = page(&format!("{base}/{lang}/resort/gourette")).await;

        let region = station
            .split_once("<p class=\"lieu\">")
            .and_then(|(_, rest)| rest.split_once("</p>"))
            .map(|(line, _)| line)
            .expect("should say where the resort is");
        let (country, anchor) = region
            .split_once("<a href=\"")
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(href, _)| href)
            .and_then(|href| href.split_once('#'))
            .expect("should link the region");
        // The groups of the country page are written with its forecast, which this server
        // has not: the router tests read the group there.
        assert_eq!(country, format!("/{lang}/country/fr"));
        assert_eq!(anchor, "region-fr-64");
        page(&format!("{base}{country}")).await;

        let nearby = station
            .split_once("<ul class=\"voisines\">")
            .and_then(|(_, rest)| rest.split_once("</ul>"))
            .map(|(list, _)| list)
            .expect("should list the nearby resorts");
        let links: Vec<&str> = nearby
            .split("<a href=\"")
            .skip(1)
            .filter_map(|rest| rest.split_once('"').map(|(href, _)| href))
            .collect();
        assert_eq!(links.len(), 5, "{lang}: {nearby}");
        for link in links {
            assert!(link.starts_with(&format!("/{lang}/resort/")), "{link}");
            page(&format!("{base}{link}")).await;
        }
    }
}

// The server takes the origin from the Host header, which is the local address here.
#[tokio::test]
async fn station_and_country_pages_carry_an_absolute_canonical_url() {
    let base = serve().await;

    let station = page(&format!("{base}/fr/resort/gourette")).await;
    let country = page(&format!("{base}/fr/country/FR")).await;

    let url = format!("{base}/fr/resort/gourette");
    assert!(station.contains(&format!("<link rel=\"canonical\" href=\"{url}\">")));
    assert_eq!(head_content(&station, "property=\"og:url\""), url);
    let url = format!("{base}/fr/country/fr");
    assert!(country.contains(&format!("<link rel=\"canonical\" href=\"{url}\">")));
    assert_eq!(head_content(&country, "property=\"og:url\""), url);
}

// The About page needs no other service: the offline server answers it whole, and it is kept
// like the other pages.
#[tokio::test]
async fn about_page_is_served_whole_with_its_canonical_url() {
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/fr/about"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .expect("should carry a Cache-Control header"),
        "public, max-age=300"
    );
    let page = response.text().await.expect("should read the page");
    let url = format!("{base}/fr/about");
    assert!(page.contains("<title>Ubac : à propos, les sources de données</title>"));
    assert!(page.contains(&format!("<link rel=\"canonical\" href=\"{url}\">")));
    assert_eq!(head_content(&page, "property=\"og:url\""), url);
    assert!(
        !page.contains("indisponible"),
        "the About page waits for another service"
    );
    assert!(
        page.contains("<section id=\"sources\""),
        "the About page lacks its data sources"
    );
}

// Issue #127: the sitemap lists the whole URLs of the site that answers it, each page with its
// alternates; the pages it names answer, and so does the preview image their head names.
#[tokio::test]
async fn sitemap_lists_the_pages_of_the_site_that_serves_it() {
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/sitemap.xml"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let headers = response.headers();
    assert_eq!(
        headers
            .get(reqwest::header::CONTENT_TYPE)
            .expect("should carry a Content-Type header"),
        "application/xml; charset=utf-8"
    );
    assert_eq!(
        headers
            .get(reqwest::header::CACHE_CONTROL)
            .expect("should carry a Cache-Control header"),
        "public, max-age=86400"
    );
    let sitemap = response.text().await.expect("should read the sitemap");
    for path in [
        "/fr/",
        "/en/about",
        "/es/map",
        "/fr/country/ch",
        "/en/resort/gourette",
    ] {
        let entry = format!("<url><loc>{base}{path}</loc>");
        assert!(sitemap.contains(&entry), "the sitemap lacks {entry}");
        page(&format!("{base}{path}")).await;
    }
    assert!(sitemap.contains(&format!(
        "<xhtml:link rel=\"alternate\" hreflang=\"x-default\" href=\"{base}/fr/resort/gourette\"/>"
    )));
    assert!(!sitemap.contains("/search"), "the search page is noindex");

    let home = page(&format!("{base}/en/")).await;
    let image = head_content(&home, "property=\"og:image\"");
    assert_eq!(image, format!("{base}/ubac-preview.png"));
    let response = client_without_redirect()
        .get(image)
        .send()
        .await
        .expect("should reach the local server");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .expect("should carry a Content-Type header"),
        "image/png"
    );
}

// A Host header that is no plain host is not written into the page: the URL falls back to the
// path alone.
#[tokio::test]
async fn unsound_host_header_is_not_written_into_the_page() {
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/fr/resort/gourette"))
        .header(reqwest::header::HOST, "evil.example/\"><script>")
        .send()
        .await
        .expect("should reach the local server");

    let page = response.text().await.expect("should read the page");
    assert!(!page.contains("evil.example"), "the Host header is echoed");
    assert_eq!(
        head_content(&page, "property=\"og:url\""),
        "/fr/resort/gourette"
    );
}

#[tokio::test]
async fn unknown_slug_gives_404() {
    let base = serve().await;
    let client = client_without_redirect();

    for path in [
        "/fr/resort/inconnue",
        "/fr/resort/Gourette",
        "/fr/resort/11",
        "/api/forecast/inconnue",
        "/api/forecast/1",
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
    let base = serve().await;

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
    assert_eq!(location, "/fr/resort/gourette");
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

// The server writes the bulletin: the script of a country page asks for no forecast.
#[tokio::test]
async fn country_page_holds_its_bulletin_and_its_script_asks_for_none() {
    let base = serve().await;

    let country = page(&format!("{base}/fr/country/es")).await;
    let script = page(&format!("{base}/country.js")).await;

    assert!(
        country.contains("<script src=\"/country.js\"></script>"),
        "the country page does not load its script"
    );
    assert!(
        country.contains("<a href=\"/fr/country/es\" aria-current=\"page\">Espagne</a>"),
        "the server does not write the country selector"
    );
    for call in ["fetch(", "/api/"] {
        assert!(!script.contains(call), "country.js still holds {call}");
    }
}

/// The server writes every figure, and a dash for a missing one (`src/format.rs`): no script
/// formats a number or a date, and the home page has no script at all.
#[tokio::test]
async fn scripts_write_no_figure_of_the_forecast() {
    let base = serve().await;

    let home = page(&format!("{base}/fr/")).await;
    assert!(!home.contains("<script"), "the home page loads a script");
    assert_eq!(status("/home.js").await, reqwest::StatusCode::NOT_FOUND);
    // The kilometres of the domain were the last figure a script wrote: the server writes
    // them too since issue #127.
    for path in ["/common.js", "/country.js", "/station.js"] {
        let source = page(&format!("{base}{path}")).await;
        for call in ["toLocale", "Math.round", "nb(", "ciel("] {
            assert!(!source.contains(call), "{path} still holds {call}");
        }
    }
    for script in ["/common.js", "/country.js", "/station.js"] {
        let source = page(&format!("{base}{script}")).await;
        assert!(!source.contains("fr-FR"), "{script} still names a language");
    }
}

// Without Open-Meteo a page still answers, with its frame and the sentence of a failed forecast.
#[tokio::test]
async fn pages_answer_without_their_forecast_when_no_service_does() {
    let base = serve().await;

    for path in [
        "/fr/",
        "/fr/country/fr",
        "/fr/country/es",
        "/fr/resort/gourette",
    ] {
        let html = page(&format!("{base}{path}")).await;

        assert!(
            html.contains("<p>Prévisions indisponibles</p>"),
            "{path} does not say that the forecast is unavailable"
        );
        assert!(html.contains("<footer>"), "{path} lost its frame");
    }
}

// Issue #137: a country page shows today only. Its views of before lead for good to its page,
// in the language of their path and whatever their measure and their day, and the page shows no
// card of the day, no measure toggle and no day tabs.
#[tokio::test]
async fn country_views_redirect_to_the_one_page_of_the_country() {
    let base = serve().await;
    let client = client_without_redirect();

    for (path, address) in [
        ("/fr/country/fr/fresh", "/fr/country/fr"),
        ("/fr/country/fr/ground/0", "/fr/country/fr"),
        ("/en/country/FR/ground", "/en/country/fr"),
        ("/es/country/fr/fresh/3", "/es/country/fr"),
        ("/fr/country/fr/wind/7", "/fr/country/fr"),
    ] {
        let response = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(
            response.status(),
            reqwest::StatusCode::PERMANENT_REDIRECT,
            "{path}"
        );
        assert_eq!(
            response
                .headers()
                .get(reqwest::header::LOCATION)
                .expect("should carry a Location header"),
            address,
            "{path}"
        );
        let html = page(&format!("{base}{address}")).await;
        for block in ["class=\"fiche\"", "class=\"reglages\"", "id=\"detail\""] {
            assert!(!html.contains(block), "{address} still holds {block}");
        }
        assert!(
            html.contains(&format!(
                "<link rel=\"canonical\" href=\"{base}{address}\">"
            )),
            "{address} names another canonical URL"
        );
    }
    for path in [
        "/fr/country/zz/ground",
        "/de/country/fr/ground/2",
        "/fr/country/fr/ground/1/2",
    ] {
        assert_eq!(status(path).await, reqwest::StatusCode::NOT_FOUND, "{path}");
    }
}

#[tokio::test]
async fn scripts_hold_no_key_and_no_placeholder() {
    let key = "test-key-123";
    let maptiler_key = "placeholder-only";
    let keys = ubac_web::Keys {
        carto: key.to_owned(),
        maptiler: maptiler_key.to_owned(),
    };
    let base = serve_router(ubac_web::routeur(&keys)).await;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .expect("should build the HTTP client");

    let response = client
        .get(format!("{base}/common.js"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), reqwest::StatusCode::OK);
    let script = response.text().await.expect("should read common.js");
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
    // The MapTiler key reaches the browser in the relayed style only: no script holds it. The
    // pages are left out: with the public services of this router they would ask Open-Meteo.
    for path in ["/common.js", "/station.js"] {
        let body = page(&format!("{base}{path}")).await;
        for secret in [key, maptiler_key] {
            assert!(!body.contains(secret), "{path} holds a key");
        }
    }
}

/// Asks the router for a path and returns the status it answers with.
async fn status(path: &str) -> reqwest::StatusCode {
    let base = serve().await;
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
    let base = serve().await;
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
    let base = serve().await;
    let client = client_without_redirect();

    for chemin in [
        "/fr/",
        "/fr/about",
        "/fr/country/fr",
        "/fr/resort/gourette",
        "/style.css",
    ] {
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

// No service answers here and the local server has no Cache API. A page is therefore written
// without its forecast and is never kept; with it, a page is kept as long as the style sheet
// (`router_tests` reads that with a stand-in for Open-Meteo).
#[tokio::test]
async fn every_answer_of_the_local_server_carries_a_cache_control() {
    let base = serve().await;
    let ok = reqwest::StatusCode::OK;
    let not_found = reqwest::StatusCode::NOT_FOUND;
    let site = "public, max-age=300";
    let day = "public, max-age=86400";
    let year = "public, max-age=31536000, immutable";

    for (path, status, expected) in [
        ("/fr/", ok, "no-store"),
        ("/fr/country/fr", ok, "no-store"),
        ("/fr/resort/gourette", ok, "no-store"),
        (
            "/fr/country/fr/fresh",
            reqwest::StatusCode::PERMANENT_REDIRECT,
            day,
        ),
        (
            "/fr/country/fr/ground/2",
            reqwest::StatusCode::PERMANENT_REDIRECT,
            day,
        ),
        ("/style.css", ok, site),
        ("/common.js", ok, site),
        ("/home.js", not_found, "no-store"),
        ("/country.js", ok, site),
        ("/station.js", ok, site),
        ("/map.js", ok, site),
        ("/fr/map", ok, "no-store"),
        ("/fr/map/ground/2", ok, "no-store"),
        (
            "/fr/map/ground/0",
            reqwest::StatusCode::PERMANENT_REDIRECT,
            day,
        ),
        ("/fr/map/wind", not_found, "no-store"),
        ("/maplibre-gl-csp-5.24.2.js", ok, year),
        ("/maplibre-gl-csp-worker-5.24.2.js", ok, year),
        ("/maplibre-contour-0.2.0.js", ok, year),
        ("/maplibre-gl-5.24.2.css", ok, year),
        ("/logo.svg", ok, day),
        ("/favicon.svg", ok, day),
        ("/station/1", reqwest::StatusCode::PERMANENT_REDIRECT, day),
        ("/unknown", not_found, "no-store"),
        ("/fr/resort/unknown", not_found, "no-store"),
        ("/api/stations/zz", not_found, "no-store"),
        ("/api/forecast/unknown", not_found, "no-store"),
        ("/api/domain/unknown", not_found, "no-store"),
        ("/api/summary/unknown", not_found, "no-store"),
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
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/api/stations/zz"))
        .send()
        .await
        .expect("should reach the local server");

    assert!(response.headers().get("x-ubac-cache").is_none());
}

/// The security headers a browser receives from the local server, written out here and not read
/// from the code: a change of the policy has to be made on purpose, in both places.
const SECURITY_HEADERS: [(&str, &str); 6] = [
    (
        "content-security-policy",
        "default-src 'self'; script-src 'self'; style-src 'self'; \
         img-src 'self' data: blob: https://tiles.basemaps.cartocdn.com \
         https://tiles.mapterhorn.com \
         https://api.maptiler.com/tiles/satellite-v2/ \
         https://tiles.maptoolkit.org https://icons.maptoolkit.org \
         https://api.maptiler.com/resources/logo.svg \
         https://www.maptoolkit.org/assets/maptoolkit-attribution.png \
         https://upload.wikimedia.org/wikipedia/commons/thumb/; \
         connect-src 'self' https://tiles.basemaps.cartocdn.com \
         https://tiles.mapterhorn.com \
         https://api.maptiler.com/tiles/satellite-v2/ \
         https://tiles.maptoolkit.org https://icons.maptoolkit.org \
         https://styles.maptoolkit.org https://fonts.maptoolkit.org; \
         font-src 'self'; worker-src 'self'; object-src 'none'; base-uri 'none'; \
         form-action 'self'; frame-ancestors 'none'",
    ),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("strict-transport-security", "max-age=31536000"),
    (
        "permissions-policy",
        "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), \
         microphone=(), payment=(), usb=()",
    ),
    ("x-frame-options", "DENY"),
];

// The map of every station has a "near me" button: its answer alone allows the page, and no
// other origin, to ask for the position of the visitor. Every other header is unchanged.
#[tokio::test]
async fn only_the_map_page_may_ask_for_the_position_of_the_visitor() {
    let base = serve().await;
    let client = client_without_redirect();

    for path in ["/fr/map", "/en/map/ground", "/es/map/fresh/3"] {
        let response = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(response.status(), reqwest::StatusCode::OK, "{path}");
        for (name, expected) in SECURITY_HEADERS {
            let expected = expected.replace("geolocation=()", "geolocation=(self)");
            let values: Vec<&str> = response
                .headers()
                .get_all(name)
                .iter()
                .map(|value| value.to_str().expect("should be ASCII"))
                .collect();
            assert_eq!(values, [expected.as_str()], "{name} of {path}");
        }
    }
}

// None of these paths calls another service: the local server answers them by itself.
#[tokio::test]
async fn every_answer_of_the_local_server_carries_the_security_headers() {
    let base = serve().await;
    let client = client_without_redirect();
    let ok = reqwest::StatusCode::OK;
    let not_found = reqwest::StatusCode::NOT_FOUND;

    for (path, status) in [
        ("/fr/", ok),
        ("/fr/country/fr", ok),
        ("/fr/resort/gourette", ok),
        (
            "/fr/country/fr/ground",
            reqwest::StatusCode::PERMANENT_REDIRECT,
        ),
        (
            "/fr/country/fr/fresh/3",
            reqwest::StatusCode::PERMANENT_REDIRECT,
        ),
        ("/fr/country/zz/ground/7", not_found),
        ("/style.css", ok),
        ("/common.js", ok),
        ("/home.js", not_found),
        ("/country.js", ok),
        ("/station.js", ok),
        ("/map.js", ok),
        ("/fr/map/ground/7", not_found),
        ("/maplibre-gl-csp-5.24.2.js", ok),
        ("/maplibre-gl-csp-worker-5.24.2.js", ok),
        ("/maplibre-contour-0.2.0.js", ok),
        ("/maplibre-gl-5.24.2.css", ok),
        ("/logo.svg", ok),
        ("/favicon.svg", ok),
        ("/fonts/dm-sans-4.004-latin.woff2", ok),
        ("/station/1", reqwest::StatusCode::PERMANENT_REDIRECT),
        ("/unknown", not_found),
        ("/fr/resort/unknown", not_found),
        ("/api/stations/zz", not_found),
        ("/api/forecast/unknown", not_found),
        ("/api/domain/unknown", not_found),
        ("/api/summary/unknown", not_found),
        ("/pistes/19/0/0", not_found),
        ("/pistes/a/0/0", reqwest::StatusCode::BAD_REQUEST),
    ] {
        let response = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .expect("should reach the local server");

        assert_eq!(response.status(), status, "status of {path}");
        for (name, expected) in SECURITY_HEADERS {
            let values: Vec<&str> = response
                .headers()
                .get_all(name)
                .iter()
                .map(|value| value.to_str().expect("should be ASCII"))
                .collect();
            assert_eq!(values, [expected], "{name} of {path}");
        }
    }
}

/// No page sends the browser to another site for a script or a style sheet: MapLibre is served
/// by the site, and a page that shows a map loads its own script from a file.
#[tokio::test]
async fn no_page_loads_a_script_or_a_style_sheet_from_another_site() {
    let base = serve().await;

    for path in [
        "/fr/",
        "/fr/about",
        "/fr/country/fr",
        "/fr/resort/gourette",
        "/fr/map",
        "/fr/map/ground/2",
    ] {
        let html = page(&format!("{base}{path}")).await;

        assert!(!html.contains("jsdelivr"), "{path} still calls jsDelivr");
        assert!(
            !html.contains(" style=\""),
            "{path} holds a style attribute"
        );
        assert!(
            !html.contains("<script>"),
            "{path} holds an inline script, which the policy refuses"
        );
        // A block of structured data is a script element that loads nothing and that no
        // browser runs.
        for tag in html.split('<').filter(|tag| {
            (tag.starts_with("script") && !tag.starts_with("script type=\"application/ld+json\""))
                || tag.starts_with("link rel=\"stylesheet\"")
        }) {
            assert!(
                tag.contains(" src=\"/") || tag.contains(" href=\"/"),
                "{path} loads <{tag} from another site"
            );
            assert!(
                !tag.contains("=\"//"),
                "{path} loads <{tag} from another site"
            );
        }
    }
    for path in ["/fr/country/fr", "/fr/resort/gourette", "/fr/map"] {
        let html = page(&format!("{base}{path}")).await;
        assert!(
            html.contains("<script src=\"/maplibre-gl-csp-5.24.2.js\"></script>")
                && html.contains("<link rel=\"stylesheet\" href=\"/maplibre-gl-5.24.2.css\">"),
            "{path} does not load MapLibre from the site"
        );
    }
}

/// The station page asks the site for its pistes, by the slug the server wrote into the page, and
/// the server writes the summary: the browser calls no other service for them (Overpass and
/// Wikipedia, once), and the policy would refuse it.
#[tokio::test]
async fn station_page_asks_only_the_site_for_its_pistes() {
    let base = serve().await;
    let client = client_without_redirect();

    let response = client
        .get(format!("{base}/station.js"))
        .send()
        .await
        .expect("should reach the local server");
    let policy = response
        .headers()
        .get("content-security-policy")
        .expect("should carry a policy")
        .to_str()
        .expect("should be ASCII")
        .to_owned();
    let script = response.text().await.expect("should read the script");

    assert!(
        script.contains("fetch('/api/domain/' + slug)"),
        "station.js does not ask the site for the pistes"
    );
    assert!(
        !script.contains("/api/summary/"),
        "station.js still asks for the summary the server writes"
    );
    for host in ["overpass", "wikipedia.org"] {
        assert!(!script.contains(host), "station.js still names {host}");
        assert!(!policy.contains(host), "the policy still allows {host}");
    }
    // Issue #55: the official piste map is a link to the page of the ski area at Skimap.org.
    // Nothing is fetched from there, so the policy does not name it.
    assert!(
        script.contains("plan.dataset.skimap + encodeURIComponent(skimap)"),
        "station.js does not link the Skimap.org page of the ski area"
    );
    assert!(
        !policy.to_lowercase().contains("skimap"),
        "the policy allows Skimap.org, which a link does not need: {policy}"
    );
    assert!(
        policy.contains(
            "connect-src 'self' https://tiles.basemaps.cartocdn.com \
             https://tiles.mapterhorn.com \
             https://api.maptiler.com/tiles/satellite-v2/ \
             https://tiles.maptoolkit.org https://icons.maptoolkit.org \
             https://styles.maptoolkit.org https://fonts.maptoolkit.org;"
        ),
        "connect-src allows more than the site and the map: {policy}"
    );
}

/// The page holds the kilometres of its domain, which the server writes from the catalogue
/// (issue #127), and what the script needs to draw the map and to link to the piste maps.
/// Without Wikipedia, here, it says that the description is unavailable.
#[tokio::test]
async fn station_page_credits_its_sources_and_holds_what_its_script_needs() {
    let base = serve().await;

    let html = page(&format!("{base}/fr/resort/gourette")).await;

    for text in [
        "<li><span class=\"point novice\"></span><span>Vertes</span><b>4,5 km</b></li>",
        "<a href=\"https://openskimap.org/\">OpenSkiMap.org</a>",
        // Issue #55: hidden, and without an address, until the script knows the ski area. The
        // page holds the address of a ski area at Skimap.org, which the identifier ends.
        "<p id=\"plan-officiel\" class=\"spaced\" \
         data-skimap=\"https://skimap.org/skiareas/view/\" hidden>\
         <a class=\"bouton\" rel=\"noopener\">Plan des pistes officiel ›</a> \
         <span class=\"note\">sur Skimap.org</span></p>",
        "les contributeurs d’OpenStreetMap</a> (ODbL)",
        "<p>Description indisponible.</p>",
        "id=\"carte\" data-slug=\"gourette\" data-lat=\"42.958\" data-lon=\"-0.333\"",
        "<li><span class=\"point novice\"></span>Vertes</li>",
        "© OpenStreetMap",
    ] {
        assert!(html.contains(text), "the station page lost: {text}");
    }
    assert!(
        !html.contains("rayon de 4 km"),
        "the station page still warns about a radius the domain no longer has"
    );
}

/// The pistes of a station come with the site: the server of the tests can reach no other
/// service, and still answers them.
#[tokio::test]
async fn pistes_of_a_station_are_served_without_another_service() {
    let base = serve().await;

    let response = client_without_redirect()
        .get(format!("{base}/api/domain/gourette"))
        .send()
        .await
        .expect("should reach the local server");

    assert_eq!(response.status(), 200);
    assert_eq!(
        response
            .headers()
            .get("cache-control")
            .expect("should carry a Cache-Control header"),
        "public, max-age=86400"
    );
    let domain: serde_json::Value = response.json().await.expect("should be JSON");
    assert!(
        domain["km"]["remontee"].as_f64().is_some_and(|km| km > 0.0),
        "no lift in the domain of Gourette"
    );
    let way = &domain["ways"][0];
    assert!(way["category"].is_string() && way["line"][0][0].is_f64());
}
