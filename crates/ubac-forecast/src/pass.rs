// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! One pass: the forecasts of every station asked to Open-Meteo, a hundred locations a
//! request, and stored where the site reads them.
//!
//! A pass asks once for each station (issue #114): at the bottom and at the top of its pistes,
//! or at its reference altitude, fourteen days, stored as one object per station
//! ([`station_key`]). The bulletins are read from the same answers, at the level
//! [`Altitudes::bulletin`] names, over their first seven days, and stored last as one object
//! ([`BULLETINS_KEY`]). Before, a second request asked every station at its reference altitude
//! for the bulletins alone: a call a station and a pass, of the 10 000 a day of the free tier.
//!
//! A pass may leave stations out (issue #116): the small resorts are asked by the first pass of
//! the day only ([`Asked`]). A station a pass does not ask keeps what the pass before stored, as
//! a station whose request failed does, and stays in the bulletins.
//!
//! What a pass could not fetch or store is left as the pass before wrote it. The station
//! forecasts fail a request at a time: the stations of a failed request keep their forecast of
//! the pass before, with its date, and the other requests go on. The bulletins are one object,
//! written whole: the stations of a failed request, and those the pass did not ask, keep their
//! days of the bulletins stored before, which the pass reads back only then. A pass never fails
//! as a whole: it reports what it wrote and what it could not ([`PassReport`]).
//!
//! The requests are spaced so that a pass stays under the calls a minute Open-Meteo allows:
//! see [`CALLS_PER_MINUTE`].
use crate::altitudes::Altitudes;
use crate::asked::Asked;
use crate::bulletins::{BULLETINS_KEY, Bulletins, BulletinsError, DatedDays};
use crate::open_meteo::{
    Forecast, ForecastError, Location, MAX_LOCATIONS_PER_REQUEST, calls_per_location, forecast_url,
    parse_forecasts,
};
use crate::station::{StationWeather, station_key};
use core::fmt::Display;
use core::time::Duration;
use ubac_core::stations::Station;
use ubac_core::status::Timestamp;

/// What a pass needs from outside: the network, the place its answers are stored in and read
/// back from, the wait between two requests and the clock. The Worker gives its HTTP client, its
/// R2 bucket and its timer; `make forecasts` gives a directory; a test gives recorded answers and
/// never waits.
///
/// The futures are not asked to be `Send`: in a Worker they hold JavaScript values, and a pass
/// runs its requests one after the other on one thread.
pub trait Services {
    /// Why a request, a write or a read failed.
    type Error: Display;

    /// The body of the answer to a GET on `url`, when its status is a success.
    fn fetch(&self, url: String) -> impl Future<Output = Result<String, Self::Error>>;

    /// Stores `body`, a JSON text, under `key`, in place of what was there.
    fn store(&self, key: String, body: String) -> impl Future<Output = Result<(), Self::Error>>;

    /// The JSON text stored under `key`, `None` when nothing is. A pass reads only the
    /// bulletins it is about to replace, and only when a station has no answer, because its
    /// request failed or because the pass did not ask it: a pass that asks every station and gets
    /// every answer reads nothing.
    fn load(&self, key: String) -> impl Future<Output = Result<Option<String>, Self::Error>>;

    /// Waits `duration`.
    fn pause(&self, duration: Duration) -> impl Future<Output = ()>;

    /// The time it is. Read once an answer is received, it is the time of the fetch.
    fn now(&self) -> Timestamp;
}

/// A station of a pass, the altitudes it is asked its forecast for, and whether this pass asks
/// it.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// The station.
    pub station: &'a Station,
    /// The altitudes of its forecast, which the Worker and `make forecasts` take from the
    /// station ([`Altitudes::for_station`]): the reference altitude when it lacks the ends of
    /// its pistes.
    pub altitudes: Altitudes,
    /// Whether the pass asks the station. One it does not ask keeps its forecast of the pass
    /// before, and its days of the bulletins before, matched by date: it stays in the bulletins
    /// the pass stores.
    pub asked: bool,
}

