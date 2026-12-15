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
use core::time::Duration;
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

/// `User-Agent` of every request to another service: the name and version of the project, then
/// its address as the contact, `<client name>/<version> (<contact information>)`. The Wikimedia
/// User-Agent policy asks for this form and refuses a generic agent; the public Overpass servers
/// ask for an agent "that identifies your app" (both read on 2026-12-15).
const USER_AGENT: &str = concat!(
    "ubac/",
    env!("CARGO_PKG_VERSION"),
    " (",
    env!("CARGO_PKG_REPOSITORY"),
    ")"
);

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let client = reqwest::Client::builder().user_agent(USER_AGENT);
    // Sur Workers, c'est la plateforme qui borne la durée des sous-requêtes.
    // The Overpass and Wikipedia requests set their own timeout, on both targets.
    #[cfg(not(target_arch = "wasm32"))]
    let client = client.timeout(Duration::from_secs(15));
    client.build().expect("client HTTP")
});

/// Server log: stderr locally, the Worker console on Cloudflare.
fn journal(message: &str) {
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{message}");
    #[cfg(target_arch = "wasm32")]
    worker::console_error!("{message}");
}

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
struct Reponse<'a> {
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

/// `Cache-Control` of the forecasts. Open-Meteo updates most of its models "Every hour" and the
/// others every 3 to 12 hours (open-meteo.com/en/docs, "Data Sources", read on 2026-12-15): half
/// an hour keeps a bulletin close to the latest run and well under the 10 000 calls a day of the
/// free tier.
const CACHE_FORECAST: &str = "public, max-age=1800";

/// `Cache-Control` of what only changes with a deployment and has no version in its address: the
/// pages, the style sheet, the shared script and the script of each page. They share one short lifetime because a page
/// calls functions of the script: a fresh page must not run long with a stale script.
const CACHE_SITE: &str = "public, max-age=300";

/// `Cache-Control` of what changes rarely: the logos, the piste tiles, the map style (Carto sends
/// `public, max-age=86400` with it, read on 2026-12-15) and the permanent redirects.
const CACHE_DAY: &str = "public, max-age=86400";

/// `Cache-Control` of the pistes and of the summary of a station. Pistes change about once a
/// season and the introduction of a Wikipedia article rarely: a week keeps the calls to Overpass
/// and Wikipedia to a few per station and per week, and a correction made in OpenStreetMap or in
/// Wikipedia shows within a week. The Worker stores the answer for the same time: `cache.put`
/// follows this `max-age`.
const CACHE_WEEK: &str = "public, max-age=604800";

/// `Cache-Control` of a file whose address holds its version, the fonts and MapLibre: a new version
/// has a new address, so the browser may keep the file a year without asking again.
const CACHE_YEAR: &str = "public, max-age=31536000, immutable";

/// `Cache-Control` of every answer that sets none: errors, unknown addresses and refused paths.
const CACHE_NONE: &str = "no-store";

/// An answer and its `Cache-Control` header.
type Cached<T> = ([(header::HeaderName, &'static str); 1], T);

/// `answer`, sent with `cache_control` as its `Cache-Control` header.
fn cached<T>(cache_control: &'static str, answer: T) -> Cached<T> {
    ([(header::CACHE_CONTROL, cache_control)], answer)
}

/// Open-Meteo forecast endpoint. The router keeps it in its state, so a test can point the
/// forecast routes at a local stand-in and never reach Open-Meteo.
const FORECAST_ENDPOINT: &str = "https://api.open-meteo.com/v1/forecast";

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
async fn api(
    State(upstream): State<Upstream>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations: Vec<&Station> = STATIONS.iter().collect();
    bulletin_response(&upstream.forecast_endpoint, &stations).await
}

/// Stations of a country, by its two-letter code, whatever its case.
fn stations_in_country(code: &str) -> Vec<&'static Station> {
    STATIONS
        .iter()
        .filter(|station| station.pays.eq_ignore_ascii_case(code))
        .collect()
}

/// Bulletin of the stations of one country: /api/stations/{code}. A country page asks for its own
/// stations only. A country without a station answers 404, before any call to Open-Meteo.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn api_country(
    State(upstream): State<Upstream>,
    Path(code): Path<String>,
) -> Result<Cached<Json<Reponse<'static>>>, StatusCode> {
    let stations = stations_in_country(&code);
    if stations.is_empty() {
        return Err(StatusCode::NOT_FOUND);
    }
    bulletin_response(&upstream.forecast_endpoint, &stations).await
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

async fn accueil() -> Cached<Html<&'static str>> {
    cached(CACHE_SITE, Html(include_str!("index.html")))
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
/// The page holds the origin of the request: it may be kept by a cache whose key holds the host,
/// as a browser or a proxy does, and it is never stored in the cache of the Worker.
async fn pays(
    Path(code): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Result<Cached<Html<String>>, StatusCode> {
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_pays(&code, &origin)
        .map(|page| cached(CACHE_SITE, Html(page)))
        .ok_or(StatusCode::NOT_FOUND)
}

/// Page d'une station : /station/{slug}. Une ancienne adresse numérique, /station/{n}, est
/// redirigée pour de bon vers l'adresse par slug.
async fn fiche(Path(slug): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let origin = origin(&uri, &headers).unwrap_or_default();
    if let Some(page) = page_station(&slug, &origin) {
        return cached(CACHE_SITE, Html(page)).into_response();
    }
    match slug_ancienne_position(&slug) {
        Some(slug) => {
            cached(CACHE_DAY, Redirect::permanent(&format!("/station/{slug}"))).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A text file embedded in the binary, with its `Content-Type` and `Cache-Control` headers.
type Text = ([(header::HeaderName, &'static str); 2], &'static str);

async fn style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_SITE),
        ],
        include_str!("style.css"),
    )
}

type Svg = Text;

fn svg(image: &'static str) -> Svg {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, CACHE_DAY),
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
            (header::CACHE_CONTROL, CACHE_YEAR),
        ],
        octets,
    ))
}

/// A script embedded in the binary, sent with `cache_control`.
fn script(cache_control: &'static str, source: &'static str) -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, cache_control),
        ],
        source,
    )
}

/// Script shared by the pages. It holds no key: the map loads its style from /map/style.json.
async fn commun() -> Text {
    script(CACHE_SITE, SCRIPT_COMMUN.as_str())
}

/// Script of the home page. The script of each page is a file and not a `<script>` block of the
/// page, so that the Content-Security-Policy can refuse every inline script.
async fn home_script() -> Text {
    script(CACHE_SITE, include_str!("home.js"))
}

/// Script of a country page.
async fn country_script() -> Text {
    script(CACHE_SITE, include_str!("country.js"))
}

/// Script of a station page.
async fn station_script() -> Text {
    script(CACHE_SITE, include_str!("station.js"))
}

