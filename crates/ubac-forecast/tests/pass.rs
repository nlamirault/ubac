// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A whole pass through the public API, with services held in memory: recorded answers in
//! place of Open-Meteo, a map in place of the R2 bucket, and a wait that only counts. No test
//! here reaches another host, and none waits.
use core::cell::{Cell, RefCell};
use core::time::Duration;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use ubac_core::stations::{STATIONS, Station, lire_stations, station_par_slug};
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::{
    FORECAST_DAYS, FORECAST_ENDPOINT, MAX_LOCATIONS_PER_REQUEST, calls_per_location,
};
use ubac_forecast::pass::{self, CALLS_PER_MINUTE};
use ubac_forecast::{
    Altitudes, Asked, BULLETINS_KEY, BULLETINS_VERSION, Bulletins, Jour, PassError, Services,
    StationDays, StationWeather, Target, is_small_resort, station_key,
};

/// Recorded answer to the station query for Gourette alone: a single object, 14 days from
/// 2026-12-16.
const DETAIL: &str = include_str!("fixtures/open-meteo-station-detail.json");

/// The time of the first answer of a pass: 2026-12-17T09:05:00Z.
const FIRST_ANSWER: u64 = 1_797_498_300_000;

/// Values of a comma separated parameter of a forecast URL.
fn parameter(url: &str, name: &str) -> Vec<String> {
    let (_, query) = url.split_once('?').expect("should hold a query");
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.split(',').map(str::to_owned).collect())
        .expect("should hold the parameter")
}

/// The dates of the recorded answer, in its order.
fn answer_dates() -> Vec<String> {
    let detail: Value = serde_json::from_str(DETAIL).expect("should read the recorded answer");
    serde_json::from_value(detail["daily"]["time"].clone()).expect("should hold the dates")
}

/// The services of a pass, in memory.
#[derive(Default)]
struct Memory {
    /// The URLs asked, in the order of the requests.
    urls: RefCell<Vec<String>>,
    /// What is stored, by key.
    stored: RefCell<BTreeMap<String, String>>,
    /// The keys read, in their order.
    loads: RefCell<Vec<String>>,
    /// The waits asked, in their order.
    pauses: RefCell<Vec<Duration>>,
    /// Minutes since [`FIRST_ANSWER`]: the clock moves a minute with each answer.
    minutes: Cell<u64>,
    /// The requests that fail, by their position among all the requests of the pass.
    failing_requests: Vec<usize>,
    /// The requests answered with one forecast too few, by their position.
    short_answers: Vec<usize>,
    /// The keys the store refuses.
    refused_keys: Vec<String>,
    /// Whether the store refuses every read.
    refused_loads: bool,
}

impl Memory {
    fn stored(&self, key: &str) -> Option<String> {
        self.stored.borrow().get(key).cloned()
    }

    fn keys(&self) -> Vec<String> {
        self.stored.borrow().keys().cloned().collect()
    }

    fn bulletins(&self) -> Bulletins {
        Bulletins::read(&self.stored(BULLETINS_KEY).expect("should be stored"))
            .expect("should read the bulletins")
    }
}

impl Services for Memory {
    type Error = String;

    /// Answers as Open-Meteo does: one object for one location, a list for several. Each
    /// location is the recorded answer, with the highest temperature of its first day set to its
    /// elevation: a bulletin tells which location it was read from.
    async fn fetch(&self, url: String) -> Result<String, String> {
        let position = self.urls.borrow().len();
        let elevations = parameter(&url, "elevation");
        self.urls.borrow_mut().push(url);
        if self.failing_requests.contains(&position) {
            return Err("HTTP status server error (503 Service Unavailable)".to_owned());
        }
        self.minutes.set(self.minutes.get() + 1);
        let answered = if self.short_answers.contains(&position) {
            elevations.len() - 1
        } else {
            elevations.len()
        };
        let detail: Value = serde_json::from_str(DETAIL).expect("should read the recorded answer");
        let forecasts: Vec<Value> = elevations[..answered]
            .iter()
            .map(|elevation| {
                let mut forecast = detail.clone();
                let elevation: f64 = elevation.parse().expect("should be a number");
                forecast["daily"]["temperature_2m_max"][0] = json!(elevation);
                forecast
            })
            .collect();
        Ok(if answered == 1 {
            forecasts[0].to_string()
        } else {
            Value::from(forecasts).to_string()
        })
    }