/// The targets of a pass over `stations`, in their order: each at the altitudes it holds
/// ([`Altitudes::for_station`]), asked when `asked` includes it. The Worker and `make forecasts`
/// give every station of the site: the bulletins list them all, asked or not.
#[must_use]
pub fn targets(stations: &[Station], asked: Asked) -> Vec<Target<'_>> {
    stations
        .iter()
        .map(|station| Target {
            station,
            altitudes: Altitudes::for_station(station),
            asked: asked.includes(station),
        })
        .collect()
}

/// API calls a pass allows itself in a minute. The free tier of Open-Meteo allows "600 calls /
/// min", "5.000 calls / hour" and "10.000 calls / day" (open-meteo.com/en/terms, read on
/// 2026-12-17), and counts each location of a request as a call or more
/// ([`calls_per_location`]). The wait after a request pays for that request, so a window of a
/// minute holds this many calls plus one request at most: 450 and the 100 calls of a hundred
/// locations stay under 600.
///
/// With the 569 stations of 2026-12-21 (France, Andorra, Spain and Switzerland), 298 asked at
/// both ends of their pistes, more than 400 m apart since issue #118
/// ([`MIN_ALTITUDE_SPAN_M`](crate::MIN_ALTITUDE_SPAN_M)), and 271 at their reference altitude,
/// a pass over every station is 867 locations, a call each since issue #120 asks 10 variables,
/// spread over about two minutes. Since issue #116 the 212 small resorts
/// ([`SMALL_RESORT_KM`](crate::SMALL_RESORT_KM)), 222 locations, are asked by the first pass of
/// the day only: the two others ask the 357 larger stations, 645 locations and as many calls,
/// in about a minute and a half. Three passes a day are then 2 157 calls; asking every station at each
/// of them would be 2 601. With the 13 variables of the query before issue #120, a location was
/// 1.3 calls and three passes 2 804. Over 200 m, before issue #118, 412 stations were asked at
/// both ends and three passes were 3 116 calls. Before issue #114 a pass also asked the
/// bulletins, a call more for each station. A pass does not check the hourly and the daily
/// limits: the stations of a continent would need more than the free tier gives in a day.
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
    /// The object a pass is about to replace could not be read: it is left as it is, rather
    /// than replaced without the days it holds.
    #[error("reading {key}: {reason}")]
    Load {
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
    /// Stations the pass did not ask ([`Target::asked`]). In the bulletins the pass stored, they
    /// hold their days of the bulletins before, or days without a measure.
    pub not_asked: usize,
    /// Stations the pass asked whose request failed. In the bulletins the pass stored, they hold
    /// their days of the bulletins before, or days without a measure.
    pub unanswered: usize,
    /// Stations whose detailed forecast the pass stored.
    pub stations: usize,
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
        self.failures.is_empty()
    }
}

