// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The entry points of the Cloudflare Worker: `fetch` for a request, and `scheduled` for the
//! Cron Trigger that fetches the forecasts. The module is only compiled for WebAssembly.
use crate::cache::{cache_key, through_cache};
use crate::domain::stored_summary;
use crate::forecast::{BUCKET_BINDING, altitudes_of};
use crate::upstream::{CLIENT, journal};
use crate::{DomainFiles, ForecastFiles, Keys, router_with_files};
use core::time::Duration;
use ubac_core::stations::STATIONS;
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::FORECAST_ENDPOINT;
use ubac_forecast::{Services, Target, pass};

/// Point d'entrée du Worker Cloudflare : chaque requête passe par le routeur axum.
/// A GET request for a route the Worker stores goes through its cache first.
#[worker::event(fetch)]
async fn fetch(
    requete: worker::HttpRequest,
    env: worker::Env,
    ctx: worker::Context,
) -> worker::Result<axum::http::Response<axum::body::Body>> {
    use tower_service::Service;
    // An optional secret: one that is not set reads as an empty key.
    let secret = |name: &str| {
        env.secret(name)
            .map(|secret| secret.to_string())
            .unwrap_or_default()
    };
    let keys = Keys {
        carto: secret("CARTO_KEY"),
        maptiler: secret("MAPTILER_KEY"),
    };
    let key = (requete.method() == axum::http::Method::GET)
        .then(|| cache_key(requete.uri()))
        .flatten();
    match key {
        Some(key) => through_cache(key, requete, &keys, &ctx).await,
        // The routes the Worker does not store. The domain of a station is embedded, or read
        // from the R2 bucket of the domain files; the forecasts are read from the R2 bucket
        // the scheduled handler below writes.
        None => {
            let domains = DomainFiles::Bucket(env.clone());
            let forecasts = ForecastFiles::Bucket(env);
            Ok(router_with_files(&keys, domains, forecasts)
                .call(requete)
                .await?)
        }
    }
}

/// How long the pass waits for one answer of Open-Meteo. A request that hangs would otherwise
/// hold the invocation until the runtime ends it, with the report of the pass unwritten.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// What a forecast pass needs, in the Worker: the HTTP client of the site, the R2 bucket of the
/// forecasts, the timer and the clock of the runtime.
struct WorkerServices {
    /// The bucket bound as `ubac_forecasts`.
    bucket: worker::Bucket,
}

impl Services for WorkerServices {
    type Error = String;

    /// The error leaves its URL out: it holds a hundred locations, and the pass names the
    /// request.
    async fn fetch(&self, url: String) -> Result<String, String> {
        let failed = |error: reqwest::Error| error.without_url().to_string();
        let sent = CLIENT.get(url).timeout(FETCH_TIMEOUT).send().await;
        let response = sent.map_err(failed)?;
        let response = response.error_for_status().map_err(failed)?;
        response.text().await.map_err(failed)
    }

    async fn store(&self, key: String, body: String) -> Result<(), String> {
        let metadata = worker::HttpMetadata {
            content_type: Some("application/json".to_owned()),
            ..worker::HttpMetadata::default()
        };
        self.bucket
            .put(key, body)
            .http_metadata(metadata)
            .execute()
            .await
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    async fn pause(&self, duration: Duration) {
        worker::Delay::from(duration).await;
    }

    /// `Date.now()`: in a Worker "`Date.now()` returns the time of the last I/O. It does not
    /// advance during code execution" (developers.cloudflare.com, Workers, "Security model",
    /// read on 2026-12-17). Read once a forecast is received, it is the time that answer came.
    fn now(&self) -> Timestamp {
        Timestamp(worker::Date::now().as_millis())
    }
}

/// The Cron Trigger of the Worker (`triggers.crons` in `wrangler.jsonc`): one forecast pass
/// over every station of the site, stored in the R2 bucket the routes read. No page view and
/// no route asks Open-Meteo.
///
/// One invocation sends Open-Meteo one request per hundred locations: at most 18 for the 561
/// stations of 2026-12-21, each asked for the bulletins and at both ends of its pistes. It reads
/// the domain file of each station without an embedded one from R2, for its altitudes, and
/// writes one object per station and one for the bulletins: about 1 120 operations on R2 (550
/// reads, 562 writes). The requests to Open-Meteo are under the subrequests of one invocation on
/// the Free plan (50 to other hosts), but the operations on R2 are over its 1 000 to Cloudflare
/// services, until the altitudes are read from the catalogue files rather than from R2 (issue
/// #101); the Paid plan allows 10 000 in all (developers.cloudflare.com/workers/platform/limits/,
/// read on 2026-12-21). The pass spaces its requests to stay under the calls a minute of
/// Open-Meteo and lasts at most about four and a half minutes, under the 15 minutes of a
/// scheduled invocation.
///
/// A failure is logged and nothing is thrown: what the pass could not write keeps the
/// forecast of the pass before, and the next trigger tries again.
#[worker::event(scheduled)]
async fn scheduled(event: worker::ScheduledEvent, env: worker::Env, _ctx: worker::ScheduleContext) {
    let cron = event.cron();
    let bucket = match env.bucket(BUCKET_BINDING) {
        Ok(bucket) => bucket,
        Err(error) => {
            journal(&format!(
                "forecast pass ({cron}): R2 binding {BUCKET_BINDING}: {error}"
            ));
            return;
        }
    };
    let domains = DomainFiles::Bucket(env);
    let mut targets = Vec::with_capacity(STATIONS.len());
    for station in STATIONS.iter() {
        // Without its domain file a station would be asked at the wrong altitudes: it is left
        // out of the detailed forecasts, and keeps the one of the pass before.
        let altitudes = match stored_summary(&domains, &station.slug).await {
            Ok(domain) => Some(altitudes_of(station, domain.as_ref())),
            Err(error) => {
                journal(&format!(
                    "forecast pass ({cron}): domain file of {}: {error}",
                    station.slug
                ));
                None
            }
        };
        targets.push(Target { station, altitudes });
    }
    let report = pass::run(&WorkerServices { bucket }, FORECAST_ENDPOINT, &targets).await;
    for failure in &report.failures {
        journal(&format!("forecast pass ({cron}): {failure}"));
    }
    worker::console_log!("{report} ({cron})");
}
