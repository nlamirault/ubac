// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! One pass: the forecasts of every station asked to Open-Meteo, a hundred locations a
//! request, and stored where the site reads them.
//!
//! A pass asks twice. The bulletins first: every station at its reference altitude, seven days,
//! stored as one object ([`BULLETINS_KEY`]). Then the station pages: each station at the bottom
//! and at the top of its pistes, fourteen days, stored as one object per station
//! ([`station_key`]).
//!
//! What a pass could not fetch or store is left as the pass before wrote it. The bulletins are
//! one object, written whole or not at all. The station forecasts fail a request at a time: the
//! stations of a failed request keep their forecast of the pass before, with its date, and the
//! other requests go on. A pass never fails as a whole: it reports what it wrote and what it
//! could not ([`PassReport`]).
//!
//! The requests are spaced so that a pass stays under the calls a minute Open-Meteo allows:
//! see [`CALLS_PER_MINUTE`].
use crate::altitudes::Altitudes;
use crate::bulletins::{BULLETINS_KEY, Bulletins, BulletinsError};
use crate::open_meteo::{
    Forecast, ForecastError, Location, MAX_LOCATIONS_PER_REQUEST, Query, forecast_url,
    parse_forecasts,
};
use crate::station::{StationWeather, station_key};
use core::fmt::Display;
use core::time::Duration;
use ubac_core::stations::Station;
use ubac_core::status::Timestamp;

/// What a pass needs from outside: the network, the place its answers are stored in, the wait
/// between two requests and the clock. The Worker gives its HTTP client, its R2 bucket and
/// its timer; `make forecasts` gives a directory; a test gives recorded answers and never waits.
///
/// The futures are not asked to be `Send`: in a Worker they hold JavaScript values, and a pass
/// runs its requests one after the other on one thread.
pub trait Services {
    /// Why a request or a write failed.
    type Error: Display;

    /// The body of the answer to a GET on `url`, when its status is a success.
    fn fetch(&self, url: String) -> impl Future<Output = Result<String, Self::Error>>;

    /// Stores `body`, a JSON text, under `key`, in place of what was there.
    fn store(&self, key: String, body: String) -> impl Future<Output = Result<(), Self::Error>>;

    /// Waits `duration`.
    fn pause(&self, duration: Duration) -> impl Future<Output = ()>;

    /// The time it is. Read once an answer is received, it is the time of the fetch.
    fn now(&self) -> Timestamp;
}

/// A station of a pass, and the altitudes its page shows a forecast for.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// The station.
    pub station: &'a Station,
    /// The altitudes of its detailed forecast, which the Worker and `make forecasts` take from
    /// the station ([`Altitudes::for_station`]). `None` when they are not known: the station is
    /// in the bulletins, which need its reference altitude alone, and its detailed forecast
    /// stays the one of the pass before, rather than one asked at the wrong altitudes.
    pub altitudes: Option<Altitudes>,
}

/// API calls a pass allows itself in a minute. The free tier of Open-Meteo allows "600 calls /
/// min", "5.000 calls / hour" and "10.000 calls / day" (open-meteo.com/en/terms, read on
/// 2026-12-17), and counts each location of a request as a call or more
/// ([`Query::calls_per_location`]). The wait after a request pays for that request, so a
/// window of a minute holds this many calls plus one request at most: 450 and the 130 calls
/// of a hundred locations of the station query stay under 600.
///
/// With the 561 stations of 2026-12-21 (France, Andorra, Spain and Switzerland), each asked at
/// both ends of its pistes, a pass is 561 calls for the bulletins and at most 1 459 for the
/// station pages: 2 020 calls, spread over about four and a half minutes, and 6 060 a day with
/// three passes. A pass does not check the hourly and the daily limits: the stations of a
/// continent (2 352 for Europe) would need 8 467 calls a pass, more than the free tier gives in
/// an hour.
pub const CALLS_PER_MINUTE: f64 = 450.0;

/// How long to wait after a request that cost `calls` before the next one, so that the pass
/// stays under [`CALLS_PER_MINUTE`].
fn wait_after(calls: f64) -> Duration {
    Duration::from_secs_f64(calls * 60.0 / CALLS_PER_MINUTE)
}

/// Why a pass could not write a part of what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum PassError {
    /// Open-Meteo did not answer a request with a success.
    #[error("{request}: {reason}")]
    Fetch {
        /// Which request of the pass.
        request: String,
        /// What the network said.
        reason: String,
    },
    /// The answer to a request is not the forecasts it asked for.
    #[error("{request}: {source}")]
    Answer {
        /// Which request of the pass.
        request: String,
        /// Why the answer was refused.
        source: ForecastError,
    },
    /// The forecasts of the stations do not make bulletins.
    #[error("bulletins: {0}")]
    Bulletins(#[from] BulletinsError),
    /// An object could not be written as JSON.
    #[error("{key}: {source}")]
    Encode {
        /// The key of the object.
        key: String,
        /// Why it could not be written.
        source: serde_json::Error,
    },
    /// An object could not be stored.
    #[error("{key}: {reason}")]
    Store {
        /// The key of the object.
        key: String,
        /// What the store said.
        reason: String,
    },
}

