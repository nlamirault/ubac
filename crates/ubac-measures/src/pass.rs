// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A measure pass: the latest measures of the networks, stored as [`StoredDepths`] under
//! [`KEY`]. The Worker runs it from the Cron Triggers of the forecast pass, after it;
//! `make snow-depths` runs it from a developer machine.
//!
//! A pass sends one request to SLF, one to ARPA Lombardia, and one to Météo-France, two during
//! the first three days of January ([`years_to_read`]); a network none of whose sensors is linked
//! to a station is not asked. It writes one object, and reads the one before only when a network
//! did not answer: that network keeps its measures of the pass before, which the pages stop
//! showing once they are too old ([`Network::max_age_ms`]).
use crate::ReadError;
use crate::arpa_lombardia;
use crate::links::SensorLinks;
use crate::meteo_france::{self, MeasuresRead, yearly_url, years_to_read};
use crate::sensor::{Network, Reading};
use crate::slf;
use crate::stored::{KEY, NetworkDepths, StoredDepths, VERSION};
use core::fmt::{self, Display};
use std::collections::{BTreeMap, BTreeSet};
use ubac_core::status::Timestamp;

/// What a pass needs from where it runs: the network, the place the measures are stored in and
/// the clock. The Worker gives it `fetch` and the R2 bucket of the forecasts, a developer
/// machine an HTTP client and a directory.
pub trait Services {
    /// Why a request, a write or a read failed.
    type Error: Display;

    /// The bytes of the answer to a GET on `url`, when its status is a success: the yearly file
    /// of Météo-France is gzip-compressed, and is no text.
    fn fetch(&self, url: String) -> impl Future<Output = Result<Vec<u8>, Self::Error>>;

    /// Stores `body`, a JSON text, under `key`, in place of what was there.
    fn store(&self, key: String, body: String) -> impl Future<Output = Result<(), Self::Error>>;

    /// The JSON text stored under `key`, `None` when nothing is.
    fn load(&self, key: String) -> impl Future<Output = Result<Option<String>, Self::Error>>;

    /// The time it is.
    fn now(&self) -> Timestamp;
}

/// What a pass could not fetch, read or store. What it names keeps the measures of the pass
/// before.
#[derive(Debug, thiserror::Error)]
pub enum PassError {
    /// A network did not answer a request with a success.
    #[error("{url}: {reason}")]
    Fetch {
        /// The URL of the request.
        url: String,
        /// What the network said.
        reason: String,
    },
    /// The answer of a network is not what the pass reads.
    #[error("{url}: {source}")]
    Answer {
        /// The URL of the request.
        url: String,
        /// Why the answer was refused.
        source: ReadError,
    },
    /// The answers of a network held no measure.
    #[error("{0}: no measure in its answers")]
    Empty(Network),
    /// The measures of the pass before could not be read.
    #[error("{KEY}: {reason}")]
    Load {
        /// Why they could not.
        reason: String,
    },
    /// The measures could not be written as JSON.
    #[error("{KEY}: {0}")]
    Encode(serde_json::Error),
    /// The measures could not be stored.
    #[error("{KEY}: {reason}")]
    Store {
        /// Why they could not.
        reason: String,
    },
}

/// What a network gave a pass.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct NetworkReport {
    /// Requests sent to it.
    pub requests: usize,
    /// Measures read from its answers, of every sensor.
    pub measures: usize,
    /// Rows of its answers with a depth that could not be read.
    pub skipped: usize,
    /// Sensors linked to a station with a measure in its answers: those the pass stores.
    pub sensors: usize,
    /// Whether it answered: one that did not keeps its measures of the pass before.
    pub answered: bool,
}

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassReport {
    /// What each network gave.
    pub networks: BTreeMap<Network, NetworkReport>,
    /// Whether the pass stored the measures: not when no network answered.
    pub stored: bool,
    /// What the pass could not fetch, read or store.
    pub failures: Vec<PassError>,
}

impl PassReport {
    /// Whether the pass fetched, read and stored everything.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.failures.is_empty()
    }
}

impl Display for PassReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("measure pass:")?;
        for (network, report) in &self.networks {
            write!(
                f,
                " {network} {} sensors of {} measures ({} unreadable, {} requests{}),",
                report.sensors,
                report.measures,
                report.skipped,
                report.requests,
                if report.answered { "" } else { ", no answer" }
            )?;
        }
        write!(
            f,
            " {}, {} failures",
            if self.stored {
                "stored"
            } else {
                "nothing stored"
            },
            self.failures.len()
        )
    }
}

