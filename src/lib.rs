// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Ubac : stations de ski, cartes des pistes et bulletin neige à partir de données ouvertes.
//!
//! Le même routeur sert deux cibles : le binaire local (`src/main.rs`) et le Worker Cloudflare,
//! compilé en WebAssembly (point d'entrée `fetch` en bas de ce fichier).
use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{LazyLock, Once};

/// Station de ski, telle que décrite dans `stations.json`. Les valeurs sont approximatives.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Station {
    /// Adresse stable de la station, /station/{slug} : minuscules ASCII, chiffres et tirets,
    /// tirée du nom sans accents. Elle ne change plus une fois publiée.
    slug: String,
    nom: String,
    /// Code du pays, à deux lettres.
    pays: String,
    /// Latitude, en degrés.
    lat: f64,
    /// Longitude, en degrés.
    lon: f64,
    /// Altitude de référence, en mètres.
    alt: u32,
}

/// Fichier des stations, embarqué à la compilation : ajouter une station ne demande aucun
/// changement de code. L'ordre ne compte pas pour les adresses : une station est désignée par son
/// slug, /station/{slug}.
/// Les Pyrénées servent de premier jeu de données, avant d'autres massifs et pays.
const DONNEES_STATIONS: &str = include_str!("stations.json");

/// Lit la liste des stations à partir de son texte JSON.
fn lire_stations(texte: &str) -> serde_json::Result<Vec<Station>> {
    serde_json::from_str(texte)
}

/// Stations suivies, lues une seule fois, au premier accès.
///
/// La lecture ne peut pas échouer à l'exécution : le texte est figé dans le binaire à la
/// compilation, et le test `le_fichier_des_stations_est_lisible_et_sans_doublon` le lit en entier.
static STATIONS: LazyLock<Vec<Station>> = LazyLock::new(|| {
    lire_stations(DONNEES_STATIONS).expect("should parse the embedded stations.json")
});

/// Station désignée par son slug, s'il existe.
fn station_par_slug(slug: &str) -> Option<&'static Station> {
    STATIONS.iter().find(|s| s.slug == slug)
}

/// Slugs des stations aux anciennes adresses /station/{n}, n étant la position dans la liste
/// d'alors. Ces adresses ont été publiques : elles renvoient à l'adresse par slug. La liste est
/// figée, elle ne suit ni l'ordre ni les ajouts de `stations.json`.
const ANCIENNES_POSITIONS: [&str; 11] = [
    "la-pierre-saint-martin",
    "gourette",
    "cauterets",
    "luz-ardiden",
    "grand-tourmalet",
    "piau-engaly",
    "saint-lary",
    "peyragudes",
    "baqueira-beret",
    "ax-3-domaines",
    "les-angles",
];

/// Slug de la station qu'une ancienne adresse numérique désignait. Seule l'écriture d'origine
/// compte : « 3 », pas « 03 » ni « +3 ».
fn slug_ancienne_position(adresse: &str) -> Option<&'static str> {
    let n: usize = adresse.parse().ok()?;
    let slug = ANCIENNES_POSITIONS.get(n)?;
    (n.to_string() == adresse).then_some(slug)
}

/// Noms français des pays, par code à deux lettres, embarqués à la compilation. `pays.json` vient
/// du CLDR d'Unicode : cldr-json 49.0.0, `cldr-localenames-full/main/fr/territories.json`, sans les
/// variantes ni les codes qui ne désignent pas un pays. La table couvre tous les pays : une station
/// dans un pays nouveau ne demande aucun changement de code.
const DONNEES_PAYS: &str = include_str!("pays.json");

/// Lit la table des noms de pays à partir de son texte JSON.
fn lire_pays(texte: &str) -> serde_json::Result<BTreeMap<String, String>> {
    serde_json::from_str(texte)
}

/// Noms des pays, lus une seule fois, au premier accès.
///
/// La lecture ne peut pas échouer à l'exécution : le texte est figé dans le binaire à la
/// compilation, et le test `la_table_des_pays_est_lisible` le lit en entier.
static PAYS: LazyLock<BTreeMap<String, String>> =
    LazyLock::new(|| lire_pays(DONNEES_PAYS).expect("should parse the embedded pays.json"));

/// Nom d'un pays à partir de son code à deux lettres, sans égard à la casse ; à défaut, le code
/// lui-même.
fn nom_pays(code: &str) -> &str {
    PAYS.get(&code.to_ascii_uppercase())
        .map_or(code, String::as_str)
}

/// Ligne `const PAYS = {…};` du script partagé : les pays des stations, dans l'ordre du fichier,
/// avec les noms de `nom_pays`. Le navigateur n'a pas d'autre liste : il ne peut pas afficher un
/// autre nom que le serveur.
fn script_pays(stations: &[Station]) -> String {
    let mut codes: Vec<&str> = Vec::new();
    for s in stations {
        if !codes.contains(&s.pays.as_str()) {
            codes.push(&s.pays);
        }
    }
    let noms: Vec<String> = codes
        .iter()
        .map(|code| format!("{}:{}", Value::from(*code), Value::from(nom_pays(code))))
        .collect();
    format!("const PAYS = {{{}}};\n", noms.join(","))
}

/// Script partagé tel qu'il est servi : la ligne des pays, puis `commun.js`.
static SCRIPT_COMMUN: LazyLock<String> =
    LazyLock::new(|| script_pays(&STATIONS) + include_str!("commun.js"));

