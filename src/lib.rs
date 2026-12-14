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
    http::{StatusCode, header},
    response::Html,
    routing::get,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

/// (nom, pays, latitude, longitude, altitude de référence en m) : valeurs approximatives.
/// Les Pyrénées servent de premier jeu de données, avant d'autres massifs et pays.
const STATIONS: &[(&str, &str, f64, f64, u32)] = &[
    ("La Pierre Saint-Martin", "FR", 42.978, -0.750, 1850),
    ("Gourette", "FR", 42.958, -0.333, 1800),
    ("Cauterets", "FR", 42.885, -0.140, 2000),
    ("Luz-Ardiden", "FR", 42.887, -0.063, 2000),
    ("Grand Tourmalet", "FR", 42.910, 0.178, 2000),
    ("Piau-Engaly", "FR", 42.786, 0.158, 1950),
    ("Saint-Lary", "FR", 42.813, 0.290, 2000),
    ("Peyragudes", "FR", 42.794, 0.447, 1900),
    ("Baqueira Beret", "ES", 42.699, 0.935, 2000),
    ("Ax 3 Domaines", "FR", 42.694, 1.815, 2000),
    ("Les Angles", "FR", 42.570, 2.060, 2000),
];

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
    let client = reqwest::Client::builder().user_agent(concat!("ubac/", env!("CARGO_PKG_VERSION")));
    // Sur Workers, c'est la plateforme qui borne la durée des sous-requêtes.
    #[cfg(not(target_arch = "wasm32"))]
    let client = client.timeout(std::time::Duration::from_secs(15));
    client.build().expect("client HTTP")
});

/// Journal d'erreurs : stderr en local, la console du Worker sur Cloudflare.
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

#[derive(Serialize)]
struct Station {
    /// Position dans STATIONS : sert d'adresse à la fiche, /station/{id}.
    id: usize,
    nom: &'static str,
    pays: &'static str,
    lat: f64,
    lon: f64,
    alt: u32,
    jours: Vec<Jour>,
}

#[derive(Serialize)]
struct Reponse {
    dates: Vec<String>,
    stations: Vec<Station>,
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

/// Prévisions sur 7 jours de toutes les stations, en un seul appel à Open-Meteo.
async fn previsions() -> Result<Reponse> {
    let liste = |f: fn(&(&str, &str, f64, f64, u32)) -> String| {
        STATIONS.iter().map(f).collect::<Vec<_>>().join(",")
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&elevation={}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=Europe%2FParis",
        liste(|s| s.2.to_string()),
        liste(|s| s.3.to_string()),
        liste(|s| s.4.to_string()),
    );
    let meteo = json(&url).await?;
    let meteo = meteo.as_array().context("réponse Open-Meteo inattendue")?;
    anyhow::ensure!(
        meteo.len() == STATIONS.len(),
        "Open-Meteo a répondu pour {} stations sur {}",
        meteo.len(),
        STATIONS.len()
    );

    let dates: Vec<String> = meteo[0]["daily"]["time"]
        .as_array()
        .context("dates absentes")?
        .iter()
        .filter_map(|d| d.as_str().map(String::from))
        .collect();

    let mut stations = Vec::new();
    for (id, (s, m)) in STATIONS.iter().zip(meteo).enumerate() {
        let jour = |cle: &str, j: usize| {
            m["daily"][cle][j]
                .as_f64()
                .with_context(|| format!("{cle} absent pour {}", s.0))
        };
        let mut jours = Vec::new();
        for j in 0..dates.len() {
            jours.push(Jour {
                neige_cm: m["hourly"]["snow_depth"][j * 24 + 12]
                    .as_f64()
                    .with_context(|| format!("neige absente pour {}", s.0))?
                    * 100.0,
                fraiche_cm: jour("snowfall_sum", j)?,
                vent_kmh: jour("wind_speed_10m_max", j)?,
                temp_min: jour("temperature_2m_min", j)?,
                temp_max: jour("temperature_2m_max", j)?,
                code: m["daily"]["weather_code"][j]
                    .as_u64()
                    .with_context(|| format!("code météo absent pour {}", s.0))?,
            });
        }
        stations.push(Station {
            id,
            nom: s.0,
            pays: s.1,
            lat: s.2,
            lon: s.3,
            alt: s.4,
            jours,
        });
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

/// Clé Carto injectée dans le script commun ; on ne garde que les caractères sûrs.
fn cle_sure(cle: &str) -> String {
    cle.chars()
        .filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c))
        .collect()
}

async fn accueil() -> Html<&'static str> {
    Html(include_str!("index.html"))
}