/// MapLibre GL JS, served by the site: the browser no longer calls a CDN, and the policy names no
/// third-party origin for scripts. The files are the ones of the release, unchanged; see
/// `assets/maplibre/README.md`. This is the "CSP" build of MapLibre: its worker is a file of the
/// site, where the default build starts it from a `blob:` URL that the policy would have to allow.
/// The version is part of each address, as for the fonts.
async fn maplibre_script() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../assets/maplibre/maplibre-gl-csp-4.7.1.js"),
    )
}

/// Worker of MapLibre, started by `carteStation` in `commun.js`.
async fn maplibre_worker() -> Text {
    script(
        CACHE_YEAR,
        include_str!("../assets/maplibre/maplibre-gl-csp-worker-4.7.1.js"),
    )
}

/// Style sheet of MapLibre.
async fn maplibre_style() -> Text {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, CACHE_YEAR),
        ],
        include_str!("../assets/maplibre/maplibre-gl-4.7.1.css"),
    )
}

/// Relay of the Carto style: the key stays on the server, the browser only receives the JSON.
/// Carto serves the tiles, sprite and fonts of the style without a key, so the browser loads them
/// directly. The answer holds no key either, so it can be cached under its public address.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn map_style(
    State(upstream): State<Upstream>,
) -> Result<([(header::HeaderName, HeaderValue); 2], Vec<u8>), StatusCode> {
    let style = async {
        let response = CLIENT
            .get(carto_style_url(&upstream.carto_key))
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
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, HeaderValue::from_static(CACHE_DAY)),
        ],
        style.to_vec(),
    ))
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
/// OpenSnowMap sends its tiles with a `max-age` that varies from one answer to the next
/// (`Cache-Control: max-age=26297` and an `ETag`, read on 2026-12-15): the relay sets its own.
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
            (header::CACHE_CONTROL, CACHE_DAY),
        ],
        image.to_vec(),
    ))
}

/// Answer of /api/meteo/{slug}: the station and its forecast.
#[derive(Debug, Serialize)]
struct StationWeather<'a> {
    nom: &'a str,
    pays: &'a str,
    lat: f64,
    lon: f64,
    alt: u32,
    meteo: Forecast,
}

/// Météo détaillée d'une station, pour sa fiche : /api/meteo/{slug}.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn meteo(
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

/// Overpass API endpoint, the public instance. The router keeps it in its state, so a test can
/// point the piste route at a local stand-in and never reach Overpass.
const OVERPASS_ENDPOINT: &str = "https://overpass-api.de/api/interpreter";

/// Radius of the Overpass query around the coordinates of a station, in metres. `station.html`
/// tells the visitor about it ("dans un rayon de 4 km").
const DOMAIN_RADIUS_METRES: u32 = 4000;

/// Longest run of the Overpass query on the Overpass server, in seconds: the `[timeout:…]` of the
/// query.
const OVERPASS_QUERY_SECONDS: u32 = 25;

/// How long the server waits for Overpass. A request can wait 15 seconds for a slot on the
/// Overpass server ("Requests stay enqueued up to 15 seconds", Overpass manual, "Commons"), then
/// run for [`OVERPASS_QUERY_SECONDS`]; on 2026-12-15 the public instance took 35 to 40 seconds to
/// answer this query. The visitor does not wait for it: the page shows its forecast first and
/// asks for the pistes after.
const OVERPASS_TIMEOUT: Duration = Duration::from_secs(60);

/// Mean radius of the Earth in metres, the one MapLibre uses for `LngLat.distanceTo`: the
/// lengths are the ones the browser computed before the server did.
const EARTH_RADIUS_METRES: f64 = 6_371_008.8;

/// Overpass query for the downhill pistes and the lifts around a station, with the tags and the
/// geometry of each way.
fn overpass_query(station: &Station) -> String {
    let around = format!(
        "(around:{DOMAIN_RADIUS_METRES},{},{})",
        station.lat, station.lon
    );
    format!(
        "[out:json][timeout:{OVERPASS_QUERY_SECONDS}];\
         (way[\"piste:type\"=\"downhill\"]{around};way[\"aerialway\"]{around};);\
         out tags geom;"
    )
}

/// What is read from an Overpass answer in JSON. The other fields are skipped without being
/// kept: version, generator, and for each way its id, its bounds and most of its tags.
#[derive(Debug, Deserialize)]
struct OverpassAnswer {
    elements: Vec<OverpassWay>,
    /// Message of a query that failed while it ran: Overpass still answers 200, with the
    /// elements it had found so far (`Output_JSON::write_footer`, in the Overpass API source).
    remark: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OverpassWay {
    #[serde(default)]
    geometry: Vec<OverpassPoint>,
    #[serde(default)]
    tags: OverpassTags,
}

#[derive(Debug, Deserialize)]
struct OverpassPoint {
    lat: f64,
    lon: f64,
}

#[derive(Debug, Default, Deserialize)]
struct OverpassTags {
    aerialway: Option<String>,
    name: Option<String>,
    #[serde(rename = "piste:name")]
    piste_name: Option<String>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    #[serde(rename = "piste:difficulty")]
    difficulty: Option<String>,
}

/// Kind of a way of a ski domain: a lift, or a piste by its difficulty. The names in the JSON are
/// the keys of `PISTES` in `commun.js`, which holds the label and the colour of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum WayCategory {
    #[serde(rename = "novice")]
    Novice,
    #[serde(rename = "easy")]
    Easy,
    #[serde(rename = "intermediate")]
    Intermediate,
    #[serde(rename = "advanced")]
    Advanced,
    /// A piste with another difficulty (`expert`, `freeride`…) or with none.
    #[serde(rename = "autre")]
    Other,
    #[serde(rename = "remontee")]
    Lift,
}

impl OverpassTags {
    fn category(&self) -> WayCategory {
        if self.aerialway.is_some() {
            return WayCategory::Lift;
        }
        match self.difficulty.as_deref() {
            Some("novice") => WayCategory::Novice,
            Some("easy") => WayCategory::Easy,
            Some("intermediate") => WayCategory::Intermediate,
            Some("advanced") => WayCategory::Advanced,
            _ => WayCategory::Other,
        }
    }

    /// Name to show for the way: its name, else its piste name, else its reference.
    fn into_name(self) -> Option<String> {
        [self.name, self.piste_name, self.reference]
            .into_iter()
            .flatten()
            .find(|name| !name.is_empty())
    }
}

/// Distance between two points in metres, on a sphere: the formula of MapLibre's
/// `LngLat.distanceTo`.
fn distance_metres(from: &OverpassPoint, to: &OverpassPoint) -> f64 {
    let (from_lat, to_lat) = (from.lat.to_radians(), to.lat.to_radians());
    let cosine = from_lat.sin() * to_lat.sin()
        + from_lat.cos() * to_lat.cos() * (to.lon - from.lon).to_radians().cos();
    EARTH_RADIUS_METRES * cosine.min(1.0).acos()
}