/// The addresses a pass at `now` asks `network`, for its sensors `in_use`. None for a network
/// none of whose sensors is linked to a station.
fn urls(network: Network, now: Timestamp, in_use: &BTreeSet<&str>) -> Vec<String> {
    if in_use.is_empty() {
        return Vec::new();
    }
    match network {
        Network::MeteoFrance => years_to_read(now).into_iter().map(yearly_url).collect(),
        Network::Slf => vec![slf::MEASURES_URL.to_owned()],
        Network::ArpaLombardia => arpa_lombardia::measures_url(in_use, now)
            .into_iter()
            .collect(),
    }
}

/// The measures of an answer of `network`.
fn read(network: Network, body: &[u8]) -> Result<MeasuresRead, ReadError> {
    match network {
        Network::MeteoFrance => meteo_france::read_measures(body),
        Network::Slf => slf::read_measures(body),
        Network::ArpaLombardia => arpa_lombardia::read_measures(body),
    }
}

/// Asks `network` the measures of its sensors `in_use` at `urls`, and keeps the latest one of
/// each: `None` when no request was answered, or no answer held a measure. A request that fails
/// is a failure of the pass; the other requests of the network still count.
async fn ask<S: Services>(
    services: &S,
    network: Network,
    (urls, in_use): (Vec<String>, &BTreeSet<&str>),
    report: &mut PassReport,
) -> Option<NetworkDepths> {
    let mut latest: BTreeMap<String, Reading> = BTreeMap::new();
    let mut network_report = NetworkReport::default();
    let failures_before = report.failures.len();
    for url in urls {
        network_report.requests += 1;
        let body = match services.fetch(url.clone()).await {
            Ok(body) => body,
            Err(error) => {
                report.failures.push(PassError::Fetch {
                    url,
                    reason: error.to_string(),
                });
                continue;
            }
        };
        let read = match read(network, &body) {
            Ok(read) => read,
            Err(source) => {
                report.failures.push(PassError::Answer { url, source });
                continue;
            }
        };
        network_report.measures += read.measures.len();
        network_report.skipped += read.skipped;
        for measure in read.measures {
            if !in_use.contains(measure.code.as_str()) {
                continue;
            }
            let newer = latest
                .get(&measure.code)
                .is_none_or(|kept| kept.measured_at < measure.reading.measured_at);
            if newer {
                latest.insert(measure.code, measure.reading);
            }
        }
    }
    let answered = network_report.measures > 0;
    // Answers without a measure, where no failure of a request already tells why.
    if !answered && report.failures.len() == failures_before {
        report.failures.push(PassError::Empty(network));
    }
    network_report.answered = answered;
    network_report.sensors = latest.len();
    report.networks.insert(network, network_report);
    answered.then(|| NetworkDepths {
        fetched_at: services.now(),
        readings: latest,
    })
}

/// One pass over the networks of [`Network::ALL`], for the sensors of `links`: the Worker and
/// `make snow-depths` give it [`crate::links::SENSOR_LINKS`].
pub async fn run<S: Services>(services: &S, links: &SensorLinks) -> PassReport {
    let mut report = PassReport::default();
    let mut networks = BTreeMap::new();
    let mut unanswered = Vec::new();
    for network in Network::ALL {
        let in_use = links.codes_in_use(network);
        let urls = urls(network, services.now(), &in_use);
        if urls.is_empty() {
            continue;
        }
        match ask(services, network, (urls, &in_use), &mut report).await {
            Some(depths) => {
                networks.insert(network, depths);
            }
            None => unanswered.push(network),
        }
    }
    if networks.is_empty() {
        // Nothing new: the measures of the pass before stay as they are.
        return report;
    }
    if !unanswered.is_empty() {
        match services.load(KEY.to_owned()).await {
            Ok(Some(json)) => {
                if let Some(before) = StoredDepths::from_json(&json) {
                    for network in &unanswered {
                        if let Some(depths) = before.networks.get(network) {
                            networks.insert(*network, depths.clone());
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(error) => report.failures.push(PassError::Load {
                reason: error.to_string(),
            }),
        }
    }
    let stored = StoredDepths {
        version: VERSION,
        networks,
    };
    let body = match serde_json::to_string(&stored) {
        Ok(body) => body,
        Err(error) => {
            report.failures.push(PassError::Encode(error));
            return report;
        }
    };
    match services.store(KEY.to_owned(), body).await {
        Ok(()) => report.stored = true,
        Err(error) => report.failures.push(PassError::Store {
            reason: error.to_string(),
        }),
    }
    report
}