impl Display for PassReport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "forecast pass: bulletins of {} stations ({} not asked, {} without an answer) and {} \
             station forecasts stored, {} requests, {:.0} Open-Meteo calls, {} failures",
            self.bulletins,
            self.not_asked,
            self.unanswered,
            self.stations,
            self.requests,
            self.calls,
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
    ) -> Result<(Vec<Forecast>, Timestamp), PassError> {
        if !self.owed.is_zero() {
            self.services.pause(self.owed).await;
        }
        let calls = locations.len() as f64 * calls_per_location();
        self.owed = wait_after(calls);
        self.report.requests += 1;
        self.report.calls += calls;
        let url = forecast_url(self.endpoint, locations);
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

    /// Stores the bulletins of `stations`, from `answered`, the days of the answer of each
    /// station in the same order, `None` for a station whose request failed or that the pass did
    /// not ask. The last answer was received at `fetched_at`. The stations without an answer
    /// keep their days of the bulletins stored before, which are read only then. Returns the
    /// stations of the bulletins.
    async fn bulletins(
        &mut self,
        stations: &[&Station],
        answered: Vec<Option<DatedDays>>,
        fetched_at: Timestamp,
    ) -> Result<usize, PassError> {
        let before = if self.report.unanswered == 0 && self.report.not_asked == 0 {
            None
        } else {
            let key = BULLETINS_KEY.to_owned();
            let stored =
                self.services
                    .load(key.clone())
                    .await
                    .map_err(|error| PassError::Load {
                        key,
                        reason: error.to_string(),
                    })?;
            // Bulletins of another version, or no bulletins at all: the stations without an
            // answer have days without a measure.
            stored.as_deref().and_then(Bulletins::read)
        };
        let bulletins = Bulletins::assemble(stations, answered, before, fetched_at)?;
        self.store(BULLETINS_KEY.to_owned(), &bulletins).await?;
        Ok(bulletins.stations.len())
    }

    /// Fetches and stores the forecast of each of `stations`, one request per batch. A request
    /// that fails is reported and the next one goes on. Returns the days of the bulletins of each
    /// station in its order, read from the level [`Altitudes::bulletin`] names, `None` for a
    /// station whose request failed, and the time of the last answer, `None` when none came.
    async fn stations(
        &mut self,
        stations: &[(&Station, Altitudes)],
    ) -> (Vec<Option<DatedDays>>, Option<Timestamp>) {
        let mut answered = Vec::with_capacity(stations.len());
        let mut last_answer = None;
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
            let (forecasts, fetched_at) = match self.request(&request, &locations).await {
                Ok(answer) => answer,
                Err(error) => {
                    self.report.failures.push(error);
                    answered.extend(batch.iter().map(|_| None));
                    continue;
                }
            };
            last_answer = Some(fetched_at);
            let mut forecasts = forecasts.into_iter();
            for (station, altitudes) in batch {
                let levels: Vec<Forecast> =
                    forecasts.by_ref().take(altitudes.levels().len()).collect();
                // The days of the bulletins, read now: the answer is not kept for them.
                let bulletin = altitudes
                    .levels()
                    .iter()
                    .position(|level| *level == altitudes.bulletin());
                answered.push(
                    bulletin
                        .and_then(|position| levels.get(position))
                        .map(DatedDays::of),
                );
                let weather = StationWeather::at(station, *altitudes, levels, fetched_at);
                match self.store(station_key(&station.slug), &weather).await {
                    Ok(()) => self.report.stations += 1,
                    Err(error) => self.report.failures.push(error),
                }
            }
        }
        (answered, last_answer)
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

/// Runs one pass over `targets` with the Open-Meteo API at `endpoint`: fetches and stores the
/// forecast of each station it asks, then the bulletins of every station, read from the same
/// answers. See the module for what a failure, or a station not asked, leaves.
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
    let asked: Vec<(&Station, Altitudes)> = targets
        .iter()
        .filter(|target| target.asked)
        .map(|target| (target.station, target.altitudes))
        .collect();
    run.report.not_asked = targets.len() - asked.len();
    let (fresh, last_answer) = run.stations(&asked).await;
    run.report.unanswered = fresh.iter().filter(|days| days.is_none()).count();
    // The days of every target in its order, as the bulletins zip them with the stations: `None`
    // for a station the pass did not ask.
    let mut fresh = fresh.into_iter();
    let answered: Vec<Option<DatedDays>> = targets
        .iter()
        .map(|target| {
            if target.asked {
                fresh.next().flatten()
            } else {
                None
            }
        })
        .collect();
    // No answer at all: the bulletins before stay as they are, and every failure is reported.
    if let Some(fetched_at) = last_answer {
        let every_station: Vec<&Station> = targets.iter().map(|target| target.station).collect();
        match run.bulletins(&every_station, answered, fetched_at).await {
            Ok(stations) => run.report.bulletins = stations,
            Err(error) => run.report.failures.push(error),
        }
    }
    run.report
}

#[cfg(test)]
mod tests {
    use super::{CALLS_PER_MINUTE, station_batches, wait_after};
    use crate::altitudes::Altitudes;
    use crate::open_meteo::{MAX_LOCATIONS_PER_REQUEST, calls_per_location};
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
        // A minute holds the calls the waits allow, plus the largest request: 100 calls.
        let largest = MAX_LOCATIONS_PER_REQUEST as f64 * calls_per_location();
        assert!((largest - 100.0).abs() < 1e-9, "{largest}");
        assert!(CALLS_PER_MINUTE + largest < 600.0);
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