/// A piste or a lift of the answer of /api/pistes/{slug}.
#[derive(Debug, Serialize)]
struct DomainWay {
    /// `null` for a way without a name: the page then shows the label of its category.
    name: Option<String>,
    category: WayCategory,
    /// Points of the way, each `[longitude, latitude]`: the coordinates of a GeoJSON LineString.
    line: Vec<[f64; 2]>,
}

/// Answer of /api/pistes/{slug}: what the station page shows of the Overpass answer, and nothing
/// else.
#[derive(Debug, Serialize)]
struct SkiDomain {
    /// Kilometres of ways of each category that has at least one way.
    km: BTreeMap<WayCategory, f64>,
    ways: Vec<DomainWay>,
}

/// Why the body of an Overpass answer could not be used.
#[derive(Debug)]
enum DomainError {
    /// The body is not the JSON of an Overpass answer.
    Json(serde_json::Error),
    /// The query failed while it ran: the elements are missing or incomplete.
    Remark(String),
}

impl core::fmt::Display for DomainError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Json(error) => write!(f, "unexpected Overpass answer: {error}"),
            Self::Remark(remark) => write!(f, "Overpass could not run the query: {remark}"),
        }
    }
}

impl core::error::Error for DomainError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Remark(_) => None,
        }
    }
}

impl From<serde_json::Error> for DomainError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Reads the body of an Overpass answer into the ski domain the station page shows. No network
/// here: the function is tested on a recorded answer.
///
/// An answer with a `remark` is refused even when it holds elements: stored for a week, it
/// would show a part of the domain as the whole. An answer without any element is a domain
/// without pistes, which the page says in its own words.
fn parse_domain(body: &str) -> Result<SkiDomain, DomainError> {
    let answer: OverpassAnswer = serde_json::from_str(body)?;
    if let Some(remark) = answer.remark {
        return Err(DomainError::Remark(remark));
    }
    let mut metres: BTreeMap<WayCategory, f64> = BTreeMap::new();
    let ways = answer
        .elements
        .into_iter()
        .map(|way| {
            let category = way.tags.category();
            let length: f64 = way
                .geometry
                .windows(2)
                .map(|pair| distance_metres(&pair[0], &pair[1]))
                .sum();
            *metres.entry(category).or_default() += length;
            DomainWay {
                name: way.tags.into_name(),
                category,
                line: way
                    .geometry
                    .iter()
                    .map(|point| [point.lon, point.lat])
                    .collect(),
            }
        })
        .collect();
    // To the metre: the page shows a tenth of a kilometre.
    let km = metres
        .into_iter()
        .map(|(category, metres)| (category, metres.round() / 1000.0))
        .collect();
    Ok(SkiDomain { km, ways })
}

/// Ski domain around `station`, asked to the Overpass API at `endpoint`.
async fn fetch_domain(endpoint: &str, station: &Station) -> Result<SkiDomain> {
    let body = CLIENT
        .post(endpoint)
        .timeout(OVERPASS_TIMEOUT)
        .form(&[("data", overpass_query(station))])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(parse_domain(&body)?)
}

/// Pistes and lifts around a station, read in OpenStreetMap through Overpass, for its page:
/// /api/pistes/{slug}. An unknown slug answers 404 before any call to Overpass.
///
/// The server reduces the Overpass answer instead of relaying its bytes. It has to read it in
/// any case, to refuse a failed query before the answer is stored for a week, and the page needs
/// a part of it: for Gourette on 2026-12-15, 81 kB from Overpass became 32 kB here, and for Grand
/// Tourmalet 117 kB became 48 kB. Reading and writing such an answer took 0.3 ms on a laptop,
/// far from megabytes of geometry and from the 10 ms of CPU a Worker of the free plan has per
/// request, and it happens once a week per station where the Worker cache stores.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn ski_domain(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<SkiDomain>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let domain = fetch_domain(&upstream.overpass_endpoint, station)
        .await
        .map_err(|e| {
            journal(&format!("pistes of {}: {e:#}", station.slug));
            StatusCode::BAD_GATEWAY
        })?;
    Ok(cached(CACHE_WEEK, Json(domain)))
}

/// MediaWiki Action API of the French Wikipedia. The router keeps it in its state, so a test can
/// point the summary route at a local stand-in and never reach Wikipedia.
const WIKIPEDIA_ENDPOINT: &str = "https://fr.wikipedia.org/w/api.php";

/// How long the server waits for Wikipedia, which answered this query in under a second on
/// 2026-12-15.
const WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(10);

/// What is read from the answer of the MediaWiki Action API, asked with `formatversion=2`. A
/// search without a result has no `query` at all.
#[derive(Debug, Deserialize)]
struct WikipediaAnswer {
    query: Option<WikipediaQuery>,
}

#[derive(Debug, Deserialize)]
struct WikipediaQuery {
    #[serde(default)]
    pages: Vec<WikipediaPage>,
}

#[derive(Debug, Deserialize)]
struct WikipediaPage {
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    fullurl: String,
}

/// Answer of /api/resume/{slug}: the introduction of the Wikipedia article about a station, with
/// what its attribution needs, the title and the address of the article (CC BY-SA).
#[derive(Debug, Serialize)]
struct Summary {
    title: String,
    extract: String,
    url: String,
}

/// Reads the body of a Wikipedia answer; `None` when the search found no article with a text.
/// The page writes the address of the article in a link: an address that is not `https://` is
/// no article. No network here: the function is tested on recorded answers.
fn parse_summary(body: &str) -> serde_json::Result<Option<Summary>> {
    let answer: WikipediaAnswer = serde_json::from_str(body)?;
    let page = answer
        .query
        .and_then(|query| query.pages.into_iter().next());
    Ok(page
        .filter(|page| !page.extract.is_empty() && page.fullurl.starts_with("https://"))
        .map(|page| Summary {
            title: page.title,
            extract: page.extract,
            url: page.fullurl,
        }))
}

