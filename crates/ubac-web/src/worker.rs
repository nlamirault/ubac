// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The entry points of the Cloudflare Worker: `fetch` for a request, and `scheduled` for the
//! Cron Triggers that fetch the forecasts. The module is only compiled for WebAssembly.
use crate::cache::{cache_key, through_cache};
use crate::forecast::BUCKET_BINDING;
use crate::triggers::asked_by;
use crate::upstream::{CLIENT, journal};
use crate::{DomainFiles, ForecastFiles, Keys, router_with_files};
use core::time::Duration;
use ubac_avalanche::Source;
use ubac_avalanche::pass as avalanche_pass;
use ubac_core::stations::STATIONS;
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::FORECAST_ENDPOINT;
use ubac_forecast::{Asked, Services, pass};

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

    /// One R2 read, made only when a station has no answer: a request of the pass failed, or
    /// the pass leaves the small resorts out.
    async fn load(&self, key: String) -> Result<Option<String>, String> {
        let failed = |error: worker::Error| error.to_string();
        let Some(object) = self.bucket.get(key).execute().await.map_err(failed)? else {
            return Ok(None);
        };
        match object.body() {
            Some(body) => body.text().await.map(Some).map_err(failed),
            None => Ok(None),
        }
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

/// The Cron Triggers of the Worker (`triggers.crons` in `wrangler.jsonc`): one forecast pass
/// over the stations of the site, stored in the R2 bucket the routes read. No page view and no
/// route asks Open-Meteo.
///
/// The expression of the trigger chooses the stations the pass asks (issue #116, see
/// [`asked_by`]): every station at 03:00 UTC, and every station but the small resorts at 11:00
/// and 17:00 UTC. The bulletins list every station after every pass: a small resort keeps its
/// days of the first pass of the day, matched by date. An expression the Worker does not know
/// asks every station, and is logged.
///
/// One invocation sends Open-Meteo one request per hundred locations. With the 569 stations of
/// 2026-12-21, where 298 stations are asked at both ends of their pistes, more than 400 m apart
/// since issue #118, and 271 at their reference altitude, the pass of 03:00 sends 9 requests
/// for 867 locations, and those of 11:00 and 17:00 7 for 645, the 357 larger stations. A
/// location is a call of the free tier since issue #120 asks 10 variables: 2 157 calls a day,
/// where the 13 variables before cost 2 804. The bulletins are read from the same answers
/// (issue #114): before, 6 more requests asked every station again for them alone. The
/// altitudes are those each station holds (issue #101). The pass of 03:00, when it gets every answer, reads nothing from
/// R2, and writes one object per station and one for the bulletins, 570 operations on R2; a
/// pass of 11:00 or 17:00 reads the bulletins before and writes 358 objects, 359 operations; a
/// pass with a failed request also reads the bulletins before. Before issue #101, it also read
/// the domain file of each of the 550 stations without an embedded one, 1 112 operations in
/// all. The requests and the operations are under the subrequests of one invocation, on the
/// Free plan (50 to other hosts, 1 000 to Cloudflare services) as on the Paid one (10 000 in
/// all), read on developers.cloudflare.com/workers/platform/limits/ on 2026-12-21. The pass
/// spaces its requests to stay under the calls a minute of Open-Meteo and lasts about two
/// minutes at 03:00, a minute and a half at 11:00 and 17:00, under the 15 minutes of a
/// scheduled invocation.
///
/// Before it, the avalanche pass (issue #124) sends one request to each avalanche source, the SLF
/// and Lauegi, and writes one object for each, `avalanche/{source}.json`: 2 requests and 2
/// operations on R2 more per invocation. It runs first so that a bulletin published at 16:00 UTC
/// reaches the pages at the start of the pass of 17:00 (`docs/explanation/avalanche.md`).
///
/// A failure is logged and nothing is thrown: what the pass could not write keeps the
/// forecast of the pass before, and the next trigger tries again.
///
/// The same invocation then runs a measure pass (issue #123, [`crate::measure_pass`]): one
/// request to SLF, one to ARPA Lombardia and one to Météo-France, two during the first three
/// days of January, and one R2 write, with one read more when a network did not answer. Its
/// costs are counted in `docs/explanation/measured-snow.md`.
#[worker::event(scheduled)]
async fn scheduled(event: worker::ScheduledEvent, env: worker::Env, _ctx: worker::ScheduleContext) {
    let cron = event.cron();
    let asked = asked_by(&cron).unwrap_or_else(|| {
        journal(&format!(
            "forecast pass ({cron}): unknown Cron Trigger, every station is asked"
        ));
        Asked::Every
    });
    let bucket = match env.bucket(BUCKET_BINDING) {
        Ok(bucket) => bucket,
        Err(error) => {
            journal(&format!(
                "forecast pass ({cron}): R2 binding {BUCKET_BINDING}: {error}"
            ));
            return;
        }
    };
    // The ends of the pistes are those each station holds: no domain file is read. Every
    // station is a target, asked or not: the bulletins list them all.
    let targets = pass::targets(&STATIONS, asked);
    let services = WorkerServices { bucket };
    let avalanche = avalanche_pass::run(&services, &Source::ALL).await;
    for failure in &avalanche.failures {
        journal(&format!("avalanche pass ({cron}): {failure}"));
    }
    worker::console_log!(
        "avalanche pass: {} of {} sources stored, {} micro-regions ({cron})",
        avalanche.stored,
        avalanche.requests,
        avalanche.regions
    );
    let report = pass::run(&services, FORECAST_ENDPOINT, &targets).await;
    for failure in &report.failures {
        journal(&format!("forecast pass ({cron}): {failure}"));
    }
    worker::console_log!("{report} ({cron})");
    crate::measure_pass::run(&env, &cron).await;
}
