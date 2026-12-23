// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! One avalanche pass: the bulletin of each source, fetched once and stored as its ratings.
//!
//! A pass makes one request per source and stores one object per source, under
//! [`Source::key`]. A source that fails keeps the ratings of the pass before, which the page
//! shows until their validity ends, and never after. A pass reads nothing back.
use crate::caaml::CaamlError;
use crate::ratings::Ratings;
use crate::source::Source;
use ubac_forecast::Services;

/// Why a pass could not store the ratings of a source.
#[derive(Debug, thiserror::Error)]
pub enum PassError {
    /// The source did not answer with a success.
    #[error("{source_id}: {reason}")]
    Fetch {
        /// [`Source::id`].
        source_id: &'static str,
        /// What the network said.
        reason: String,
    },
    /// The answer is not a CAAML v6 bulletin.
    #[error("{source_id}: {error}")]
    Answer {
        /// [`Source::id`].
        source_id: &'static str,
        /// Why the answer was refused.
        error: CaamlError,
    },
    /// The ratings could not be written as JSON.
    #[error("{source_id}: {error}")]
    Encode {
        /// [`Source::id`].
        source_id: &'static str,
        /// Why they could not be written.
        error: serde_json::Error,
    },
    /// The ratings could not be stored.
    #[error("{source_id}: {reason}")]
    Store {
        /// [`Source::id`].
        source_id: &'static str,
        /// What the store said.
        reason: String,
    },
}

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassReport {
    /// Requests sent, one per source.
    pub requests: usize,
    /// Objects stored, one per source that answered.
    pub stored: usize,
    /// Micro-regions in the ratings stored.
    pub regions: usize,
    /// What the pass could not fetch or store. What it names keeps the ratings of the pass
    /// before.
    pub failures: Vec<PassError>,
}

/// Runs one pass over `sources`, one after the other: fetches the bulletin of each and stores
/// its ratings.
pub async fn run<S: Services>(services: &S, sources: &[Source]) -> PassReport {
    let mut report = PassReport::default();
    for &source in sources {
        report.requests += 1;
        match fetch_and_store(services, source).await {
            Ok(regions) => {
                report.stored += 1;
                report.regions += regions;
            }
            Err(failure) => report.failures.push(failure),
        }
    }
    report
}

/// Fetches the bulletin of `source` and stores its ratings: the number of their regions.
async fn fetch_and_store<S: Services>(services: &S, source: Source) -> Result<usize, PassError> {
    let source_id = source.id();
    let answer = services
        .fetch(source.url().to_owned())
        .await
        .map_err(|error| PassError::Fetch {
            source_id,
            reason: error.to_string(),
        })?;
    let fetched_at = services.now();
    let ratings = Ratings::from_answer(source, &answer, fetched_at)
        .map_err(|error| PassError::Answer { source_id, error })?;
    let body = ratings
        .to_json()
        .map_err(|error| PassError::Encode { source_id, error })?;
    services
        .store(source.key(), body)
        .await
        .map_err(|error| PassError::Store {
            source_id,
            reason: error.to_string(),
        })?;
    Ok(ratings.regions.len())
}
