// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A whole pass through the public API, with services held in memory: recorded answers in
//! place of Open-Meteo, a map in place of the R2 bucket, and a wait that only counts. No test
//! here reaches another host, and none waits.
use core::cell::{Cell, RefCell};
use core::time::Duration;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use ubac_core::stations::{Station, lire_stations, station_par_slug};
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::{FORECAST_ENDPOINT, MAX_LOCATIONS_PER_REQUEST};
use ubac_forecast::pass::{self, CALLS_PER_MINUTE};
use ubac_forecast::{
    Altitudes, BULLETINS_KEY, Bulletins, PassError, Services, StationWeather, Target, station_key,
};

/// Recorded answer to the query of the bulletins for Gourette alone: a single object.
const BULLETIN: &str = include_str!("fixtures/open-meteo-one-station-arome.json");
/// Recorded answer to the station query for Gourette alone: a single object.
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

/// Whether `url` is the request of the station pages, and not the one of the bulletins.
fn is_station_query(url: &str) -> bool {
    url.contains("&current=")
}

/// The services of a pass, in memory.
#[derive(Default)]
struct Memory {
    /// The URLs asked, in the order of the requests.
    urls: RefCell<Vec<String>>,
    /// What is stored, by key.
    stored: RefCell<BTreeMap<String, String>>,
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
}

impl Memory {
    fn stored(&self, key: &str) -> Option<String> {
        self.stored.borrow().get(key).cloned()
    }

    fn keys(&self) -> Vec<String> {
        self.stored.borrow().keys().cloned().collect()
    }
}

impl Services for Memory {
    type Error = String;

    /// Answers as Open-Meteo does: one object for one location, a list for several.
    async fn fetch(&self, url: String) -> Result<String, String> {
        let position = self.urls.borrow().len();
        let locations = parameter(&url, "latitude").len();
        let forecast = if is_station_query(&url) {
            DETAIL
        } else {
            BULLETIN
        };
        self.urls.borrow_mut().push(url);
        if self.failing_requests.contains(&position) {
            return Err("HTTP status server error (503 Service Unavailable)".to_owned());
        }
        self.minutes.set(self.minutes.get() + 1);
        let answered = if self.short_answers.contains(&position) {
            locations - 1
        } else {
            locations
        };
        Ok(if answered == 1 {
            forecast.to_owned()
        } else {
            format!("[{}]", vec![forecast; answered].join(","))
        })
    }

    async fn store(&self, key: String, body: String) -> Result<(), String> {
        if self.refused_keys.contains(&key) {
            return Err("the bucket did not answer".to_owned());
        }
        self.stored.borrow_mut().insert(key, body);
        Ok(())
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
            altitudes: Some(Altitudes::BottomAndTop {
                bottom: 1353,
                top: 2455,
            }),
        })
        .collect()
}

fn known(slug: &str) -> &'static Station {
    station_par_slug(slug).expect("should be a known station")
}