    async fn store(&self, key: String, body: String) -> Result<(), String> {
        if self.refused_keys.contains(&key) {
            return Err("the bucket did not answer".to_owned());
        }
        self.stored.borrow_mut().insert(key, body);
        Ok(())
    }

    async fn load(&self, key: String) -> Result<Option<String>, String> {
        let stored = self.stored(&key);
        self.loads.borrow_mut().push(key);
        if self.refused_loads {
            return Err("the bucket did not answer".to_owned());
        }
        Ok(stored)
    }

    async fn pause(&self, duration: Duration) {
        self.pauses.borrow_mut().push(duration);
    }

    fn now(&self) -> Timestamp {
        Timestamp(FIRST_ANSWER + (self.minutes.get().saturating_sub(1)) * 60_000)
    }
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

/// Every one of `stations` asked at the bottom and at the top of the same pistes.
fn at_both_ends(stations: &[Station]) -> Vec<Target<'_>> {
    stations
        .iter()
        .map(|station| Target {
            station,
            altitudes: Altitudes::BottomAndTop {
                bottom: 1353,
                top: 2455,
            },
            asked: true,
        })
        .collect()
}

/// `targets`, with the stations `slugs` left out of the requests of the pass.
fn leaving_out<'a>(mut targets: Vec<Target<'a>>, slugs: &[&str]) -> Vec<Target<'a>> {
    for target in &mut targets {
        target.asked = !slugs.contains(&target.station.slug.as_str());
    }
    targets
}

