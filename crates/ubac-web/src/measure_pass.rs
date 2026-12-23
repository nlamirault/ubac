// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The measure pass of the Worker (issue #123): the snow measured near the stations, fetched
//! from the networks by the scheduled handler after the forecast pass and stored in the R2
//! bucket of the forecasts, which the station pages read. The pass itself is
//! `ubac_measures::pass`. The module is only compiled for WebAssembly.
use crate::forecast::BUCKET_BINDING;
use crate::upstream::{CLIENT, journal};
use core::time::Duration;
use ubac_core::status::Timestamp;
use ubac_measures::links::SENSOR_LINKS;
use ubac_measures::{Services, pass};

/// How long the pass waits for one answer of a network: the one of SLF is about 3.4 MB.
const FETCH_TIMEOUT: Duration = Duration::from_secs(60);

/// What a measure pass needs, in the Worker: the HTTP client of the site, the R2 bucket of the
/// forecasts and the clock of the runtime.
struct MeasureServices {
    /// The bucket bound as `ubac_forecasts`.
    bucket: worker::Bucket,
}

impl Services for MeasureServices {
    type Error = String;

    async fn fetch(&self, url: String) -> Result<Vec<u8>, String> {
        let failed = |error: reqwest::Error| error.without_url().to_string();
        let sent = CLIENT.get(url).timeout(FETCH_TIMEOUT).send().await;
        let response = sent.map_err(failed)?;
        let response = response.error_for_status().map_err(failed)?;
        Ok(response.bytes().await.map_err(failed)?.to_vec())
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

    /// One R2 read, made only when a network did not answer: it keeps its measures of the pass
    /// before.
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

    /// `Date.now()`, the time of the last I/O in a Worker: read after an answer, the time it
    /// came.
    fn now(&self) -> Timestamp {
        Timestamp(worker::Date::now().as_millis())
    }
}

/// One measure pass for the Cron Trigger `cron`, logged as the forecast pass is. A failure is
/// logged and nothing is thrown: a network that did not answer keeps its measures of the pass
/// before, and the next trigger tries again.
pub(crate) async fn run(env: &worker::Env, cron: &str) {
    let bucket = match env.bucket(BUCKET_BINDING) {
        Ok(bucket) => bucket,
        Err(error) => {
            journal(&format!(
                "measure pass ({cron}): R2 binding {BUCKET_BINDING}: {error}"
            ));
            return;
        }
    };
    let report = pass::run(&MeasureServices { bucket }, &SENSOR_LINKS).await;
    for failure in &report.failures {
        journal(&format!("measure pass ({cron}): {failure}"));
    }
    worker::console_log!("{report} ({cron})");
}