#[tokio::test]
async fn pass_stores_the_bulletins_and_one_forecast_per_station() {
    let targets = [
        Target {
            station: known("la-pierre-saint-martin"),
            altitudes: Some(Altitudes::Reference(1850)),
        },
        Target {
            station: known("gourette"),
            altitudes: Some(Altitudes::BottomAndTop {
                bottom: 1353,
                top: 2455,
            }),
        },
        Target {
            station: known("baqueira-beret"),
            altitudes: None,
        },
    ];
    let memory = Memory::default();

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(report.bulletins, 3, "every station is in the bulletins");
    assert_eq!(report.stations, 2);
    assert_eq!(report.without_altitudes, 1);
    assert_eq!(
        report.requests, 2,
        "one for the bulletins, one for the pages"
    );
    assert!(
        (report.calls - (3.0 + 3.0 * 1.3)).abs() < 1e-9,
        "{}",
        report.calls
    );
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert!(!report.is_complete(), "a station was left out");
    assert_eq!(
        memory.keys(),
        [
            "bulletins.json",
            "stations/gourette.json",
            "stations/la-pierre-saint-martin.json"
        ]
    );
    let urls = memory.urls.borrow().clone();
    assert!(urls[0].starts_with("https://api.open-meteo.com/v1/forecast?latitude=42.978,"));
    assert_eq!(parameter(&urls[0], "elevation"), ["1850", "1800", "2000"]);
    assert_eq!(parameter(&urls[0], "forecast_days"), ["7"]);
    assert_eq!(
        parameter(&urls[1], "elevation"),
        ["1850", "1353", "2455"],
        "the reference of the first, then both ends of the second"
    );
    assert_eq!(parameter(&urls[1], "forecast_days"), ["14"]);
    let bulletins = Bulletins::read(&memory.stored(BULLETINS_KEY).expect("should be stored"))
        .expect("should read the bulletins");
    assert_eq!(bulletins.fetched_at, Timestamp(FIRST_ANSWER));
    assert_eq!(bulletins.dates.len(), 7);
    let slugs: Vec<&str> = bulletins.stations.iter().map(|s| s.slug.as_str()).collect();
    assert_eq!(
        slugs,
        ["la-pierre-saint-martin", "gourette", "baqueira-beret"]
    );
    let gourette = memory
        .stored(&station_key("gourette"))
        .and_then(|text| StationWeather::read(&text))
        .expect("should read the forecast of Gourette");
    assert_eq!(gourette.nom, "Gourette");
    assert_eq!(
        gourette.fetched_at,
        Some(Timestamp(FIRST_ANSWER + 60_000)),
        "the time of its own answer, a minute after the bulletins"
    );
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
    assert_eq!(sizes, [100, 100, 50, 100, 100, 100, 100, 100]);
    assert_eq!(report.requests, 8);
    let asked: Vec<String> = urls[..3]
        .iter()
        .flat_map(|url| parameter(url, "latitude"))
        .collect();
    let expected: Vec<String> = stations.iter().map(|s| s.lat.to_string()).collect();
    assert_eq!(asked, expected, "every station once, in order");
    for url in &urls {
        assert_eq!(
            parameter(url, "longitude").len(),
            parameter(url, "elevation").len()
        );
        assert!(url.len() < 4000, "URL of {} characters", url.len());
    }
    // 250 calls for the bulletins and 500 × 1.3 for the pages.
    assert!((report.calls - 900.0).abs() < 1e-6, "{}", report.calls);
    let pauses = memory.pauses.borrow().clone();
    assert_eq!(pauses.len(), 7, "a wait before every request but the first");
    let after = |calls: f64| Duration::from_secs_f64(calls * 60.0 / CALLS_PER_MINUTE);
    assert_eq!(pauses[0], after(100.0), "after 100 calls");
    assert_eq!(pauses[2], after(50.0), "after 50 calls");
    assert_eq!(pauses[3], after(130.0), "after 130 calls");
    // The wait before a request pays for the request before it: over the pass, the calls
    // before the last request are spread at the pace of the quota.
    let waited: f64 = pauses.iter().map(Duration::as_secs_f64).sum();
    let paid = (report.calls - 130.0) * 60.0 / CALLS_PER_MINUTE;
    assert!((waited - paid).abs() < 1e-6, "{waited} s for {paid} s");
    assert_eq!(memory.keys().len(), 251);
}

#[tokio::test]
async fn failed_request_of_the_bulletins_keeps_the_bulletins_of_the_pass_before() {
    let stations = many_stations(150);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        // The second of the two requests of the bulletins.
        failing_requests: vec![1],
        ..Memory::default()
    };
    memory
        .stored
        .borrow_mut()
        .insert(BULLETINS_KEY.to_owned(), "the pass before".to_owned());

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(
        report.bulletins, 0,
        "a partial list would shift the stations"
    );
    assert_eq!(
        memory.stored(BULLETINS_KEY).as_deref(),
        Some("the pass before")
    );
    assert_eq!(report.failures.len(), 1);
    assert!(
        matches!(&report.failures[0], PassError::Fetch { request, .. }
            if request == "bulletins, request 2 of 2"),
        "{:?}",
        report.failures
    );
    assert_eq!(
        report.failures[0].to_string(),
        "bulletins, request 2 of 2: HTTP status server error (503 Service Unavailable)"
    );
    assert_eq!(report.stations, 150, "the station forecasts go on");
    assert!(!report.is_complete());
}

#[tokio::test]
async fn failed_request_of_the_stations_keeps_their_forecasts_and_the_others_are_written() {
    let stations = many_stations(120);
    let targets = at_both_ends(&stations);
    let memory = Memory {
        // Two requests for the bulletins, then three for the pages: the second of the three
        // fails, and the third is answered with a forecast too few.
        failing_requests: vec![3],
        short_answers: vec![4],
        ..Memory::default()
    };
    for station in &stations {
        memory
            .stored
            .borrow_mut()
            .insert(station_key(&station.slug), "the pass before".to_owned());
    }

    let report = pass::run(&memory, FORECAST_ENDPOINT, &targets).await;

    assert_eq!(report.bulletins, 120);
    assert_eq!(report.stations, 50, "the stations of the first request");
    assert_eq!(report.requests, 5, "a failure does not stop the pass");
    let kept = |slug: &str| memory.stored(&station_key(slug)).as_deref() == Some("the pass before");
    assert!(!kept("s0") && !kept("s49"));
    assert!(kept("s50") && kept("s99"), "the request that failed");
    assert!(kept("s100") && kept("s119"), "the answer that was refused");
    assert!(matches!(&report.failures[0], PassError::Fetch { .. }));
    assert_eq!(
        report.failures[1].to_string(),
        "station forecasts, request 3 of 3: Open-Meteo answered for 39 locations out of 40"
    );
    assert_eq!(report.failures.len(), 2);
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
            "bulletins.json: the bucket did not answer",
            "stations/s1.json: the bucket did not answer"
        ]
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
        "forecast pass: bulletins of 0 stations and 0 station forecasts stored, 0 requests, \
         0 Open-Meteo calls, 0 stations without altitudes, 0 failures"
    );
}