/// Texte sûr à poser dans une page HTML.
fn echappe(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Nombre écrit à la française, comme `toLocaleString('fr-FR')` : une espace fine insécable
/// sépare les milliers.
fn milliers(n: u32) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{}\u{202f}{:03}", n / 1000, n % 1000)
    }
}

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let client = reqwest::Client::builder().user_agent(concat!("ubac/", env!("CARGO_PKG_VERSION")));
    // Sur Workers, c'est la plateforme qui borne la durée des sous-requêtes.
    #[cfg(not(target_arch = "wasm32"))]
    let client = client.timeout(std::time::Duration::from_secs(15));
    client.build().expect("client HTTP")
});

/// Server log: stderr locally, the Worker console on Cloudflare.
fn journal(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    worker::console_error!("{message}");
}

/// Prévision d'une station pour un jour.
#[derive(Serialize)]
struct Jour {
    /// Neige au sol à midi.
    neige_cm: f64,
    /// Chute de neige prévue dans la journée.
    fraiche_cm: f64,
    vent_kmh: f64,
    temp_min: f64,
    temp_max: f64,
    /// Code météo WMO.
    code: u64,
}

/// Bulletin d'une station : la station et ses prévisions, jour par jour.
#[derive(Serialize)]
struct Bulletin {
    /// Écrite à plat : slug, nom, pays, lat, lon et alt sont au même niveau que `jours`. Le slug
    /// sert d'adresse à la fiche, /station/{slug}.
    #[serde(flatten)]
    station: &'static Station,
    jours: Vec<Jour>,
}

#[derive(Serialize)]
struct Reponse {
    dates: Vec<String>,
    stations: Vec<Bulletin>,
}

async fn json(url: &str) -> Result<Value> {
    Ok(CLIENT
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

/// Why the snow depth of a day could not be read from an Open-Meteo hourly series.
#[derive(Debug, PartialEq, Eq)]
enum SnowDepthError {
    /// `hourly.time` has no entry for this timestamp.
    TimestampNotFound(String),
    /// The entry exists, but `hourly.snow_depth` holds no number at its position.
    ValueMissing(String),
}

impl std::fmt::Display for SnowDepthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TimestampNotFound(timestamp) => write!(f, "no hourly entry at {timestamp}"),
            Self::ValueMissing(timestamp) => write!(f, "no snow depth at {timestamp}"),
        }
    }
}

impl std::error::Error for SnowDepthError {}

/// Snow depth in metres at 12:00 local time on `date` (`YYYY-MM-DD`), read from the `hourly`
/// object of an Open-Meteo answer. The entry is found by its timestamp in `hourly.time`, never by
/// its position: a day does not have to hold 24 values.
fn snow_depth_at_noon(hourly: &Value, date: &str) -> Result<f64, SnowDepthError> {
    let noon = format!("{date}T12:00");
    let position = hourly["time"]
        .as_array()
        .and_then(|times| times.iter().position(|time| time.as_str() == Some(&noon)));
    let Some(position) = position else {
        return Err(SnowDepthError::TimestampNotFound(noon));
    };
    hourly["snow_depth"][position]
        .as_f64()
        .ok_or(SnowDepthError::ValueMissing(noon))
}

#[cfg(test)]
mod snow_depth_tests {
    use super::{SnowDepthError, snow_depth_at_noon};
    use serde_json::{Value, json};

    /// Synthetic answers whose local days have 24, 23 and 25 hours. See its `description`.
    const FIXTURE: &str = include_str!("../tests/fixtures/open-meteo-dst.json");

    /// Noon snow depth of every day of one answer of the fixture.
    fn noon_depths(answer: &str) -> Vec<(String, Result<f64, SnowDepthError>)> {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("should parse the fixture");
        let answer = &fixture[answer];
        answer["daily"]["time"]
            .as_array()
            .expect("should list the days")
            .iter()
            .map(|date| date.as_str().expect("should be a date").to_owned())
            .map(|date| {
                let depth = snow_depth_at_noon(&answer["hourly"], &date);
                (date, depth)
            })
            .collect()
    }

    #[test]
    fn noon_depth_is_read_on_and_after_a_23_hour_day() {
        let depths = noon_depths("spring_forward");

        assert_eq!(
            depths,
            [
                ("2026-03-28".to_owned(), Ok(0.12)),
                ("2026-03-29".to_owned(), Ok(0.35)),
                ("2026-03-30".to_owned(), Ok(0.59)),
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
                ("2026-10-24".to_owned(), Ok(0.12)),
                ("2026-10-25".to_owned(), Ok(0.37)),
                ("2026-10-26".to_owned(), Ok(0.61)),
            ],
            "a fixed index would read 0.36 and 0.60, the 11:00 values"
        );
    }

    #[test]
    fn a_day_without_a_noon_entry_is_an_error() {
        let hourly =
            json!({"time": ["2026-03-28T11:00", "2026-03-28T13:00"], "snow_depth": [0.1, 0.2]});

        let depth = snow_depth_at_noon(&hourly, "2026-03-28");

        assert_eq!(
            depth,
            Err(SnowDepthError::TimestampNotFound(
                "2026-03-28T12:00".to_owned()
            ))
        );
    }

    #[test]
    fn a_missing_time_series_is_an_error() {
        let hourly = json!({"snow_depth": [0.1]});

        let depth = snow_depth_at_noon(&hourly, "2026-03-28");

        assert_eq!(
            depth,
            Err(SnowDepthError::TimestampNotFound(
                "2026-03-28T12:00".to_owned()
            ))
        );
    }