/// Summary of the first article the French Wikipedia finds for `station`, asked at `endpoint`:
/// one request searches the article and reads the plain text of its introduction and its address.
async fn fetch_summary(endpoint: &str, station: &Station) -> Result<Option<Summary>> {
    let search = format!("{} station de ski", station.nom);
    let body = CLIENT
        .get(endpoint)
        .timeout(WIKIPEDIA_TIMEOUT)
        .query(&[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("generator", "search"),
            ("gsrsearch", search.as_str()),
            ("gsrlimit", "1"),
            ("prop", "extracts|info"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("inprop", "url"),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_summary(&body).context("unexpected Wikipedia answer")
}

/// Wikipedia summary of a station, for its page: /api/resume/{slug}. An unknown slug answers 404
/// before any call to Wikipedia. A station for which Wikipedia finds no article answers 404 too:
/// like every error it is not stored, so an article written later shows at once.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn summary(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let summary = fetch_summary(&upstream.wikipedia_endpoint, station)
        .await
        .map_err(|e| {
            journal(&format!("summary of {}: {e:#}", station.slug));
            StatusCode::BAD_GATEWAY
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(cached(CACHE_WEEK, Json(summary)))
}

/// Gives `Cache-Control: no-store` to an answer that has no `Cache-Control` header: every handler
/// sets its own on success, so what is left is an error, an unknown address or a refused path.
/// None of those may be kept, least of all a 502 that the next request can turn into an answer.
async fn no_store_by_default(mut response: Response) -> Response {
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static(CACHE_NONE));
    response
}

/// Host of everything the Carto style names: vector tiles, sprite and glyphs. Read in the style
/// that /map/style.json relays, on 2026-12-15. A style that names another host needs it here.
const CARTO_TILES: &str = "https://tiles.basemaps.cartocdn.com";

/// Terrain tiles of the 3D view, the `relief` source of `commun.js`. The path keeps the policy to
/// this one bucket: the host alone would allow every bucket of Amazon S3.
const TERRAIN_TILES: &str = "https://s3.amazonaws.com/elevation-tiles-prod/";

/// What the map loads from another origin. MapLibre fetches a tile or loads it as an image,
/// depending on the browser and on the tile: these sources are allowed for both.
const MAP_SOURCES: [&str; 2] = [CARTO_TILES, TERRAIN_TILES];

/// The Content-Security-Policy of the site, one directive per line below.
///
/// Scripts and style sheets only come from the site: no inline script, no inline style, no
/// `eval`, no third-party origin. The pages therefore hold no `<script>` block, no `style`
/// attribute and no `on…` attribute; the scripts set styles and handlers through the DOM, which
/// the policy does not restrict.
fn content_security_policy() -> String {
    let map = MAP_SOURCES.join(" ");
    [
        // Whatever has no directive below (media, frames, manifests…) only comes from the site.
        "default-src 'self'".to_owned(),
        "script-src 'self'".to_owned(),
        "style-src 'self'".to_owned(),
        // `data:`: the icons of the MapLibre style sheet. `blob:`: MapLibre turns a fetched tile
        // into an image through a `blob:` URL where `createImageBitmap` is missing.
        format!("img-src 'self' data: blob: {map}"),
        // The forecasts, the pistes and the summary of a station come from the site, which asks
        // Open-Meteo, Overpass and Wikipedia itself: the browser only fetches the map elsewhere.
        format!("connect-src 'self' {map}"),
        "font-src 'self'".to_owned(),
        "worker-src 'self'".to_owned(),
        "object-src 'none'".to_owned(),
        // No page has a `<base>` or a form: neither can be added to send a visitor elsewhere.
        "base-uri 'none'".to_owned(),
        "form-action 'none'".to_owned(),
        // No other site may show these pages in a frame (clickjacking).
        "frame-ancestors 'none'".to_owned(),
    ]
    .join("; ")
}

/// The policy as a header value, built once. The same value goes with every answer, the worker
/// script of MapLibre included: a browser applies to a worker the policy sent with its script, so
/// the tiles the worker fetches are allowed by `connect-src` there too.
static CONTENT_SECURITY_POLICY: LazyLock<HeaderValue> = LazyLock::new(|| {
    HeaderValue::from_str(&content_security_policy())
        .expect("should be a valid header value: the policy is visible ASCII")
});

/// `Strict-Transport-Security`: a browser that reached the site over HTTPS keeps to HTTPS for a
/// year. No `includeSubDomains` and no `preload`: both commit the whole domain the Worker is
/// attached to, which is not for this site to decide. Browsers ignore the header over plain
/// HTTP, so the local server sends it without effect.
const STRICT_TRANSPORT_SECURITY: &str = "max-age=31536000";

/// `Referrer-Policy`: another site (the tile hosts, a followed link) learns the origin of the
/// page and never its path; nothing is sent from HTTPS to HTTP.
const REFERRER_POLICY: &str = "strict-origin-when-cross-origin";

/// `Permissions-Policy`: the pages use none of these features, so no script, even one that
/// should not be there, can ask the visitor for them.
const PERMISSIONS_POLICY: &str = "accelerometer=(), camera=(), geolocation=(), gyroscope=(), \
    magnetometer=(), microphone=(), payment=(), usb=()";

/// Sets the security headers of an answer, over any value already there.
fn set_security_headers(headers: &mut HeaderMap) {
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        CONTENT_SECURITY_POLICY.clone(),
    );
    // The browser keeps to the `Content-Type` of the answer and never guesses another one.
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static(REFERRER_POLICY),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static(STRICT_TRANSPORT_SECURITY),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static(PERMISSIONS_POLICY),
    );
    // Same rule as `frame-ancestors 'none'`, for the browsers that do not read it.
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
}

/// Gives the security headers to every answer of the router: pages, files, API answers, errors
/// and unknown addresses alike. A header that only matters for a page is harmless elsewhere, and
/// one rule for all leaves no route to forget.
async fn security_headers(mut response: Response) -> Response {
    set_security_headers(response.headers_mut());
    response
}

/// Routes of the site. `carto_key` comes from `CARTO_KEY`: an environment variable locally, a
/// Worker secret on Cloudflare. It is optional and never leaves the server: only the
/// /map/style.json relay uses it.
pub fn routeur(carto_key: &str) -> Router {
    router_with(Upstream::public(carto_key))
}

/// What the handlers that call another service read from the state of the router.
#[derive(Clone)]
struct Upstream {
    /// Key of the Carto style, empty when there is none.
    carto_key: String,
    /// Address of the Open-Meteo forecast API.
    forecast_endpoint: String,
    /// Address of the Overpass API.
    overpass_endpoint: String,
    /// Address of the MediaWiki Action API of Wikipedia.
    wikipedia_endpoint: String,
}

impl Upstream {
    /// The public services the site calls, with `carto_key` for the Carto style.
    fn public(carto_key: &str) -> Self {
        Self {
            carto_key: carto_key.trim().to_owned(),
            forecast_endpoint: FORECAST_ENDPOINT.to_owned(),
            overpass_endpoint: OVERPASS_ENDPOINT.to_owned(),
            wikipedia_endpoint: WIKIPEDIA_ENDPOINT.to_owned(),
        }
    }
}

/// The routes of [`routeur`], which call the services of `upstream`: the public ones for the
/// site, local stand-ins for the tests.
fn router_with(upstream: Upstream) -> Router {
    if upstream.carto_key.is_empty() {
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
        .route("/home.js", get(home_script))
        .route("/country.js", get(country_script))
        .route("/station.js", get(station_script))
        .route("/maplibre-gl-csp-4.7.1.js", get(maplibre_script))
        .route("/maplibre-gl-csp-worker-4.7.1.js", get(maplibre_worker))
        .route("/maplibre-gl-4.7.1.css", get(maplibre_style))
        .route("/logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/fonts/{fichier}", get(police))
        .route("/api/stations", get(api))
        .route("/api/stations/{code}", get(api_country))
        .route("/api/meteo/{slug}", get(meteo))
        .route("/api/pistes/{slug}", get(ski_domain))
        .route("/api/resume/{slug}", get(summary))
        .route("/pistes/{z}/{x}/{y}", get(pistes))
        .route("/map/style.json", get(map_style))
        .layer(axum::middleware::map_response(no_store_by_default))
        .layer(axum::middleware::map_response(security_headers))
        .with_state(upstream)
}

/// Header that tells whether the Worker answered from its cache (`hit`) or asked upstream
/// (`miss`). It is absent from the routes the Worker does not cache and from the local server.
#[cfg(target_arch = "wasm32")]
const CACHE_STATUS: &str = "x-ubac-cache";

/// Key of a request in the cache of the Worker, when its answer is one the Worker stores: the
/// forecasts, the pistes and the summary of a station, the piste tiles and the map style, the
/// routes that call another service. A station is named by its slug, in the path: nothing the
/// answer depends on is in a query string. The
/// pages and the embedded files are not stored: building them costs less than a cache lookup, and
/// a page holds the origin of its request.
///
/// The key is the public address without its query string. No route reads a query string, so
/// `?n=1`, `?n=2`… cannot be used to go around the cache and spend the Open-Meteo quota or the
/// patience of Overpass. The key holds the host, so two domains of the Worker never share an
/// entry, and it never holds the Carto key, which only appears in the upstream URL of the map
/// style.
/// `None` for the other routes and for a URI without scheme and host.
#[cfg(any(target_arch = "wasm32", test))]
fn cache_key(uri: &Uri) -> Option<String> {
    let path = uri.path();
    let stored =
        path.starts_with("/api/") || path.starts_with("/pistes/") || path == "/map/style.json";
    if !stored {
        return None;
    }
    Some(format!(
        "{}://{}{path}",
        uri.scheme_str()?,
        uri.authority()?
    ))
}

/// Copy of an answer for the cache of the Worker: the same headers and body, with the status 200.
#[cfg(target_arch = "wasm32")]
fn cache_copy(headers: &HeaderMap, body: &[u8]) -> worker::Result<worker::Response> {
    let copy = worker::Headers::new();
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            copy.append(name.as_str(), value)?;
        }
    }
    Ok(worker::Response::from_bytes(body.to_vec())?.with_headers(copy))
}