/// Bulletins of a pass before, over the first days of the recorded answer, where each of
/// `slugs` has the highest temperature of each day set to its position.
fn bulletins_before(slugs: &[&str]) -> Bulletins {
    Bulletins {
        version: BULLETINS_VERSION,
        fetched_at: Timestamp(FIRST_ANSWER - 8 * 3_600_000),
        dates: answer_dates()[..FORECAST_DAYS].to_vec(),
        stations: slugs
            .iter()
            .map(|slug| StationDays {
                slug: (*slug).to_owned(),
                jours: (0..FORECAST_DAYS)
                    .map(|day| Jour {
                        temp_max: Some(day as f64),
                        ..Jour::default()
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn known(slug: &str) -> &'static Station {
    station_par_slug(slug).expect("should be a known station")
}

/// The days of the station `slug` in `bulletins`.
fn days_of<'a>(bulletins: &'a Bulletins, slug: &str) -> &'a [Jour] {
    &bulletins
        .stations
        .iter()
        .find(|station| station.slug == slug)
        .expect("should be in the bulletins")
        .jours
}

/// The highest temperature of each day of the station `slug` in `bulletins`.
fn temp_max(bulletins: &Bulletins, slug: &str) -> Vec<Option<f64>> {
    days_of(bulletins, slug)
        .iter()
        .map(|day| day.temp_max)
        .collect()
}

#[tokio::test]
async fn pass_stores_the_bulletins_and_one_forecast_per_station_from_one_request() {
    let targets = [
        Target {
            station: known("la-pierre-saint-martin"),
            altitudes: Altitudes::Reference(1850),
            asked: true,
        },
        Target {
            station: known("gourette"),
            altitudes: Altitudes::BottomAndTop {
                bottom: 1353,
                top: 2455,
            },
            asked: true,
        },
        Target {
            station: known("baqueira-beret"),
            altitudes: Altitudes::Reference(2000),
            asked: true,
        },
    ];
    let memory = Memory::default();

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert!(report.is_complete(), "{:?}", report.failures);
    assert_eq!(
        (report.bulletins, report.not_asked, report.unanswered),
        (3, 0, 0)
    );
    assert_eq!(report.stations, 3);
    assert_eq!(
        report.requests, 1,
        "the bulletins have no request of their own"
    );
    // Four locations, a call each.
    assert!((report.calls - 4.0).abs() < 1e-9, "{}", report.calls);
    assert!(
        memory.loads.borrow().is_empty(),
        "a pass with every answer reads nothing"
    );
    assert_eq!(
        memory.keys(),
        [
            "bulletins.json",
            "stations/baqueira-beret.json",
            "stations/gourette.json",
            "stations/la-pierre-saint-martin.json"
        ]
    );
    let urls = memory.urls.borrow().clone();
    assert!(urls[0].starts_with("https://api.open-meteo.com/v1/forecast?latitude=42.978,"));
    assert_eq!(
        parameter(&urls[0], "elevation"),
        ["1850", "1353", "2455", "2000"],
        "the reference of the first, both ends of the second"
    );
    assert_eq!(parameter(&urls[0], "forecast_days"), ["14"]);

    let bulletins = memory.bulletins();
    assert_eq!(bulletins.fetched_at, Timestamp(FIRST_ANSWER));
    assert_eq!(bulletins.dates, answer_dates()[..FORECAST_DAYS]);
    let slugs: Vec<&str> = bulletins.stations.iter().map(|s| s.slug.as_str()).collect();
    assert_eq!(
        slugs,
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
    );
    assert_eq!(
        temp_max(&bulletins, "la-pierre-saint-martin")[0],
        Some(1850.0)
    );
    assert_eq!(
        temp_max(&bulletins, "gourette")[0],
        Some(2455.0),
        "the top of the pistes, not the bottom"
    );
    assert_eq!(temp_max(&bulletins, "baqueira-beret")[0], Some(2000.0));

    let gourette = memory
        .stored(&station_key("gourette"))
        .and_then(|text| StationWeather::read(&text))
        .expect("should read the forecast of Gourette");
    assert_eq!(gourette.nom, "Gourette");
    assert_eq!(gourette.fetched_at, Some(Timestamp(FIRST_ANSWER)));
    let levels: Vec<(String, u32)> = gourette
        .levels
        .iter()
        .map(|level| {
            let name = serde_json::to_value(level.level).expect("should serialize the level");
            (
                name.as_str().expect("should be a text").to_owned(),
                level.altitude,
            )
        })
        .collect();
    assert_eq!(
        levels,
        [("bottom".to_owned(), 1353), ("top".to_owned(), 2455)]
    );
    assert_eq!(gourette.levels[0].meteo.daily.time.len(), 14);
}

#[tokio::test]
async fn no_request_holds_more_than_a_hundred_locations_and_the_requests_are_spaced() {
    let stations = many_stations(2 * MAX_LOCATIONS_PER_REQUEST + 50);
    let targets = at_both_ends(&stations);
    let memory = Memory::default();

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(MAX_LOCATIONS_PER_REQUEST, 100);
    assert!(report.is_complete(), "{:?}", report.failures);
    assert_eq!((report.bulletins, report.stations), (250, 250));
    let urls = memory.urls.borrow().clone();
    let sizes: Vec<usize> = urls
        .iter()
        .map(|url| parameter(url, "latitude").len())
        .collect();
    assert_eq!(sizes, [100, 100, 100, 100, 100]);
    assert_eq!(report.requests, 5);
    let asked: Vec<String> = urls
        .iter()
        .flat_map(|url| parameter(url, "latitude"))
        .collect();
    let expected: Vec<String> = stations
        .iter()
        .flat_map(|s| [s.lat.to_string(), s.lat.to_string()])
        .collect();
    assert_eq!(asked, expected, "every station twice, in order");
    for url in &urls {
        assert_eq!(
            parameter(url, "longitude").len(),
            parameter(url, "elevation").len()
        );
        assert!(url.len() < 4000, "URL of {} characters", url.len());
    }
    // 500 locations at a call each.
    assert!((report.calls - 500.0).abs() < 1e-6, "{}", report.calls);
    let pauses = memory.pauses.borrow().clone();
    assert_eq!(pauses.len(), 4, "a wait before every request but the first");
    let after = |calls: f64| Duration::from_secs_f64(calls * 60.0 / CALLS_PER_MINUTE);
    assert!(pauses.iter().all(|pause| *pause == after(100.0)));
    // The wait before a request pays for the request before it: over the pass, the calls
    // before the last request are spread at the pace of the quota.
    let waited: f64 = pauses.iter().map(Duration::as_secs_f64).sum();
    let paid = (report.calls - 100.0) * 60.0 / CALLS_PER_MINUTE;
    assert!((waited - paid).abs() < 1e-6, "{waited} s for {paid} s");
    assert_eq!(memory.keys().len(), 251);
    assert_eq!(
        memory.bulletins().fetched_at,
        Timestamp(FIRST_ANSWER + 4 * 60_000),
        "the time of the last answer"
    );
}

#[tokio::test]
async fn failed_request_keeps_the_forecasts_and_the_bulletin_days_of_the_pass_before() {
    let stations = many_stations(120);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        // Three requests: the second fails, and the third is answered with a forecast too few.
        failing_requests: vec![1],
        short_answers: vec![2],
        ..Memory::default()
    };
    for station in &stations {
        memory
            .stored
            .borrow_mut()
            .insert(station_key(&station.slug), "the pass before".to_owned());
    }
    // The pass before started on the day before the recorded answer, and knew s60 only.
    let dates = answer_dates();
    let before = Bulletins {
        version: BULLETINS_VERSION,
        fetched_at: Timestamp(FIRST_ANSWER - 8 * 3_600_000),
        dates: core::iter::once("2026-12-15".to_owned())
            .chain(dates[..FORECAST_DAYS - 1].iter().cloned())
            .collect(),
        stations: vec![StationDays {
            slug: "s60".to_owned(),
            jours: (0..FORECAST_DAYS)
                .map(|day| Jour {
                    temp_max: Some(day as f64),
                    ..Jour::default()
                })
                .collect(),
        }],
    };
    memory.stored.borrow_mut().insert(
        BULLETINS_KEY.to_owned(),
        serde_json::to_string(&before).expect("should write the bulletins"),
    );

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(report.requests, 3, "a failure does not stop the pass");
    assert_eq!(report.stations, 50, "the stations of the first request");
    let kept = |slug: &str| memory.stored(&station_key(slug)).as_deref() == Some("the pass before");
    assert!(!kept("s0") && !kept("s49"));
    assert!(kept("s50") && kept("s99"), "the request that failed");
    assert!(kept("s100") && kept("s119"), "the answer that was refused");
    assert!(
        matches!(&report.failures[0], PassError::Fetch { request, .. }
        if request == "station forecasts, request 2 of 3")
    );
    assert_eq!(
        report.failures[1].to_string(),
        "station forecasts, request 3 of 3: Open-Meteo answered for 39 locations out of 40"
    );
    assert_eq!(report.failures.len(), 2);

    assert_eq!((report.bulletins, report.unanswered), (120, 70));
    assert_eq!(*memory.loads.borrow(), [BULLETINS_KEY]);
    let bulletins = memory.bulletins();
    assert_eq!(bulletins.dates, dates[..FORECAST_DAYS]);
    assert_eq!(bulletins.fetched_at, Timestamp(FIRST_ANSWER));
    assert_eq!(bulletins.stations.len(), 120, "every station stays listed");
    assert_eq!(temp_max(&bulletins, "s0")[0], Some(2455.0));
    let mut shifted: Vec<Option<f64>> = (1..FORECAST_DAYS).map(|day| Some(day as f64)).collect();
    shifted.push(None);
    assert_eq!(
        temp_max(&bulletins, "s60"),
        shifted,
        "its days of the pass before, by date, and nothing for the day it did not know"
    );
    assert!(
        days_of(&bulletins, "s100")
            .iter()
            .all(|day| *day == Jour::default()),
        "no answer and no day before"
    );
}

#[tokio::test]
async fn unreadable_bulletins_before_count_as_none() {
    let stations = many_stations(60);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        failing_requests: vec![1],
        ..Memory::default()
    };
    memory
        .stored
        .borrow_mut()
        .insert(BULLETINS_KEY.to_owned(), "the pass before".to_owned());

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!((report.bulletins, report.unanswered), (60, 10));
    assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
    let bulletins = memory.bulletins();
    assert!(
        days_of(&bulletins, "s50")
            .iter()
            .all(|day| *day == Jour::default())
    );
}

#[tokio::test]
async fn failed_read_of_the_bulletins_before_leaves_them_as_they_are() {
    let stations = many_stations(60);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        failing_requests: vec![1],
        refused_loads: true,
        ..Memory::default()
    };
    memory
        .stored
        .borrow_mut()
        .insert(BULLETINS_KEY.to_owned(), "the pass before".to_owned());

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(report.bulletins, 0);
    assert_eq!(report.stations, 50);
    let failures: Vec<String> = report.failures.iter().map(ToString::to_string).collect();
    assert_eq!(
        failures[1],
        "reading bulletins.json: the bucket did not answer"
    );
    assert_eq!(
        memory.stored(BULLETINS_KEY).as_deref(),
        Some("the pass before"),
        "rather than replaced without the days of the failed request"
    );
}