    #[test]
    fn a_null_or_absent_depth_is_an_error() {
        let null = json!({"time": ["2026-03-28T12:00"], "snow_depth": [null]});
        let short = json!({"time": ["2026-03-28T11:00", "2026-03-28T12:00"], "snow_depth": [0.1]});
        let expected = Err(SnowDepthError::ValueMissing("2026-03-28T12:00".to_owned()));

        assert_eq!(snow_depth_at_noon(&null, "2026-03-28"), expected);
        assert_eq!(snow_depth_at_noon(&short, "2026-03-28"), expected);
    }
}

/// Prévisions sur 7 jours de toutes les stations, en un seul appel à Open-Meteo.
/// Jours que toutes les stations ont en commun. Avec `timezone=auto`, Open-Meteo compte les jours
/// de chaque station dans son propre fuseau : au même instant, le premier jour n'est pas le même
/// partout. Rend ces dates et, pour chaque station, la position de la première dans ses jours.
fn jours_communs(meteo: &[Value]) -> Result<(Vec<String>, Vec<usize>)> {
    let mut listes = Vec::new();
    for m in meteo {
        let jours: Vec<&str> = m["daily"]["time"]
            .as_array()
            .context("dates absentes")?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        listes.push(jours);
    }
    let dates: Vec<String> = listes
        .first()
        .context("aucune station dans la réponse")?
        .iter()
        .filter(|date| listes.iter().all(|jours| jours.contains(date)))
        .map(|date| (*date).to_owned())
        .collect();
    let premiere = dates.first().context("aucun jour commun aux stations")?;
    let debuts = listes
        .iter()
        .map(|jours| jours.iter().position(|date| date == premiere))
        .collect::<Option<Vec<_>>>()
        .context("premier jour absent d'une station")?;
    Ok((dates, debuts))
}

/// Prévisions sur 7 jours de toutes les stations, en un seul appel à Open-Meteo. Deux stations
/// de fuseaux éloignés n'ont que 6 jours en commun pendant une partie de la journée.
async fn previsions() -> Result<Reponse> {
    let liste = |f: fn(&Station) -> String| STATIONS.iter().map(f).collect::<Vec<_>>().join(",");
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&elevation={}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=auto",
        liste(|s| s.lat.to_string()),
        liste(|s| s.lon.to_string()),
        liste(|s| s.alt.to_string()),
    );
    let meteo = json(&url).await?;
    let meteo = meteo.as_array().context("réponse Open-Meteo inattendue")?;
    anyhow::ensure!(
        meteo.len() == STATIONS.len(),
        "Open-Meteo a répondu pour {} stations sur {}",
        meteo.len(),
        STATIONS.len()
    );

    let (dates, debuts) = jours_communs(meteo)?;

    let mut stations = Vec::new();
    for ((station, m), debut) in STATIONS.iter().zip(meteo).zip(&debuts) {
        let jour = |cle: &str, j: usize| {
            m["daily"][cle][debut + j]
                .as_f64()
                .with_context(|| format!("{cle} absent pour {}", station.nom))
        };
        let mut jours = Vec::new();
        for j in 0..dates.len() {
            jours.push(Jour {
                neige_cm: snow_depth_at_noon(&m["hourly"], &dates[j])
                    .with_context(|| format!("neige absente pour {}", station.nom))?
                    * 100.0,
                fraiche_cm: jour("snowfall_sum", j)?,
                vent_kmh: jour("wind_speed_10m_max", j)?,
                temp_min: jour("temperature_2m_min", j)?,
                temp_max: jour("temperature_2m_max", j)?,
                code: m["daily"]["weather_code"][debut + j]
                    .as_u64()
                    .with_context(|| format!("code météo absent pour {}", station.nom))?,
            });
        }
        stations.push(Bulletin { station, jours });
    }
    Ok(Reponse { dates, stations })
}

#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn api() -> Result<Json<Reponse>, StatusCode> {
    previsions().await.map(Json).map_err(|e| {
        journal(&format!("erreur : {e:#}"));
        StatusCode::BAD_GATEWAY
    })
}

/// Basemap style, hosted by Carto.
const CARTO_STYLE: &str = "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json";

/// Makes sure the missing Carto key is logged only once.
static CARTO_KEY_MISSING: Once = Once::new();

/// Upstream URL of the Carto style. With no key there is no `key` parameter at all; with a key,
/// `Url` percent-encodes it, so none of its characters can change the meaning of the URL.
fn carto_style_url(key: &str) -> reqwest::Url {
    let mut url = reqwest::Url::parse(CARTO_STYLE).expect("should parse the Carto style URL");
    if !key.is_empty() {
        url.query_pairs_mut().append_pair("key", key);
    }
    url
}

async fn accueil() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