/// Bulletin d'un pays : /pays/{code}, code à deux lettres, sans égard à la casse.
async fn pays(Path(code): Path<String>) -> Result<Html<&'static str>, StatusCode> {
    STATIONS
        .iter()
        .find(|s| s.1.eq_ignore_ascii_case(&code))
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Html(include_str!("pays.html")))
}

/// Page d'une station : /station/{n}, n étant sa position dans STATIONS.
async fn fiche(Path(n): Path<usize>) -> Result<Html<&'static str>, StatusCode> {
    STATIONS.get(n).ok_or(StatusCode::NOT_FOUND)?;
    Ok(Html(include_str!("station.html")))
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

/// Script commun aux pages ; la clé Carto y est injectée.
async fn commun(
    State(cle_carto): State<String>,
) -> ([(header::HeaderName, &'static str); 1], String) {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("commun.js").replace("__CARTO_KEY__", &cle_carto),
    )
}

/// Relais des tuiles OpenSnowMap : la carte 3D les charge ainsi depuis la même origine.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn pistes(
    Path((z, x, y)): Path<(u8, u32, u32)>,
) -> Result<([(header::HeaderName, &'static str); 2], Vec<u8>), StatusCode> {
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

/// Météo détaillée d'une station, pour sa fiche.
#[cfg_attr(target_arch = "wasm32", worker::send)]
async fn meteo(Path(n): Path<usize>) -> Result<Json<Value>, StatusCode> {
    let &(nom, pays, lat, lon, alt) = STATIONS.get(n).ok_or(StatusCode::NOT_FOUND)?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&elevation={alt}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=Europe%2FParis"
    );
    let previsions = json(&url).await.map_err(|e| {
        journal(&format!("météo {nom} : {e:#}"));
        StatusCode::BAD_GATEWAY
    })?;
    Ok(Json(
        serde_json::json!({"nom": nom, "pays": pays, "lat": lat, "lon": lon, "alt": alt, "meteo": previsions}),
    ))
}

/// Routes du site. `cle_carto` vient de `CARTO_KEY` : variable d'environnement en local,
/// variable ou secret du Worker sur Cloudflare.
pub fn routeur(cle_carto: &str) -> Router {
    Router::new()
        .route("/", get(accueil))
        .route("/pays/{code}", get(pays))
        .route("/station/{n}", get(fiche))
        .route("/style.css", get(style))
        .route("/commun.js", get(commun))
        .route("/logo.svg", get(logo))
        .route("/favicon.svg", get(favicon))
        .route("/api/stations", get(api))
        .route("/api/meteo/{n}", get(meteo))
        .route("/pistes/{z}/{x}/{y}", get(pistes))
        .with_state(cle_sure(cle_carto))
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
        .var("CARTO_KEY")
        .map(|v| v.to_string())
        .unwrap_or_default();
    Ok(routeur(&cle).call(requete).await?)
}

#[cfg(test)]
mod tests {
    use super::cle_sure;

    #[test]
    fn cle_sure_retire_les_caracteres_dangereux() {
        assert_eq!(cle_sure("abc-123_X.y"), "abc-123_X.y");
        assert_eq!(cle_sure("a';alert(1)//"), "aalert1");
        assert_eq!(cle_sure(""), "");
    }
}