#[tokio::test]
async fn pass_without_an_answer_leaves_the_bulletins_before() {
    let stations = many_stations(3);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        failing_requests: vec![0],
        ..Memory::default()
    };
    memory
        .stored
        .borrow_mut()
        .insert(BULLETINS_KEY.to_owned(), "the pass before".to_owned());

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(
        (report.bulletins, report.stations, report.unanswered),
        (0, 0, 3)
    );
    assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
    assert!(memory.loads.borrow().is_empty());
    assert_eq!(
        memory.stored(BULLETINS_KEY).as_deref(),
        Some("the pass before")
    );
}

#[tokio::test]
async fn refused_write_is_reported_with_its_key_and_the_pass_goes_on() {
    let stations = many_stations(3);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        refused_keys: vec![BULLETINS_KEY.to_owned(), station_key("s1")],
        ..Memory::default()
    };

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!((report.bulletins, report.stations), (0, 2));
    let failures: Vec<String> = report.failures.iter().map(ToString::to_string).collect();
    assert_eq!(
        failures,
        [
            "stations/s1.json: the bucket did not answer",
            "bulletins.json: the bucket did not answer"
        ],
        "the bulletins are stored last"
    );
    assert_eq!(memory.keys(), ["stations/s0.json", "stations/s2.json"]);
}