/// Answers through the cache of the Worker (`caches.default`), under `key`.
///
/// The cache sits here, around the router, and not around each upstream call: one lookup answers
/// the request without parsing a forecast again, the key is a public address (the upstream URL of
/// the map style holds the Carto key), and a bulletin made of several Open-Meteo batches is stored
/// whole or not at all.
///
/// Only a 200 is stored, for the lifetime its `Cache-Control` gives: `cache.put` follows the
/// `max-age` of the answer it receives. The lookup uses the key alone, without the headers of the
/// request, so the cache always gives back the whole answer, never a 206 or a 304. A failure of
/// the cache is logged and the request goes on to the router: the cache is never needed to answer.
/// Where `caches.default` stores nothing (the dashboard editor, the previews), every request is a
/// miss and the site still works.
#[cfg(target_arch = "wasm32")]
async fn through_cache(
    key: String,
    requete: worker::HttpRequest,
    carto_key: &str,
    ctx: &worker::Context,
) -> worker::Result<Response> {
    use tower_service::Service;
    let status = header::HeaderName::from_static(CACHE_STATUS);
    let cache = worker::Cache::default();
    match cache.get(key.as_str(), false).await {
        Ok(Some(stored)) => {
            let mut response: Response = stored.into();
            // The copy did not go through the router: it gets the security headers of today, not
            // the ones it was stored with, which a deployment may have changed since.
            set_security_headers(response.headers_mut());
            response
                .headers_mut()
                .insert(status, HeaderValue::from_static("hit"));
            return Ok(response);
        }
        Ok(None) => {}
        Err(e) => journal(&format!("cache read {key}: {e}")),
    }
    let response = routeur(carto_key).call(requete).await?;
    if response.status() != StatusCode::OK {
        return Ok(response);
    }
    let (mut parts, body) = response.into_parts();
    let body = axum::body::to_bytes(body, usize::MAX)
        .await
        .map_err(|e| worker::Error::RustError(format!("answer body: {e}")))?;
    match cache_copy(&parts.headers, &body) {
        // `wait_until`: the answer leaves now, the Worker stays alive until the copy is stored.
        Ok(copy) => ctx.wait_until(async move {
            if let Err(e) = cache.put(key.as_str(), copy).await {
                journal(&format!("cache write {key}: {e}"));
            }
        }),
        Err(e) => journal(&format!("cache copy {key}: {e}")),
    }
    parts
        .headers
        .insert(status, HeaderValue::from_static("miss"));
    Ok(Response::from_parts(parts, axum::body::Body::from(body)))
}