/// What a pass did.
#[derive(Debug, Default)]
pub struct PassReport {
    /// Stations of the bulletins the pass stored: every station, or none.
    pub bulletins: usize,
    /// Stations whose detailed forecast the pass stored.
    pub stations: usize,
    /// Stations left out of the detailed forecasts because their altitudes were not known.
    pub without_altitudes: usize,
    /// Requests sent to Open-Meteo.
    pub requests: usize,
    /// API calls Open-Meteo counts for these requests.
    pub calls: f64,
    /// What the pass could not fetch or store. What it names keeps the answer of the pass
    /// before.
    pub failures: Vec<PassError>,
}

impl PassReport {
    /// Whether the pass stored everything it was asked.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.failures.is_empty() && self.without_altitudes == 0
    }
}

impl Display for PassReport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "forecast pass: bulletins of {} stations and {} station forecasts stored, \
             {} requests, {:.0} Open-Meteo calls, {} stations without altitudes, {} failures",
            self.bulletins,
            self.stations,
            self.requests,
            self.calls,
            self.without_altitudes,
            self.failures.len()
        )
    }
}

/// A pass in progress: what it reports, and the wait it owes before its next request.
struct Run<'a, S> {
    services: &'a S,
    endpoint: &'a str,
    report: PassReport,
    owed: Duration,
}

impl<S: Services> Run<'_, S> {
    /// The forecasts of `locations` for `query`, in their order, with the time they were
    /// received. `request` names the request in an error. The wait the request before left is
    /// paid first.
    async fn request(
        &mut self,
        request: &str,
        locations: &[Location],
        query: Query,
    ) -> Result<(Vec<Forecast>, Timestamp), PassError> {
        if !self.owed.is_zero() {
            self.services.pause(self.owed).await;
        }
        let calls = locations.len() as f64 * query.calls_per_location();
        self.owed = wait_after(calls);
        self.report.requests += 1;
        self.report.calls += calls;
        let url = forecast_url(self.endpoint, locations, query);
        let body = self
            .services
            .fetch(url)
            .await
            .map_err(|error| PassError::Fetch {
                request: request.to_owned(),
                reason: error.to_string(),
            })?;
        // The clock is read once the answer is there: the time is the one of the fetch.
        let fetched_at = self.services.now();
        let forecasts =
            parse_forecasts(&body, locations.len()).map_err(|source| PassError::Answer {
                request: request.to_owned(),
                source,
            })?;
        Ok((forecasts, fetched_at))
    }

    /// Stores `value` as JSON under `key`.
    async fn store<T: serde::Serialize>(&self, key: String, value: &T) -> Result<(), PassError> {
        let body = match serde_json::to_string(value) {
            Ok(body) => body,
            Err(source) => return Err(PassError::Encode { key, source }),
        };
        self.services
            .store(key.clone(), body)
            .await
            .map_err(|error| PassError::Store {
                key,
                reason: error.to_string(),
            })
    }

    /// Fetches and stores the bulletins of `stations`. One request that fails leaves the
    /// bulletins of the pass before: a partial list would shift the stations.
    async fn bulletins(&mut self, stations: &[&Station]) -> Result<usize, PassError> {
        let batches = stations.chunks(MAX_LOCATIONS_PER_REQUEST);
        let count = batches.len();
        let mut forecasts = Vec::with_capacity(stations.len());
        let mut fetched_at = self.services.now();
        for (number, batch) in batches.enumerate() {
            let request = format!("bulletins, request {} of {count}", number + 1);
            let locations: Vec<Location> = batch
                .iter()
                .map(|station| Location::reference(station))
                .collect();
            let (answer, received_at) =
                self.request(&request, &locations, Query::Bulletins).await?;
            forecasts.extend(answer);
            fetched_at = received_at;
        }
        let bulletins = Bulletins::new(stations, &forecasts, fetched_at)?;
        self.store(BULLETINS_KEY.to_owned(), &bulletins).await?;
        Ok(bulletins.stations.len())
    }

    /// Fetches and stores the detailed forecast of each of `stations`, one request per batch.
    /// A request that fails is reported and the next one goes on.
    async fn stations(&mut self, stations: &[(&Station, Altitudes)]) {
        let batches = station_batches(stations);
        let count = batches.len();
        for (number, batch) in batches.into_iter().enumerate() {
            let request = format!("station forecasts, request {} of {count}", number + 1);
            let locations: Vec<Location> = batch
                .iter()
                .flat_map(|(station, altitudes)| {
                    altitudes
                        .levels()
                        .into_iter()
                        .map(|(_, altitude)| Location::at(station, altitude))
                })
                .collect();
            let (forecasts, fetched_at) =
                match self.request(&request, &locations, Query::Station).await {
                    Ok(answer) => answer,
                    Err(error) => {
                        self.report.failures.push(error);
                        continue;
                    }
                };
            let mut forecasts = forecasts.into_iter();
            for (station, altitudes) in batch {
                let levels = forecasts.by_ref().take(altitudes.levels().len());
                let weather = StationWeather::at(station, *altitudes, levels, fetched_at);
                match self.store(station_key(&station.slug), &weather).await {
                    Ok(()) => self.report.stations += 1,
                    Err(error) => self.report.failures.push(error),
                }
            }
        }
    }
}