#[tokio::test]
async fn pass_over_no_station_asks_nothing() {
    let memory = Memory::default();

    let report = pass::run(&memory, FORECAST_ENDPOINT, &[]).await;

    assert!(report.is_complete());
    assert_eq!(report.requests, 0);
    assert!(memory.urls.borrow().is_empty() && memory.keys().is_empty());
    assert_eq!(
        report.to_string(),
        "forecast pass: bulletins of 0 stations (0 not asked, 0 without an answer) and 0 station \
         forecasts stored, 0 requests, 0 Open-Meteo calls, 0 failures"
    );
}

// Issue #116: a pass of 11:00 or 17:00 UTC leaves the small resorts out. They keep their
// forecast of the pass before and their days of its bulletins, which the pass reads for them.
#[tokio::test]
async fn station_not_asked_keeps_its_forecast_and_its_bulletin_days_of_the_pass_before() {
    let stations = many_stations(6);
    let targets = leaving_out(at_both_ends(&stations), &["s1", "s4"]);
    let memory = Memory::default();
    for station in &stations {
        memory
            .stored
            .borrow_mut()
            .insert(station_key(&station.slug), "the pass before".to_owned());
    }
    // The first pass of the day knew s1, and not s4.
    memory.stored.borrow_mut().insert(
        BULLETINS_KEY.to_owned(),
        serde_json::to_string(&bulletins_before(&["s1"])).expect("should write the bulletins"),
    );

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert!(report.is_complete(), "{:?}", report.failures);
    assert_eq!(
        (report.bulletins, report.not_asked, report.unanswered),
        (6, 2, 0)
    );
    assert_eq!((report.stations, report.requests), (4, 1));
    assert!((report.calls - 8.0).abs() < 1e-9, "{}", report.calls);
    let asked: Vec<String> = parameter(&memory.urls.borrow()[0], "latitude");
    let latitude = |slug: &str| {
        let station = stations.iter().find(|s| s.slug == slug);
        station.expect("should be a station").lat.to_string()
    };
    assert!(!asked.contains(&latitude("s1")) && !asked.contains(&latitude("s4")));
    assert_eq!(asked.len(), 8, "the four stations asked, at both ends");
    let kept = |slug: &str| memory.stored(&station_key(slug)).as_deref() == Some("the pass before");
    assert!(kept("s1") && kept("s4"), "the stations not asked");
    assert!(!kept("s0") && !kept("s5"));

    assert_eq!(
        *memory.loads.borrow(),
        [BULLETINS_KEY],
        "a pass that leaves stations out reads the bulletins before, its answers all in"
    );
    let bulletins = memory.bulletins();
    let slugs: Vec<&str> = bulletins.stations.iter().map(|s| s.slug.as_str()).collect();
    assert_eq!(
        slugs,
        ["s0", "s1", "s2", "s3", "s4", "s5"],
        "in their order"
    );
    assert_eq!(bulletins.dates, answer_dates()[..FORECAST_DAYS]);
    assert_eq!(temp_max(&bulletins, "s0")[0], Some(2455.0));
    let before: Vec<Option<f64>> = (0..FORECAST_DAYS).map(|day| Some(day as f64)).collect();
    assert_eq!(
        temp_max(&bulletins, "s1"),
        before,
        "every day of the first pass of the day"
    );
    assert!(
        days_of(&bulletins, "s4")
            .iter()
            .all(|day| *day == Jour::default()),
        "not asked, and no day before"
    );
}