/// Point d'entrée du Worker Cloudflare : chaque requête passe par le routeur axum.
/// A GET request for a route the Worker stores goes through its cache first.
#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
async fn fetch(
    requete: worker::HttpRequest,
    env: worker::Env,
    ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use tower_service::Service;
    let cle = env
        .secret("CARTO_KEY")
        .map(|secret| secret.to_string())
        .unwrap_or_default();
    let key = (requete.method() == axum::http::Method::GET)
        .then(|| cache_key(requete.uri()))
        .flatten();
    match key {
        Some(key) => through_cache(key, requete, &cle, &ctx).await,
        None => Ok(routeur(&cle).call(requete).await?),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ANCIENNES_POSITIONS, Bulletin, DONNEES_PAYS, DONNEES_STATIONS, Forecast, STATIONS, Station,
        ZOOM_MAX, carto_style_url, commun, echappe, host_is_sound, jours_communs, lire_pays,
        lire_stations, milliers, nom_pays, origin, page_pays, page_station, script_pays,
        slug_ancienne_position, station_html, station_par_slug, tuile_existe,
    };
    use axum::http::{HeaderMap, HeaderValue, Uri, header};
    use serde_json::json;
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

/// Offline tests of the Open-Meteo reading, on answers recorded on 2026-12-15 with the URL of
/// `forecast_url`, for La Pierre Saint-Martin, Gourette and Baqueira Beret, in that order.
#[cfg(test)]
mod forecast_tests {
    use super::{
        FORECAST_ENDPOINT, Forecast, ForecastError, Hourly, MAX_LOCATIONS_PER_REQUEST, Station,
        bulletins, forecast_url, forecasts_in_batches, lire_stations, parse_forecasts,
        snow_depth_at_noon, station_par_slug,
    };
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

/// Cache headers of the router, asked without a network: no test here reaches a route that calls
/// another service with a valid address.
#[cfg(test)]
mod cache_tests {
    use super::{
        CACHE_DAY, CACHE_FORECAST, CACHE_NONE, CACHE_SITE, CACHE_WEEK, cache_key, cached, routeur,
    };
    use axum::body::Body;
    use axum::http::{Request, StatusCode, Uri, header};
    use axum::response::IntoResponse;
    use tower::ServiceExt;

    /// Status and `Cache-Control` header of the answer of the router to a GET on `path`.
    async fn cache_control(path: &str) -> (StatusCode, Option<String>) {
        let request = Request::builder()
            .uri(path)
            .header(header::HOST, "ubac.example")
            .body(Body::empty())
            .expect("should build the request");
        let response = routeur("")
            .oneshot(request)
            .await
            .expect("should answer the request");
        let value = response
            .headers()
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().expect("should be ASCII").to_owned());
        (response.status(), value)
    }

    #[tokio::test]
    async fn pages_style_and_script_share_a_short_lifetime() {
        for path in [
            "/",
            "/pays/fr",
            "/station/gourette",
            "/style.css",
            "/commun.js",
            "/home.js",
            "/country.js",
            "/station.js",
        ] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::OK, Some(CACHE_SITE.to_owned())),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn logos_are_kept_a_day_and_versioned_files_a_year() {
        for path in ["/logo.svg", "/favicon.svg"] {
            assert_eq!(
                cache_control(path).await,
                (StatusCode::OK, Some(CACHE_DAY.to_owned())),
                "{path}"
            );
        }
        for path in [
            "/fonts/dm-sans-4.004-latin.woff2",
            "/maplibre-gl-csp-4.7.1.js",
            "/maplibre-gl-csp-worker-4.7.1.js",
            "/maplibre-gl-4.7.1.css",
        ] {
            assert_eq!(
                cache_control(path).await,
                (
                    StatusCode::OK,
                    Some("public, max-age=31536000, immutable".to_owned())
                ),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn permanent_redirect_is_kept_a_day() {
        assert_eq!(
            cache_control("/station/1").await,
            (StatusCode::PERMANENT_REDIRECT, Some(CACHE_DAY.to_owned()))
        );
    }

    #[tokio::test]
    async fn an_answer_that_is_not_a_success_is_never_stored() {
        let no_store = Some(CACHE_NONE.to_owned());
        for (path, status) in [
            ("/unknown", StatusCode::NOT_FOUND),
            ("/pays/zz", StatusCode::NOT_FOUND),
            ("/station/unknown", StatusCode::NOT_FOUND),
            ("/fonts/unknown.woff2", StatusCode::NOT_FOUND),
            ("/api/stations/zz", StatusCode::NOT_FOUND),
            ("/api/meteo/unknown", StatusCode::NOT_FOUND),
            ("/api/pistes/unknown", StatusCode::NOT_FOUND),
            ("/api/resume/unknown", StatusCode::NOT_FOUND),
            ("/pistes/19/0/0", StatusCode::NOT_FOUND),
            ("/pistes/a/0/0", StatusCode::BAD_REQUEST),
        ] {
            assert_eq!(
                cache_control(path).await,
                (status, no_store.clone()),
                "{path}"
            );
        }
    }

    #[tokio::test]
    async fn a_request_that_is_not_a_get_has_a_cache_control_too() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/stations")
            .body(Body::empty())
            .expect("should build the request");

        let response = routeur("")
            .oneshot(request)
            .await
            .expect("should answer the request");

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            CACHE_NONE
        );
    }

    #[test]
    fn forecasts_are_kept_half_an_hour() {
        let response = cached(CACHE_FORECAST, "{}").into_response();

        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            "public, max-age=1800"
        );
    }

    #[test]
    fn pistes_and_summary_are_kept_a_week() {
        let response = cached(CACHE_WEEK, "{}").into_response();

        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .expect("should carry a Cache-Control header"),
            "public, max-age=604800"
        );
    }

    fn key(uri: &str) -> Option<String> {
        cache_key(&uri.parse::<Uri>().expect("should parse the URI"))
    }

    #[test]
    fn worker_stores_the_routes_that_call_another_service() {
        for path in [
            "/api/stations",
            "/api/stations/fr",
            "/api/meteo/gourette",
            "/api/pistes/gourette",
            "/api/resume/gourette",
            "/pistes/10/510/374",
            "/map/style.json",
        ] {
            let uri = format!("https://ubac.example{path}");
            assert_eq!(key(&uri), Some(uri.clone()), "{path}");
        }
    }

    #[test]
    fn worker_does_not_store_pages_and_embedded_files() {
        for path in [
            "/",
            "/pays/fr",
            "/station/gourette",
            "/style.css",
            "/commun.js",
            "/station.js",
            "/maplibre-gl-csp-4.7.1.js",
            "/logo.svg",
            "/fonts/dm-sans-4.004-latin.woff2",
            "/map/style.json/other",
            "/apiary",
        ] {
            assert_eq!(key(&format!("https://ubac.example{path}")), None, "{path}");
        }
    }

    #[test]
    fn cache_key_drops_the_query_string() {
        assert_eq!(
            key("https://ubac.example/api/stations?n=1&key=secret"),
            Some("https://ubac.example/api/stations".to_owned())
        );
        assert_eq!(
            key("https://ubac.example/map/style.json?key=secret"),
            Some("https://ubac.example/map/style.json".to_owned())
        );
        for path in ["/api/pistes/gourette", "/api/resume/gourette"] {
            assert_eq!(
                key(&format!("https://ubac.example{path}?lat=1&lon=2")),
                Some(format!("https://ubac.example{path}")),
                "{path}"
            );
        }
    }

    #[test]
    fn two_stations_never_share_a_cache_entry() {
        for route in ["/api/pistes/", "/api/resume/"] {
            assert_ne!(
                key(&format!("https://ubac.example{route}gourette")),
                key(&format!("https://ubac.example{route}cauterets")),
                "{route}"
            );
        }
    }

    #[test]
    fn cache_key_holds_the_host() {
        assert_ne!(
            key("https://ubac.example/api/stations"),
            key("https://other.example/api/stations")
        );
        assert_ne!(
            key("https://ubac.example/api/stations"),
            key("http://ubac.example/api/stations")
        );
    }

    #[test]
    fn a_uri_without_a_host_has_no_cache_key() {
        assert_eq!(key("/api/stations"), None);
    }
}

/// The routes through `tower::ServiceExt::oneshot`, without a socket for the router itself. The
/// routes that call Open-Meteo, Overpass or Wikipedia ask a stand-in on a loopback port, which
/// answers a recorded answer and keeps what each request asked: no test here reaches another
/// host.
#[cfg(test)]
mod router_tests {
    use super::security_tests::assert_security_headers;
    use super::{
        CACHE_FORECAST, CACHE_NONE, CACHE_WEEK, STATIONS, USER_AGENT, Upstream, router_with,
        routeur, stations_in_country,
    };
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