/// `stations` in batches of one request each: as many stations as fit in
/// [`MAX_LOCATIONS_PER_REQUEST`] locations, a station being one location or two. A station is
/// never split between two requests.
fn station_batches<'a, 's>(
    stations: &'a [(&'s Station, Altitudes)],
) -> Vec<&'a [(&'s Station, Altitudes)]> {
    let mut batches = Vec::new();
    let (mut start, mut locations) = (0, 0);
    for (position, (_, altitudes)) in stations.iter().enumerate() {
        let wanted = altitudes.levels().len();
        if locations + wanted > MAX_LOCATIONS_PER_REQUEST {
            batches.push(&stations[start..position]);
            (start, locations) = (position, 0);
        }
        locations += wanted;
    }
    if start < stations.len() {
        batches.push(&stations[start..]);
    }
    batches
}

/// Runs one pass over `targets` with the Open-Meteo API at `endpoint`: fetches and stores
/// their bulletins, then the detailed forecast of each station whose altitudes are known. See
/// the module for what a failure leaves.
pub async fn run<S: Services>(services: &S, endpoint: &str, targets: &[Target<'_>]) -> PassReport {
    let mut run = Run {
        services,
        endpoint,
        report: PassReport::default(),
        owed: Duration::ZERO,
    };
    if targets.is_empty() {
        return run.report;
    }
    let every_station: Vec<&Station> = targets.iter().map(|target| target.station).collect();
    match run.bulletins(&every_station).await {
        Ok(stations) => run.report.bulletins = stations,
        Err(error) => run.report.failures.push(error),
    }
    let with_altitudes: Vec<(&Station, Altitudes)> = targets
        .iter()
        .filter_map(|target| Some((target.station, target.altitudes?)))
        .collect();
    run.report.without_altitudes = targets.len() - with_altitudes.len();
    run.stations(&with_altitudes).await;
    run.report
}

#[cfg(test)]
mod tests {
    use super::{CALLS_PER_MINUTE, station_batches, wait_after};
    use crate::altitudes::Altitudes;
    use crate::open_meteo::MAX_LOCATIONS_PER_REQUEST;
    use core::time::Duration;
    use ubac_core::stations::{Station, station_par_slug};

    fn gourette() -> &'static Station {
        station_par_slug("gourette").expect("should be a known station")
    }

    #[test]
    fn wait_keeps_a_pass_under_its_calls_a_minute() {
        assert_eq!(wait_after(CALLS_PER_MINUTE), Duration::from_secs(60));
        assert_eq!(wait_after(75.0), Duration::from_secs(10));
        assert_eq!(wait_after(0.0), Duration::ZERO);
        // Under the limit of the free tier.
        // A minute holds the calls the waits allow, plus the largest request: 130 calls.
        const { assert!(CALLS_PER_MINUTE + 130.0 < 600.0) };
    }

    #[test]
    fn a_station_is_never_split_between_two_requests() {
        let both = Altitudes::BottomAndTop {
            bottom: 1353,
            top: 2455,
        };
        let single = Altitudes::Reference(1800);
        // 49 stations at two altitudes and one at a single one are 99 locations: a station at
        // two altitudes no longer fits, and opens the next request.
        let mut stations = vec![(gourette(), both); 49];
        stations.push((gourette(), single));
        stations.extend(vec![(gourette(), both); 51]);

        let batches = station_batches(&stations);

        let sizes: Vec<usize> = batches.iter().map(|batch| batch.len()).collect();
        assert_eq!(sizes, [50, 50, 1]);
        let locations: Vec<usize> = batches
            .iter()
            .map(|batch| batch.iter().map(|(_, a)| a.levels().len()).sum())
            .collect();
        assert_eq!(locations, [99, 100, 2]);
        assert!(locations.iter().all(|n| *n <= MAX_LOCATIONS_PER_REQUEST));
        assert!(station_batches(&[]).is_empty());
    }
}