#[tokio::test]
async fn stations_not_asked_are_counted_apart_from_the_failed_requests() {
    let stations = many_stations(120);
    let not_asked: Vec<String> = (110..120).map(|n| format!("s{n}")).collect();
    let not_asked: Vec<&str> = not_asked.iter().map(String::as_str).collect();
    let targets = leaving_out(at_both_ends(&stations), &not_asked);
    let memory = Memory {
        // Three requests for 110 stations at both ends: the second fails.
        failing_requests: vec![1],
        ..Memory::default()
    };
    memory.stored.borrow_mut().insert(
        BULLETINS_KEY.to_owned(),
        serde_json::to_string(&bulletins_before(&["s60", "s119"]))
            .expect("should write the bulletins"),
    );

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(report.requests, 3);
    assert_eq!(
        (report.bulletins, report.not_asked, report.unanswered),
        (120, 10, 50)
    );
    assert_eq!(report.stations, 60);
    assert_eq!(
        report.failures.len(),
        1,
        "a station not asked is no failure"
    );
    assert_eq!(*memory.loads.borrow(), [BULLETINS_KEY], "read once");
    assert_eq!(
        report.to_string(),
        "forecast pass: bulletins of 120 stations (10 not asked, 50 without an answer) and 60 \
         station forecasts stored, 3 requests, 220 Open-Meteo calls, 1 failures"
    );
    let bulletins = memory.bulletins();
    assert_eq!(bulletins.stations.len(), 120);
    let before: Vec<Option<f64>> = (0..FORECAST_DAYS).map(|day| Some(day as f64)).collect();
    assert_eq!(temp_max(&bulletins, "s60"), before, "its request failed");
    assert_eq!(temp_max(&bulletins, "s119"), before, "not asked");
    assert_eq!(temp_max(&bulletins, "s109")[0], Some(2455.0), "asked last");
}