/// Tells whether `host` is a plain `host` or `host:port`. It comes from the request, so anything
/// else (user info, path, spaces, markup) is refused before it is written into a page.
fn host_is_sound(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// Origin of the request, such as `https://ubac.example`, for the absolute URLs of the head:
/// Open Graph only accepts `http://` or `https://` URLs in `og:url`. On Cloudflare the request
/// URI is absolute and gives the origin. The local server only receives a path and speaks plain
/// HTTP: the origin is then `http://` and the `Host` header. `None` when no sound host is found.
fn origin(uri: &Uri, headers: &HeaderMap) -> Option<String> {
    let (scheme, host) = match (uri.scheme_str(), uri.authority()) {
        (Some(scheme), Some(authority)) => (scheme, authority.as_str()),
        _ => ("http", headers.get(header::HOST)?.to_str().ok()?),
    };
    host_is_sound(host).then(|| format!("{scheme}://{host}"))
}

/// Page du bulletin d'un pays, si une station au moins s'y trouve. Le nom du pays est écrit ici,
/// côté serveur : le titre est lisible avant que les prévisions n'arrivent.
/// `origin` starts the canonical URL, /pays/{code} in lowercase; empty, the URL is the path alone.
fn page_pays(code: &str, origin: &str) -> Option<String> {
    let station = STATIONS
        .iter()
        .find(|s| s.pays.eq_ignore_ascii_case(code))?;
    let url = format!("{origin}/pays/{}", station.pays.to_ascii_lowercase());
    Some(
        include_str!("pays.html")
            .replace("__PAYS__", &echappe(nom_pays(&station.pays)))
            .replace("__URL__", &echappe(&url)),
    )
}

/// Page d'une station. Nom, pays et altitude sont connus sans appel réseau : ils sont écrits ici,
/// et seuls les chiffres de la météo arrivent ensuite dans le navigateur.
/// `origin` starts the canonical URL, /station/{slug}; empty, the URL is the path alone.
fn page_station(slug: &str, origin: &str) -> Option<String> {
    station_par_slug(slug).map(|station| station_html(station, origin))
}

/// HTML of the page of `station`. Every value written into it is escaped, in the head (title,
/// description, Open Graph tags, canonical URL) as in the body.
fn station_html(station: &Station, origin: &str) -> String {
    let url = format!("{origin}/station/{}", station.slug);
    include_str!("station.html")
        .replace("__NOM__", &echappe(&station.nom))
        .replace("__CODE__", &station.pays.to_ascii_lowercase())
        .replace("__PAYS__", &echappe(nom_pays(&station.pays)))
        .replace("__ALT__", &milliers(station.alt))
        .replace("__URL__", &echappe(&url))
}

/// Bulletin d'un pays : /pays/{code}, code à deux lettres, sans égard à la casse.
async fn pays(
    Path(code): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Html<String>, StatusCode> {
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_pays(&code, &origin)
        .map(Html)
        .ok_or(StatusCode::NOT_FOUND)
}

/// Page d'une station : /station/{slug}. Une ancienne adresse numérique, /station/{n}, est
/// redirigée pour de bon vers l'adresse par slug.
async fn fiche(Path(slug): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let origin = origin(&uri, &headers).unwrap_or_default();
    if let Some(page) = page_station(&slug, &origin) {
        return Html(page).into_response();
    }
    match slug_ancienne_position(&slug) {
        Some(slug) => Redirect::permanent(&format!("/station/{slug}")).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn style() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("style.css"),
    )
}

type Svg = ([(header::HeaderName, &'static str); 2], &'static str);

fn svg(image: &'static str) -> Svg {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        image,
    )
}

/// Logo du bandeau : la variante pour fond sombre.
async fn logo() -> Svg {
    svg(include_str!("../assets/logo/ubac-dark.svg"))
}

/// Icône d'onglet ; elle suit seule le thème clair ou sombre du navigateur.
async fn favicon() -> Svg {
    svg(include_str!("../assets/logo/favicon.svg"))
}

type Police = ([(header::HeaderName, &'static str); 2], &'static [u8]);

/// Polices des pages, servies par le site : le navigateur n'appelle plus Google Fonts. Le nom
/// du fichier porte la version de la police ; une nouvelle version change donc d'adresse, et le
/// navigateur peut garder le fichier un an sans le redemander.
async fn police(Path(fichier): Path<String>) -> Result<Police, StatusCode> {
    let octets: &'static [u8] = match fichier.as_str() {
        "bricolage-grotesque-1.001-latin.woff2" => {
            include_bytes!("../assets/fonts/bricolage-grotesque-1.001-latin.woff2")
        }
        "bricolage-grotesque-1.001-latin-ext.woff2" => {
            include_bytes!("../assets/fonts/bricolage-grotesque-1.001-latin-ext.woff2")
        }
        "dm-sans-4.004-latin.woff2" => include_bytes!("../assets/fonts/dm-sans-4.004-latin.woff2"),
        "dm-sans-4.004-latin-ext.woff2" => {
            include_bytes!("../assets/fonts/dm-sans-4.004-latin-ext.woff2")
        }
        _ => return Err(StatusCode::NOT_FOUND),
    };
    Ok((
        [
            (header::CONTENT_TYPE, "font/woff2"),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
        ],
        octets,
    ))
}

/// Script shared by the pages. It holds no key: the map loads its style from /map/style.json.
async fn commun() -> ([(header::HeaderName, &'static str); 1], &'static str) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        SCRIPT_COMMUN.as_str(),
    )
}

/// Relay of the Carto style: the key stays on the server, the browser only receives the JSON.
/// Carto serves the tiles, sprite and fonts of the style without a key, so the browser loads them
/// directly.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn map_style(
    State(carto_key): State<String>,
) -> Result<([(header::HeaderName, HeaderValue); 1], Vec<u8>), StatusCode> {
    let style = async {
        let response = CLIENT
            .get(carto_style_url(&carto_key))
            .send()
            .await?
            .error_for_status()?;
        let content_type = response.headers().get(header::CONTENT_TYPE).cloned();
        Ok::<_, reqwest::Error>((content_type, response.bytes().await?))
    };
    // `without_url`: the upstream URL holds the key, which must not end up in the log.
    let (content_type, style) = style.await.map_err(|e| {
        journal(&format!("Carto style: {}", e.without_url()));
        StatusCode::BAD_GATEWAY
    })?;
    let content_type =
        content_type.unwrap_or(HeaderValue::from_static("application/json; charset=utf-8"));
    Ok(([(header::CONTENT_TYPE, content_type)], style.to_vec()))
}

/// Zoom le plus fin des tuiles de pistes, le même que le `maxzoom` de la carte dans `commun.js`.
const ZOOM_MAX: u8 = 18;

/// Dit si `z`, `x`, `y` désignent une tuile qui existe : au zoom `z`, la grille compte 2^z tuiles
/// de côté.
fn tuile_existe(z: u8, x: u32, y: u32) -> bool {
    if z > ZOOM_MAX {
        return false;
    }
    let cote = 1u32 << z;
    x < cote && y < cote
}

/// Relais des tuiles OpenSnowMap : la carte 3D les charge ainsi depuis la même origine.
/// Une tuile qui n'existe pas reçoit un 404 sans appel à OpenSnowMap.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn pistes(
    Path((z, x, y)): Path<(u8, u32, u32)>,
) -> Result<([(header::HeaderName, &'static str); 2], Vec<u8>), StatusCode> {
    if !tuile_existe(z, x, y) {
        return Err(StatusCode::NOT_FOUND);
    }
    let url = format!("https://tiles.opensnowmap.org/pistes/{z}/{x}/{y}.png");
    let image = async {
        CLIENT
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await
    };
    let image = image.await.map_err(|e| {
        journal(&format!("tuile {z}/{x}/{y} : {e}"));
        StatusCode::BAD_GATEWAY
    })?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        image.to_vec(),
    ))
}

/// Météo détaillée d'une station, pour sa fiche : /api/meteo/{slug}.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn meteo(Path(slug): Path<String>) -> Result<Json<Value>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&elevation={}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=auto",
        station.lat, station.lon, station.alt,
    );
    let previsions = json(&url).await.map_err(|e| {
        journal(&format!("météo {} : {e:#}", station.nom));
        StatusCode::BAD_GATEWAY
    })?;
    Ok(Json(serde_json::json!({
        "nom": station.nom,
        "pays": station.pays,
        "lat": station.lat,
        "lon": station.lon,
        "alt": station.alt,
        "meteo": previsions,
    })))
}