    /// The router with every service at [`NOWHERE`].
    fn offline() -> Upstream {
        Upstream {
            carto_key: String::new(),
            forecast_endpoint: NOWHERE.to_owned(),
            overpass_endpoint: NOWHERE.to_owned(),
            wikipedia_endpoint: NOWHERE.to_owned(),
        }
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
    const OVERPASS_GOURETTE: &str =
        include_str!("../tests/fixtures/overpass-gourette-seven-ways.json");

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
            ("/station/gourette", html),
            ("/style.css", "text/css; charset=utf-8"),
            ("/commun.js", "text/javascript; charset=utf-8"),
            ("/home.js", "text/javascript; charset=utf-8"),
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
            let response = answer(routeur(""), path).await;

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
        let (wikipedia, wikipedia_calls) =
            wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;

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
        let (wikipedia, wikipedia_calls) =
            wikipedia_stand_in(StatusCode::OK, WIKIPEDIA_GOURETTE).await;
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
}

/// Security headers and Content-Security-Policy, asked without a network: no test here reaches a
/// route that calls another service with a valid address.
#[cfg(test)]
mod security_tests {
    use super::{
        CARTO_TILES, CONTENT_SECURITY_POLICY, MAP_SOURCES, SCRIPT_COMMUN, TERRAIN_TILES,
        content_security_policy, page_pays, page_station, routeur,
    };
    use axum::body::Body;
    use axum::http::{HeaderMap, Request, StatusCode, header};
    use axum::response::Response;
    use tower::ServiceExt as _;

    /// Checks that `headers` holds every security header, with the value the site sends.
    /// `context` names the answer in the message of a failure.
    pub(super) fn assert_security_headers(headers: &HeaderMap, context: &str) {
        let policy = content_security_policy();
        for (name, expected) in [
            ("content-security-policy", policy.as_str()),
            ("x-content-type-options", "nosniff"),
            ("referrer-policy", "strict-origin-when-cross-origin"),
            ("strict-transport-security", "max-age=31536000"),
            (
                "permissions-policy",
                "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), \
                 microphone=(), payment=(), usb=()",
            ),
            ("x-frame-options", "DENY"),
        ] {
            let values: Vec<&str> = headers
                .get_all(name)
                .iter()
                .map(|value| value.to_str().expect("should be ASCII"))
                .collect();
            assert_eq!(values, [expected], "{name} of {context}");
        }
    }

    /// Answer of the router to a request with `method` on `path`.
    async fn answer(method: &str, path: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, "ubac.example")
            .body(Body::empty())
            .expect("should build the request");
        routeur("")
            .oneshot(request)
            .await
            .expect("should answer the request")
    }