#[tokio::test]
async fn pass_that_asks_no_station_leaves_the_bulletins_before() {
    let stations = many_stations(3);
    let targets = leaving_out(at_both_ends(&stations), &["s0", "s1", "s2"]);
    let memory = Memory::default();
    memory
        .stored
        .borrow_mut()
        .insert(BULLETINS_KEY.to_owned(), "the pass before".to_owned());

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert!(report.is_complete());
    assert_eq!(
        (report.bulletins, report.not_asked, report.requests),
        (0, 3, 0)
    );
    assert!(memory.urls.borrow().is_empty() && memory.loads.borrow().is_empty());
    assert_eq!(
        memory.stored(BULLETINS_KEY).as_deref(),
        Some("the pass before")
    );
}

// Issue #114: the free tier of Open-Meteo gives 10 000 calls a day, and the Worker runs three
// passes a day. Issue #116: the first asks every station, the two others leave the small
// resorts out. Issue #118: a station is asked at both ends of its pistes only when they are more
// than 400 m apart. Issue #120: a location is one call, with the 10 variables of the query. A
// new country, a new threshold or a new variable changes these figures: update them, with the
// doc of `CALLS_PER_MINUTE`, of the scheduled event of the Worker and
// docs/explanation/forecasts.md.
#[test]
fn three_passes_over_the_stations_of_the_site_stay_in_the_free_tier() {
    // The stations a pass asks, and their locations.
    let asked = |asked: Asked| -> (usize, usize) {
        let targets = pass::targets(&STATIONS, asked);
        let targets: Vec<&Target<'_>> = targets.iter().filter(|target| target.asked).collect();
        let locations = targets.iter().map(|t| t.altitudes.levels().len()).sum();
        (targets.len(), locations)
    };
    let calls = |locations: usize| locations as f64 * calls_per_location();
    let (every, every_locations) = asked(Asked::Every);
    let (larger, larger_locations) = asked(Asked::LargerResorts);
    let a_day = calls(every_locations) + 2.0 * calls(larger_locations);

    assert_eq!((STATIONS.len(), every, every_locations), (569, 569, 867));
    assert_eq!((larger, larger_locations), (357, 645));
    let small = STATIONS.iter().filter(|s| is_small_resort(s)).count();
    assert_eq!(
        (small, every_locations - larger_locations),
        (212, 222),
        "the small resorts, asked once a day"
    );
    let at_both_ends = STATIONS
        .iter()
        .filter(|s| Altitudes::for_station(s).levels().len() == 2)
        .count();
    assert_eq!(at_both_ends, 298, "the stations asked at both ends");
    assert!((calls(every_locations) - 867.0).abs() < 1e-6);
    assert!((calls(larger_locations) - 645.0).abs() < 1e-6);
    assert!((a_day - 2157.0).abs() < 1e-6, "{a_day}");
    assert!(a_day < 10_000.0, "{a_day} calls a day");
    // Every station asked at the three passes, as before issue #116.
    assert!((3.0 * calls(every_locations) - 2601.0).abs() < 1e-6);
}