/// Routes of the site. `carto_key` comes from `CARTO_KEY`: an environment variable locally, a
/// Worker secret on Cloudflare. It is optional and never leaves the server: only the
/// /map/style.json relay uses it.
pub fn routeur(carto_key: &str) -> Router {
    let carto_key = carto_key.trim();
    if carto_key.is_empty() {
        CARTO_KEY_MISSING.call_once(|| {
            journal("CARTO_KEY is missing or empty: the Carto style is requested without a key");
        });
    }
    Router::new()
        .route("/", get(accueil))
        .route("/pays/{code}", get(pays))
        .route("/station/{slug}", get(fiche))
        .route("/style.css", get(style))
        .route("/commun.js", get(commun))
        .route("/logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/fonts/{fichier}", get(police))
        .route("/api/stations", get(api))
        .route("/api/meteo/{slug}", get(meteo))
        .route("/pistes/{z}/{x}/{y}", get(pistes))
        .route("/map/style.json", get(map_style))
        .with_state(carto_key.to_owned())
}

/// Point d'entrée du Worker Cloudflare : chaque requête passe par le routeur axum.
#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
async fn fetch(
    requete: worker::HttpRequest,
    env: worker::Env,
    _ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use tower_service::Service;
    let cle = env
        .secret("CARTO_KEY")
        .map(|secret| secret.to_string())
        .unwrap_or_default();
    Ok(routeur(&cle).call(requete).await?)
}

#[cfg(test)]
mod tests {
    use super::{
        ANCIENNES_POSITIONS, Bulletin, DONNEES_PAYS, DONNEES_STATIONS, STATIONS, Station, ZOOM_MAX,
        carto_style_url, commun, echappe, host_is_sound, jours_communs, lire_pays, lire_stations,
        milliers, nom_pays, origin, page_pays, page_station, script_pays, slug_ancienne_position,
        station_html, station_par_slug, tuile_existe,
    };
    use axum::http::{HeaderMap, HeaderValue, Uri, header};
    use serde_json::{Value, json};
    use std::collections::HashSet;

    #[test]
    fn le_fichier_des_stations_est_lisible_et_sans_doublon() {
        let stations = lire_stations(DONNEES_STATIONS).expect("should parse stations.json");

        assert!(!stations.is_empty(), "aucune station dans le fichier");
        let mut noms = HashSet::new();
        let mut positions = HashSet::new();
        for s in &stations {
            assert!(!s.nom.trim().is_empty(), "station sans nom");
            assert!(
                (-90.0..=90.0).contains(&s.lat) && (-180.0..=180.0).contains(&s.lon),
                "coordonnées hors bornes : {}",
                s.nom
            );
            assert!(
                noms.insert((s.nom.to_lowercase(), s.pays.to_uppercase())),
                "station en double : {} ({})",
                s.nom,
                s.pays
            );
            assert!(
                positions.insert((s.lat.to_bits(), s.lon.to_bits())),
                "coordonnées en double : {}",
                s.nom
            );
        }
    }