    /// Body of `response`, as text.
    async fn text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("should read the body");
        String::from_utf8(bytes.to_vec()).expect("should be UTF-8")
    }

    /// Sources of the directive `name` in `policy`; empty when the policy has no such directive.
    fn sources<'a>(policy: &'a str, name: &str) -> Vec<&'a str> {
        policy
            .split(';')
            .map(|directive| directive.split_whitespace().collect::<Vec<&str>>())
            .find(|words| words.first() == Some(&name))
            .map(|words| words[1..].to_vec())
            .unwrap_or_default()
    }

    /// Values of the attribute `name` in `html`, in the order of the text.
    fn attribute_values<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
        html.split(&format!(" {name}=\""))
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    /// The three pages as the router writes them, with the name of each.
    fn pages() -> [(&'static str, String); 3] {
        [
            ("index.html", include_str!("index.html").to_owned()),
            (
                "pays.html",
                page_pays("fr", "https://ubac.example").expect("should find the country"),
            ),
            (
                "station.html",
                page_station("gourette", "https://ubac.example").expect("should find the station"),
            ),
        ]
    }

    // The routes left out call another service: the forecasts, the pistes and the summary of a
    // station are read with a stand-in in `router_tests`, and a valid piste tile and the map
    // style would reach OpenSnowMap and Carto.
    // The layer that sets the headers is on the whole router, so it covers them as well.
    #[tokio::test]
    async fn every_answer_of_the_router_carries_the_security_headers() {
        let ok = StatusCode::OK;
        let not_found = StatusCode::NOT_FOUND;

        for (method, path, status) in [
            ("GET", "/", ok),
            ("GET", "/pays/fr", ok),
            ("GET", "/station/gourette", ok),
            ("GET", "/style.css", ok),
            ("GET", "/commun.js", ok),
            ("GET", "/home.js", ok),
            ("GET", "/country.js", ok),
            ("GET", "/station.js", ok),
            ("GET", "/maplibre-gl-csp-4.7.1.js", ok),
            ("GET", "/maplibre-gl-csp-worker-4.7.1.js", ok),
            ("GET", "/maplibre-gl-4.7.1.css", ok),
            ("GET", "/logo.svg", ok),
            ("GET", "/favicon.svg", ok),
            ("GET", "/fonts/dm-sans-4.004-latin.woff2", ok),
            ("GET", "/station/1", StatusCode::PERMANENT_REDIRECT),
            ("GET", "/unknown", not_found),
            ("GET", "/pays/zz", not_found),
            ("GET", "/station/unknown", not_found),
            ("GET", "/fonts/unknown.woff2", not_found),
            ("GET", "/api/stations/zz", not_found),
            ("GET", "/api/meteo/unknown", not_found),
            ("GET", "/api/pistes/unknown", not_found),
            ("GET", "/api/resume/unknown", not_found),
            ("GET", "/pistes/19/0/0", not_found),
            ("GET", "/pistes/a/0/0", StatusCode::BAD_REQUEST),
            ("GET", "/map/style.json/other", not_found),
            ("POST", "/api/stations", StatusCode::METHOD_NOT_ALLOWED),
            ("POST", "/", StatusCode::METHOD_NOT_ALLOWED),
            ("HEAD", "/", ok),
        ] {
            let response = answer(method, path).await;

            assert_eq!(response.status(), status, "status of {method} {path}");
            assert_security_headers(response.headers(), &format!("{method} {path}"));
        }
    }

    #[test]
    fn policy_is_a_valid_header_value_with_one_directive_of_each_name() {
        let policy = content_security_policy();

        assert_eq!(
            CONTENT_SECURITY_POLICY
                .to_str()
                .expect("should be visible ASCII"),
            policy
        );
        let mut names: Vec<&str> = policy
            .split(';')
            .filter_map(|directive| directive.split_whitespace().next())
            .collect();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count, "a directive is written twice: {policy}");
    }

    #[test]
    fn scripts_and_styles_only_come_from_the_site() {
        let policy = content_security_policy();

        for directive in [
            "default-src",
            "script-src",
            "style-src",
            "font-src",
            "worker-src",
        ] {
            assert_eq!(sources(&policy, directive), ["'self'"], "{directive}");
        }
        for directive in ["object-src", "base-uri", "form-action", "frame-ancestors"] {
            assert_eq!(sources(&policy, directive), ["'none'"], "{directive}");
        }
        for refused in ["'unsafe-inline'", "'unsafe-eval'", "*", "http:", "https:"] {
            assert!(
                !policy.split([' ', ';']).any(|word| word == refused),
                "the policy holds {refused}: {policy}"
            );
        }
        assert!(
            !policy.contains("cdn.jsdelivr.net"),
            "the CDN is still allowed: {policy}"
        );
    }

    #[test]
    fn map_sources_are_allowed_as_requests_and_as_images() {
        let policy = content_security_policy();

        assert_eq!(MAP_SOURCES, [CARTO_TILES, TERRAIN_TILES]);
        for directive in ["connect-src", "img-src"] {
            let allowed = sources(&policy, directive);
            for source in MAP_SOURCES {
                assert!(allowed.contains(&source), "{directive} lacks {source}");
            }
        }
    }

    // Issue #16: the server asks Overpass and Wikipedia, the browser asks the site.
    #[test]
    fn browser_is_allowed_its_own_origin_and_the_map_sources_only() {
        let policy = content_security_policy();

        assert_eq!(
            sources(&policy, "connect-src"),
            ["'self'", CARTO_TILES, TERRAIN_TILES]
        );
        for host in ["overpass", "wikipedia", "wikimedia", "open-meteo"] {
            assert!(!policy.contains(host), "the policy names {host}: {policy}");
        }
    }

    #[test]
    fn station_script_asks_the_site_for_pistes_and_summary() {
        let script = include_str!("station.js");

        for path in ["'/api/pistes/' + slug", "'/api/resume/' + slug"] {
            assert!(script.contains(path), "station.js does not call {path}");
        }
        for host in ["overpass", "wikipedia.org", "http://", "https://"] {
            assert!(!script.contains(host), "station.js still names {host}");
        }
        // The two messages of a failed load, and the credit of the text (CC BY-SA).
        for text in [
            "Pistes indisponibles pour le moment. Rechargez la page dans une minute.",
            "Description indisponible.",
            "Source : Wikipédia, « ${page.title} » (CC BY-SA)",
            "h('a', {href: page.url}",
        ] {
            assert!(script.contains(text), "station.js lost: {text}");
        }
    }

    /// Whether `connect-src` allows a request to `url`: a source that ends with `/` allows what
    /// is under its path, a source without a path allows its whole origin.
    fn allowed_by(connect: &[&str], url: &str) -> bool {
        connect.iter().any(|source| {
            source.starts_with("https://")
                && url.starts_with(source)
                && (source.ends_with('/') || url[source.len()..].starts_with('/'))
        })
    }

    // A script that calls a new host fails here before it fails in a browser.
    #[test]
    fn every_address_a_script_calls_is_allowed_by_connect_src() {
        let policy = content_security_policy();
        let connect = sources(&policy, "connect-src");

        let mut found = 0;
        for (name, script) in [
            ("commun.js", SCRIPT_COMMUN.as_str()),
            ("home.js", include_str!("home.js")),
            ("country.js", include_str!("country.js")),
            ("station.js", include_str!("station.js")),
        ] {
            for rest in script.split("'https://").skip(1) {
                let url = format!("https://{}", rest.split('\'').next().unwrap_or_default());
                found += 1;
                assert!(
                    allowed_by(&connect, &url),
                    "{name} calls {url}, which connect-src refuses: {connect:?}"
                );
            }
        }
        assert_eq!(found, 1, "addresses the scripts call: terrain");
        assert!(!allowed_by(
            &connect,
            "https://s3.amazonaws.com/other-bucket/0/0/0.png"
        ));
        for url in [
            "https://overpass-api.de/api/interpreter",
            "https://fr.wikipedia.org/w/api.php",
        ] {
            assert!(!allowed_by(&connect, url), "connect-src allows {url}");
        }
    }

    #[test]
    fn pages_hold_no_inline_script_style_or_handler() {
        for (name, page) in pages() {
            let scripts = page.matches("<script").count();
            assert_eq!(
                scripts,
                page.matches("<script src=\"/").count(),
                "{name} holds an inline script or a script of another origin"
            );
            assert_eq!(
                scripts,
                page.matches("\"></script>").count(),
                "{name} holds a script element with a body"
            );
            assert!(!page.contains("<style"), "{name} holds a style element");
            assert!(!page.contains(" style="), "{name} holds a style attribute");
            assert!(
                !page.contains("javascript:"),
                "{name} holds a javascript: URL"
            );
            // An attribute such as onclick= or onload=: a space, "on", letters, then "=".
            let handler = page.split(" on").skip(1).any(|rest| {
                let letters = rest.chars().take_while(char::is_ascii_lowercase).count();
                letters > 0 && rest[letters..].starts_with('=')
            });
            assert!(!handler, "{name} holds an inline event handler");
        }
    }

    #[tokio::test]
    async fn every_script_and_style_sheet_of_a_page_is_served_by_the_site() {
        for (name, page) in pages() {
            let scripts = attribute_values(&page, "src")
                .into_iter()
                .filter(|address| address.ends_with(".js"));
            let sheets = page
                .split("<link rel=\"stylesheet\"")
                .skip(1)
                .filter_map(|rest| attribute_values(rest, "href").into_iter().next());
            let mut count = 0;
            for (address, content_type) in scripts
                .map(|address| (address, "text/javascript; charset=utf-8"))
                .chain(sheets.map(|address| (address, "text/css; charset=utf-8")))
            {
                let response = answer("GET", address).await;

                count += 1;
                assert_eq!(response.status(), StatusCode::OK, "{name} loads {address}");
                assert_eq!(
                    response.headers().get(header::CONTENT_TYPE),
                    Some(&header::HeaderValue::from_static(content_type)),
                    "{name} loads {address}"
                );
            }
            assert!(count >= 3, "{name} loads {count} scripts and style sheets");
        }
    }

    // The worker of MapLibre is not named by a page: the shared script gives its address.
    #[tokio::test]
    async fn shared_script_starts_the_map_worker_from_a_file_of_the_site() {
        let worker = "/maplibre-gl-csp-worker-4.7.1.js";

        assert!(
            SCRIPT_COMMUN.contains(&format!("maplibregl.setWorkerUrl('{worker}')")),
            "commun.js does not set the address of the worker"
        );
        let response = answer("GET", worker).await;
        assert_eq!(response.status(), StatusCode::OK);
        let script = text(response).await;
        let library = text(answer("GET", "/maplibre-gl-csp-4.7.1.js").await).await;
        for (file, source) in [("worker", &script), ("library", &library)] {
            assert!(
                source.contains("github.com/maplibre/maplibre-gl-js/blob/v4.7.1/LICENSE.txt"),
                "the {file} is not MapLibre GL JS 4.7.1"
            );
        }
    }
}
