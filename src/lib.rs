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
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

/// Station de ski, telle que décrite dans `stations.json`. Les valeurs sont approximatives.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Station {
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
/// changement de code. L'ordre compte, la position d'une station est son adresse, /station/{n}.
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

/// (code, nom) des pays suivis. Les mêmes noms sont dans `PAYS`, dans `src/commun.js`.
const PAYS: &[(&str, &str)] = &[("FR", "France"), ("ES", "Espagne")];

/// Nom d'un pays à partir de son code à deux lettres ; à défaut, le code lui-même.
fn nom_pays(code: &str) -> &str {
    PAYS.iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map_or(code, |(_, nom)| nom)
}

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

/// Bulletin d'une station : la station et ses prévisions, jour par jour.
#[derive(Serialize)]
struct Bulletin {
    /// Position dans STATIONS : sert d'adresse à la fiche, /station/{id}.
    id: usize,
    /// Écrite à plat : nom, pays, lat, lon et alt sont au même niveau que `id` et `jours`.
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

/// Prévisions sur 7 jours de toutes les stations, en un seul appel à Open-Meteo.
async fn previsions() -> Result<Reponse> {
    let liste = |f: fn(&Station) -> String| STATIONS.iter().map(f).collect::<Vec<_>>().join(",");
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&elevation={}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=Europe%2FParis",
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

    let dates: Vec<String> = meteo[0]["daily"]["time"]
        .as_array()
        .context("dates absentes")?
        .iter()
        .filter_map(|d| d.as_str().map(String::from))
        .collect();

    let mut stations = Vec::new();
    for (id, (station, m)) in STATIONS.iter().zip(meteo).enumerate() {
        let jour = |cle: &str, j: usize| {
            m["daily"][cle][j]
                .as_f64()
                .with_context(|| format!("{cle} absent pour {}", station.nom))
        };
        let mut jours = Vec::new();
        for j in 0..dates.len() {
            jours.push(Jour {
                neige_cm: m["hourly"]["snow_depth"][j * 24 + 12]
                    .as_f64()
                    .with_context(|| format!("neige absente pour {}", station.nom))?
                    * 100.0,
                fraiche_cm: jour("snowfall_sum", j)?,
                vent_kmh: jour("wind_speed_10m_max", j)?,
                temp_min: jour("temperature_2m_min", j)?,
                temp_max: jour("temperature_2m_max", j)?,
                code: m["daily"]["weather_code"][j]
                    .as_u64()
                    .with_context(|| format!("code météo absent pour {}", station.nom))?,
            });
        }
        stations.push(Bulletin { id, station, jours });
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

/// Page du bulletin d'un pays, si une station au moins s'y trouve. Le nom du pays est écrit ici,
/// côté serveur : le titre est lisible avant que les prévisions n'arrivent.
fn page_pays(code: &str) -> Option<String> {
    let station = STATIONS
        .iter()
        .find(|s| s.pays.eq_ignore_ascii_case(code))?;
    Some(include_str!("pays.html").replace("__PAYS__", &echappe(nom_pays(&station.pays))))
}

/// Page d'une station. Nom, pays et altitude sont connus sans appel réseau : ils sont écrits ici,
/// et seuls les chiffres de la météo arrivent ensuite dans le navigateur.
fn page_station(n: usize) -> Option<String> {
    let station = STATIONS.get(n)?;
    Some(
        include_str!("station.html")
            .replace("__NOM__", &echappe(&station.nom))
            .replace("__CODE__", &station.pays.to_ascii_lowercase())
            .replace("__PAYS__", &echappe(nom_pays(&station.pays)))
            .replace("__ALT__", &milliers(station.alt)),
    )
}

/// Bulletin d'un pays : /pays/{code}, code à deux lettres, sans égard à la casse.
async fn pays(Path(code): Path<String>) -> Result<Html<String>, StatusCode> {
    page_pays(&code).map(Html).ok_or(StatusCode::NOT_FOUND)
}

/// Page d'une station : /station/{n}, n étant sa position dans STATIONS.
async fn fiche(Path(n): Path<usize>) -> Result<Html<String>, StatusCode> {
    page_station(n).map(Html).ok_or(StatusCode::NOT_FOUND)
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
    let station = STATIONS.get(n).ok_or(StatusCode::NOT_FOUND)?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={}&longitude={}&elevation={}\
         &hourly=snow_depth&daily=weather_code,snowfall_sum,wind_speed_10m_max,temperature_2m_min,temperature_2m_max\
         &forecast_days=7&timezone=Europe%2FParis",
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
    use super::{
        Bulletin, DONNEES_STATIONS, STATIONS, cle_sure, echappe, lire_stations, milliers, nom_pays,
        page_pays, page_station,
    };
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
    fn lire_stations_refuse_un_fichier_mal_forme() {
        assert!(lire_stations("").is_err(), "texte vide");
        assert!(
            lire_stations(r#"[{"nom": "Gourette"}]"#).is_err(),
            "champs absents"
        );
        assert!(
            lire_stations(
                r#"[{"nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "massif": "x"}]"#
            )
            .is_err(),
            "champ inconnu"
        );
    }

    #[test]
    fn bulletin_garde_la_forme_json_de_l_api() {
        let bulletin = Bulletin {
            id: 1,
            station: &STATIONS[1],
            jours: Vec::new(),
        };

        let json = serde_json::to_string(&bulletin).expect("should serialize a bulletin");

        assert_eq!(
            json,
            r#"{"id":1,"nom":"Gourette","pays":"FR","lat":42.958,"lon":-0.333,"alt":1800,"jours":[]}"#
        );
    }

    #[test]
    fn page_station_ecrit_le_nom_le_pays_et_l_altitude() {
        let page = page_station(0).expect("première station");
        assert!(page.contains("<h1 class=\"mot\">La Pierre Saint-Martin</h1>"));
        assert!(page.contains("<title>Ubac : La Pierre Saint-Martin, météo et pistes</title>"));
        assert!(page.contains("href=\"/pays/fr\">← France : toutes les stations</a>"));
        assert!(page.contains("Prévisions vers 1\u{202f}850 m"));
        assert!(!page.contains("__"), "il reste un repère non remplacé");
    }

    #[test]
    fn page_station_inconnue() {
        assert!(page_station(STATIONS.len()).is_none());
    }

    #[test]
    fn page_pays_ecrit_le_nom_sans_egard_a_la_casse() {
        for code in ["es", "ES"] {
            let page = page_pays(code).expect("pays suivi");
            assert!(page.contains("<title>Ubac : bulletin neige, Espagne</title>"));
            assert!(page.contains("Espagne : le bulletin neige, jour par jour."));
            assert!(!page.contains("__"), "il reste un repère non remplacé");
        }
        assert!(page_pays("xx").is_none());
    }

    #[test]
    fn chaque_station_a_un_pays_nomme() {
        for s in STATIONS.iter() {
            assert_ne!(nom_pays(&s.pays), s.pays, "pays sans nom : {}", s.pays);
        }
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
    fn cle_sure_retire_les_caracteres_dangereux() {
        assert_eq!(cle_sure("abc-123_X.y"), "abc-123_X.y");
        assert_eq!(cle_sure("a';alert(1)//"), "aalert1");
        assert_eq!(cle_sure(""), "");
    }
}