    #[test]
    fn les_slugs_sont_uniques_et_bien_formes() {
        let stations = lire_stations(DONNEES_STATIONS).expect("should parse stations.json");

        let mut slugs = HashSet::new();
        for s in &stations {
            assert!(!s.slug.is_empty(), "station sans slug : {}", s.nom);
            assert!(
                s.slug
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "slug hors minuscules ASCII, chiffres et tirets : {}",
                s.slug
            );
            assert!(
                !s.slug.starts_with('-') && !s.slug.ends_with('-') && !s.slug.contains("--"),
                "tiret en trop dans le slug : {}",
                s.slug
            );
            assert!(
                slug_ancienne_position(&s.slug).is_none(),
                "slug pris pour une ancienne adresse numérique : {}",
                s.slug
            );
            assert!(slugs.insert(s.slug.as_str()), "slug en double : {}", s.slug);
        }
    }

    #[test]
    fn station_par_slug_ne_depend_pas_de_l_ordre() {
        for s in STATIONS.iter().rev() {
            let trouvee = station_par_slug(&s.slug).expect("station du fichier");
            assert_eq!(trouvee.nom, s.nom, "mauvaise station pour {}", s.slug);
        }
        assert!(station_par_slug("inconnue").is_none());
        assert!(station_par_slug("Gourette").is_none(), "la casse compte");
        assert!(
            station_par_slug("3").is_none(),
            "une position n'est pas un slug"
        );
    }

    #[test]
    fn les_anciennes_positions_menent_a_une_station() {
        for (n, slug) in ANCIENNES_POSITIONS.iter().enumerate() {
            assert_eq!(slug_ancienne_position(&n.to_string()), Some(*slug));
            assert!(
                station_par_slug(slug).is_some(),
                "ancienne adresse {n} sans station : {slug}"
            );
        }
        assert_eq!(slug_ancienne_position("1"), Some("gourette"));
        assert_eq!(slug_ancienne_position("8"), Some("baqueira-beret"));
        for adresse in ["11", "01", "+1", "-1", "", "gourette"] {
            assert_eq!(slug_ancienne_position(adresse), None, "adresse {adresse:?}");
        }
    }

    #[test]
    fn lire_stations_refuse_un_fichier_mal_forme() {
        assert!(lire_stations("").is_err(), "texte vide");
        assert!(
            lire_stations(r#"[{"nom": "Gourette"}]"#).is_err(),
            "champs absents"
        );
        assert!(
            lire_stations(
                r#"[{"nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800}]"#
            )
            .is_err(),
            "slug absent"
        );
        assert!(
            lire_stations(
                r#"[{"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "massif": "x"}]"#
            )
            .is_err(),
            "champ inconnu"
        );
    }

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

    #[test]
    fn page_station_ecrit_le_nom_le_pays_et_l_altitude() {
        let page = page_station("la-pierre-saint-martin", "").expect("station du fichier");
        assert!(page.contains("<h1 class=\"mot\">La Pierre Saint-Martin</h1>"));
        assert!(page.contains("<title>Ubac : La Pierre Saint-Martin, météo et pistes</title>"));
        assert!(page.contains("href=\"/pays/fr\">← France : toutes les stations</a>"));
        assert!(page.contains("Prévisions vers 1\u{202f}850 m"));
        assert!(!page.contains("__"), "il reste un repère non remplacé");
    }

    #[test]
    fn page_station_inconnue() {
        assert!(page_station("inconnue", "").is_none());
        assert!(
            page_station("0", "").is_none(),
            "une position n'est pas un slug"
        );
    }

    #[test]
    fn page_pays_ecrit_le_nom_sans_egard_a_la_casse() {
        for code in ["es", "ES"] {
            let page = page_pays(code, "").expect("pays suivi");
            assert!(page.contains("<title>Ubac : bulletin neige, Espagne</title>"));
            assert!(page.contains("Espagne : le bulletin neige, <em>jour par jour.</em>"));
            assert!(!page.contains("__"), "il reste un repère non remplacé");
        }
        assert!(page_pays("xx", "").is_none());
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

    #[test]
    fn station_pages_have_their_own_title_and_description() {
        let gourette = page_station("gourette", "https://ubac.example").expect("known station");
        let baqueira =
            page_station("baqueira-beret", "https://ubac.example").expect("known station");

        assert!(gourette.contains("<title>Ubac : Gourette, météo et pistes</title>"));
        assert!(baqueira.contains("<title>Ubac : Baqueira Beret, météo et pistes</title>"));
        assert_eq!(
            head_content(&gourette, "name=\"description\""),
            "Gourette (France) : neige prévue et météo sur 7 jours vers 1\u{202f}800 m \
             d’altitude, avec la carte des pistes de la station."
        );
        assert_ne!(
            head_content(&gourette, "name=\"description\""),
            head_content(&baqueira, "name=\"description\""),
            "two stations share a description"
        );
        for page in [&gourette, &baqueira] {
            assert_eq!(
                head_content(page, "property=\"og:description\""),
                head_content(page, "name=\"description\""),
                "og:description differs from the description"
            );
        }
        assert_eq!(
            head_content(&baqueira, "property=\"og:title\""),
            "Ubac : Baqueira Beret, météo et pistes"
        );
    }

    #[test]
    fn station_page_points_to_its_canonical_url() {
        let page = page_station("gourette", "https://ubac.example").expect("known station");

        assert!(
            page.contains(
                "<link rel=\"canonical\" href=\"https://ubac.example/station/gourette\">"
            )
        );
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "https://ubac.example/station/gourette"
        );
        assert_eq!(head_content(&page, "property=\"og:type\""), "website");
    }

    #[test]
    fn country_page_has_its_own_head_and_a_lowercase_canonical_url() {
        let spain = page_pays("ES", "https://ubac.example").expect("known country");
        let france = page_pays("fr", "https://ubac.example").expect("known country");

        assert!(spain.contains("<link rel=\"canonical\" href=\"https://ubac.example/pays/es\">"));
        assert_eq!(
            head_content(&spain, "property=\"og:url\""),
            "https://ubac.example/pays/es"
        );
        assert_eq!(
            head_content(&spain, "property=\"og:title\""),
            "Ubac : bulletin neige, Espagne"
        );
        assert!(head_content(&spain, "name=\"description\"").contains("Espagne"));
        assert_ne!(
            head_content(&spain, "name=\"description\""),
            head_content(&france, "name=\"description\""),
            "two countries share a description"
        );
    }

    #[test]
    fn station_name_with_html_characters_is_escaped() {
        let station = Station {
            slug: "roc".to_owned(),
            nom: "Roc <b>\"d'Or\" & Cie</b>".to_owned(),
            pays: "FR".to_owned(),
            lat: 42.0,
            lon: 0.0,
            alt: 1500,
        };
        let escaped = "Roc &lt;b&gt;&quot;d'Or&quot; &amp; Cie&lt;/b&gt;";

        let page = station_html(&station, "https://ubac.example");

        assert!(
            !page.contains("<h1 class=\"mot\">Roc <b>"),
            "the name is written raw in the station heading"
        );
        assert!(!page.contains("\"d'Or\""), "a quote of the name is left");
        assert!(page.contains(&format!("<title>Ubac : {escaped}, météo et pistes</title>")));
        assert!(page.contains(&format!("<h1 class=\"mot\">{escaped}</h1>")));
        assert_eq!(
            head_content(&page, "property=\"og:title\""),
            format!("Ubac : {escaped}, météo et pistes")
        );
        for marker in ["name=\"description\"", "property=\"og:description\""] {
            assert!(
                head_content(&page, marker).starts_with(&format!("{escaped} (France)")),
                "{marker} does not carry the escaped name"
            );
        }
    }

    #[test]
    fn page_url_is_escaped() {
        let page = page_station("gourette", "http://a\"><script>&").expect("known station");

        assert!(!page.contains("<script>&"), "the origin is written raw");
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "http://a&quot;&gt;&lt;script&gt;&amp;/station/gourette"
        );
    }

    #[test]
    fn origin_comes_from_an_absolute_uri_or_from_the_host_header() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:3000"));
        let absolute = Uri::from_static("https://ubac.example/station/gourette");
        let path = Uri::from_static("/station/gourette");

        assert_eq!(
            origin(&absolute, &headers).as_deref(),
            Some("https://ubac.example"),
            "the absolute URI wins over the Host header"
        );
        assert_eq!(
            origin(&path, &headers).as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(origin(&path, &HeaderMap::new()), None, "no Host header");
    }

    #[test]
    fn origin_refuses_an_unsound_host() {
        let path = Uri::from_static("/");
        for host in [
            "",
            "a b",
            "a/b",
            "user@host",
            "a\"><script>",
            "a?b",
            "é.example",
        ] {
            let mut headers = HeaderMap::new();
            if let Ok(value) = HeaderValue::from_str(host) {
                headers.insert(header::HOST, value);
            }

            assert_eq!(origin(&path, &headers), None, "host {host:?}");
            assert!(!host_is_sound(host), "host {host:?}");
        }
        for host in ["ubac.example", "localhost:3000", "[::1]:3000"] {
            assert!(host_is_sound(host), "host {host:?}");
        }
    }

    #[test]
    fn chaque_station_a_un_pays_nomme() {
        for s in STATIONS.iter() {
            assert_ne!(nom_pays(&s.pays), s.pays, "pays sans nom : {}", s.pays);
        }
    }

    #[test]
    fn la_table_des_pays_est_lisible() {
        let pays = lire_pays(DONNEES_PAYS).expect("should parse pays.json");

        assert!(pays.len() > 200, "table des pays incomplète");
        for (code, nom) in &pays {
            assert!(
                code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()),
                "code hors deux majuscules ASCII : {code}"
            );
            assert!(!nom.trim().is_empty(), "pays sans nom : {code}");
        }
    }

    #[test]
    fn nom_pays_ignore_la_casse_et_rend_le_code_inconnu() {
        assert_eq!(nom_pays("FR"), "France");
        assert_eq!(nom_pays("es"), "Espagne");
        assert_eq!(nom_pays("QQ"), "QQ", "code sans pays");
        assert_eq!(nom_pays(""), "", "code vide");
    }

    #[test]
    fn un_pays_absent_du_fichier_a_un_nom_sans_changement_de_code() {
        let stations = lire_stations(
            r#"[
                {"slug": "grandvalira", "nom": "Grandvalira", "pays": "AD", "lat": 42.54, "lon": 1.73, "alt": 2100},
                {"slug": "verbier", "nom": "Verbier", "pays": "CH", "lat": 46.1, "lon": 7.23, "alt": 2200},
                {"slug": "pal-arinsal", "nom": "Pal Arinsal", "pays": "AD", "lat": 42.57, "lon": 1.48, "alt": 1900}
            ]"#,
        )
        .expect("should parse the test stations");
        for s in &stations {
            assert!(
                STATIONS.iter().all(|suivie| suivie.pays != s.pays),
                "{} est déjà dans stations.json : prendre un autre pays",
                s.pays
            );
        }

        let script = script_pays(&stations);

        assert_eq!(nom_pays("AD"), "Andorre");
        assert_eq!(nom_pays("CH"), "Suisse");
        assert_eq!(
            script,
            "const PAYS = {\"AD\":\"Andorre\",\"CH\":\"Suisse\"};\n"
        );
    }

    #[tokio::test]
    async fn le_script_partage_tient_ses_pays_du_serveur() {
        let (_, script) = commun().await;

        assert!(
            script.starts_with(&script_pays(&STATIONS)),
            "la ligne des pays ouvre le script"
        );
        assert_eq!(
            script.matches("const PAYS").count(),
            1,
            "une seule liste de pays"
        );
        for s in STATIONS.iter() {
            let entree = format!("{}:{}", json!(s.pays), json!(nom_pays(&s.pays)));
            assert!(script.contains(&entree), "pays absent du script : {entree}");
        }
    }

    /// Réponse d'Open-Meteo pour une station, réduite à ses jours.
    fn jours(dates: &[&str]) -> Value {
        json!({"daily": {"time": dates}})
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
            jours_communs(&[jours(&["2026-12-14"]), json!({"daily": {}})]).is_err(),
            "dates absentes"
        );
        assert!(
            jours_communs(&[jours(&["2026-12-14"]), jours(&["2026-12-16"])]).is_err(),
            "aucun jour commun"
        );
    }

    #[test]
    fn echappe_neutralise_le_html() {
        assert_eq!(echappe("a<b>&\"c\""), "a&lt;b&gt;&amp;&quot;c&quot;");
    }

    #[test]
    fn milliers_separe_par_une_espace_fine() {
        assert_eq!(milliers(950), "950");
        assert_eq!(milliers(2000), "2\u{202f}000");
        assert_eq!(milliers(1850), "1\u{202f}850");
    }

    #[test]
    fn carto_style_url_without_key_has_no_parameter() {
        let url = carto_style_url("");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json"
        );
        assert_eq!(url.query(), None, "no parameter expected without a key");
    }

    #[test]
    fn carto_style_url_holds_the_key() {
        let url = carto_style_url("abc-123_X.y");

        assert_eq!(
            url.as_str(),
            "https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json?key=abc-123_X.y"
        );
    }

    #[test]
    fn carto_style_url_encodes_the_key() {
        let key = "a&b=c#d é/?";

        let url = carto_style_url(key);

        assert_eq!(url.query(), Some("key=a%26b%3Dc%23d+%C3%A9%2F%3F"));
        assert_eq!(url.fragment(), None, "the key must not open a fragment");
        assert_eq!(
            url.host_str(),
            Some("basemaps.cartocdn.com"),
            "the key must not change the host"
        );
        let parameters: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(parameters, [("key".to_owned(), key.to_owned())]);
    }

    #[tokio::test]
    async fn shared_script_holds_no_key_and_no_placeholder() {
        let (_, script) = commun().await;

        assert!(!script.contains("__"), "a placeholder was left in place");
        assert!(!script.contains("CLE_CARTO"), "the key constant is back");
        assert!(!script.contains("key="), "a key parameter is left");
        assert!(
            !script.contains("cartocdn.com"),
            "the browser would call Carto without the relay"
        );
        assert!(script.contains("'/map/style.json'"), "style relay");
    }

    #[test]
    fn la_tuile_unique_du_zoom_zero_existe() {
        assert!(tuile_existe(0, 0, 0), "la tuile 0/0/0 couvre le monde");
        assert!(!tuile_existe(0, 1, 0), "x = 2^0 sort de la grille");
        assert!(!tuile_existe(0, 0, 1), "y = 2^0 sort de la grille");
    }

    #[test]
    fn le_zoom_est_borne_a_dix_huit() {
        assert_eq!(ZOOM_MAX, 18);
        assert!(tuile_existe(18, 0, 0), "le zoom 18 est servi");
        assert!(!tuile_existe(19, 0, 0), "le zoom 19 n'est pas servi");
        assert!(!tuile_existe(u8::MAX, 0, 0), "un zoom énorme est refusé");
    }

    #[test]
    fn la_grille_compte_deux_puissance_z_tuiles_de_cote() {
        for z in 0..=ZOOM_MAX {
            let cote = 1u32 << z;

            assert!(
                tuile_existe(z, cote - 1, cote - 1),
                "dernière tuile, zoom {z}"
            );
            assert!(!tuile_existe(z, cote, 0), "x = 2^z au zoom {z}");
            assert!(!tuile_existe(z, 0, cote), "y = 2^z au zoom {z}");
        }
        assert!(!tuile_existe(18, u32::MAX, u32::MAX), "x et y énormes");
    }

    #[test]
    fn une_tuile_des_pyrenees_existe() {
        // Tuile qui contient La Pierre Saint-Martin au zoom 14.
        assert!(tuile_existe(14, 8157, 6021));
    }
}
