// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A whole measure pass through the public API, with services held in memory: recorded answers
//! of the networks in place of the networks, and a map in place of the R2 bucket. No test here
//! reaches another host.
use core::cell::RefCell;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::collections::BTreeMap;
use std::io::Write as _;
use ubac_core::status::Timestamp;
use ubac_measures::links::{Link, SensorLinks};
use ubac_measures::meteo_france::{self, yearly_url};
use ubac_measures::pass::{self, PassError};
use ubac_measures::stored::{KEY, NetworkDepths, StoredDepths, VERSION};
use ubac_measures::time::parse_utc;
use ubac_measures::{Network, Reading, SensorId, Services, slf};

/// The list of the posts of Météo-France of 2026-12-23, trimmed to a few posts.
const POSTS: &str = include_str!("fixtures/meteo-france-posts.csv");

/// The file of 2026 of Météo-France as of 2026-12-23, decompressed and trimmed to a few posts.
const NIVO_2026: &str = include_str!("fixtures/meteo-france-nivo-2026.csv");

/// The IMIS stations of SLF of 2026-12-23, trimmed to a few.
const SLF_STATIONS: &str = include_str!("fixtures/slf-stations.json");

/// The measures of SLF of 2026-12-23, trimmed to two hours of a few stations.
const SLF_MEASURES: &str = include_str!("fixtures/slf-measurements.json");

fn at(text: &str) -> Timestamp {
    parse_utc(text).expect("should be a time")
}

/// `text` compressed as Météo-France serves its yearly file.
fn gzip(text: &str) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(text.as_bytes())
        .expect("should compress in memory");
    encoder.finish().expect("should finish the gzip stream")
}

/// Luz Ardiden linked to its post and to the one of Cauterets, and a Swiss station to Davos
/// Stilli: the sensors are those of the recorded lists.
fn links() -> SensorLinks {
    let mut sensors = meteo_france::read_posts(POSTS).expect("should read the posts");
    sensors.extend(slf::read_stations(SLF_STATIONS.as_bytes()).expect("should read stations"));
    let link = |network, code: &str, distance_m| Link {
        sensor: SensorId::new(network, code),
        distance_m,
    };
    let mut links = SensorLinks::compute(sensors, &[]);
    links.stations = BTreeMap::from([
        (
            "luz-ardiden".to_owned(),
            vec![
                link(Network::MeteoFrance, "07953", 671),
                link(Network::MeteoFrance, "07952", 7797),
            ],
        ),
        ("davos".to_owned(), vec![link(Network::Slf, "SLF2", 2400)]),
    ]);
    links
}

/// The services of a pass, in memory.
struct Memory {
    /// The answer to each URL: a URL that is not here fails.
    answers: BTreeMap<String, Vec<u8>>,
    /// The time it is.
    now: Timestamp,
    /// The URLs asked, in their order.
    urls: RefCell<Vec<String>>,
    /// What is stored, by key.
    stored: RefCell<BTreeMap<String, String>>,
    /// The keys read, in their order.
    loads: RefCell<Vec<String>>,
    /// Whether the store refuses every write.
    refuses_writes: bool,
}

impl Memory {
    /// Both networks answer with their recorded answers, on 2026-12-23 at 17:00 UTC.
    fn answering() -> Self {
        Self {
            answers: BTreeMap::from([
                (yearly_url(2026), gzip(NIVO_2026)),
                (
                    slf::MEASURES_URL.to_owned(),
                    SLF_MEASURES.as_bytes().to_vec(),
                ),
            ]),
            now: at("2026-12-23T17:00:00Z"),
            urls: RefCell::default(),
            stored: RefCell::default(),
            loads: RefCell::default(),
            refuses_writes: false,
        }
    }

    fn without(mut self, url: &str) -> Self {
        self.answers.remove(url);
        self
    }

    fn stored_depths(&self) -> StoredDepths {
        let json = self
            .stored
            .borrow()
            .get(KEY)
            .cloned()
            .expect("should be stored");
        StoredDepths::from_json(&json).expect("should read the stored measures")
    }
}

impl Services for Memory {
    type Error = String;

    async fn fetch(&self, url: String) -> Result<Vec<u8>, String> {
        self.urls.borrow_mut().push(url.clone());
        self.answers
            .get(&url)
            .cloned()
            .ok_or_else(|| "HTTP status client error (404 Not Found)".to_owned())
    }

    async fn store(&self, key: String, body: String) -> Result<(), String> {
        if self.refuses_writes {
            return Err("R2 is unavailable".to_owned());
        }
        self.stored.borrow_mut().insert(key, body);
        Ok(())
    }

    async fn load(&self, key: String) -> Result<Option<String>, String> {
        self.loads.borrow_mut().push(key.clone());
        Ok(self.stored.borrow().get(&key).cloned())
    }

    fn now(&self) -> Timestamp {
        self.now
    }
}

#[tokio::test]
async fn pass_stores_the_latest_measure_of_each_sensor_of_a_station() {
    let memory = Memory::answering();

    let report = pass::run(&memory, &links()).await;

    assert!(report.is_complete(), "{:?}", report.failures);
    assert!(report.stored);
    assert_eq!(
        *memory.urls.borrow(),
        [yearly_url(2026), slf::MEASURES_URL.to_owned()]
    );
    assert!(
        memory.loads.borrow().is_empty(),
        "nothing to keep, nothing read"
    );
    let stored = memory.stored_depths();
    let reading = |network, code: &str| {
        stored
            .networks
            .get(&network)
            .and_then(|depths| depths.readings.get(code))
            .copied()
    };
    assert_eq!(
        reading(Network::MeteoFrance, "07953"),
        Some(Reading {
            depth_cm: 55,
            measured_at: at("2026-12-22T09:40:00Z"),
        })
    );
    assert_eq!(
        reading(Network::MeteoFrance, "07952").map(|reading| reading.depth_cm),
        Some(80)
    );
    assert_eq!(
        reading(Network::Slf, "SLF2"),
        Some(Reading {
            depth_cm: 43,
            measured_at: at("2026-12-23T14:00:00Z"),
        })
    );
    assert_eq!(
        stored.networks[&Network::MeteoFrance].readings.len(),
        2,
        "only the sensors of a station are stored"
    );
    assert_eq!(stored.networks[&Network::Slf].readings.len(), 1);
    assert_eq!(stored.networks[&Network::Slf].fetched_at, memory.now);
    let slf_report = &report.networks[&Network::Slf];
    assert_eq!(
        (slf_report.requests, slf_report.measures, slf_report.sensors),
        (1, 15, 1)
    );
}

#[tokio::test]
async fn network_without_an_answer_keeps_its_measures_of_the_pass_before() {
    let before = StoredDepths {
        version: VERSION,
        networks: BTreeMap::from([(
            Network::Slf,
            NetworkDepths {
                fetched_at: at("2026-12-23T11:00:00Z"),
                readings: BTreeMap::from([(
                    "SLF2".to_owned(),
                    Reading {
                        depth_cm: 40,
                        measured_at: at("2026-12-23T10:30:00Z"),
                    },
                )]),
            },
        )]),
    };
    let memory = Memory::answering().without(slf::MEASURES_URL);
    memory.stored.borrow_mut().insert(
        KEY.to_owned(),
        serde_json::to_string(&before).expect("should write the measures"),
    );

    let report = pass::run(&memory, &links()).await;

    assert!(report.stored);
    assert!(!report.networks[&Network::Slf].answered);
    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Fetch { url, .. }] if url == slf::MEASURES_URL
    ));
    assert_eq!(*memory.loads.borrow(), [KEY]);
    let stored = memory.stored_depths();
    assert_eq!(
        stored.networks[&Network::Slf],
        before.networks[&Network::Slf]
    );
    assert_eq!(
        stored.networks[&Network::MeteoFrance].fetched_at,
        memory.now,
        "the network that answered is replaced"
    );
}

#[tokio::test]
async fn pass_without_any_answer_stores_nothing() {
    let memory = Memory::answering()
        .without(slf::MEASURES_URL)
        .without(&yearly_url(2026));

    let report = pass::run(&memory, &links()).await;

    assert!(!report.stored);
    assert_eq!(report.failures.len(), 2);
    assert!(memory.stored.borrow().is_empty());
    assert!(memory.loads.borrow().is_empty());
    assert_eq!(
        report.to_string(),
        "measure pass: meteo-france 0 sensors of 0 measures (0 unreadable, 1 requests, no \
         answer), slf 0 sensors of 0 measures (0 unreadable, 1 requests, no answer), nothing \
         stored, 2 failures"
    );
}

#[tokio::test]
async fn first_days_of_january_read_the_file_of_the_year_before_too() {
    let mut memory = Memory::answering();
    memory.now = at("2027-01-01T03:00:00Z");

    let report = pass::run(&memory, &links()).await;

    assert_eq!(
        *memory.urls.borrow(),
        [
            yearly_url(2026),
            yearly_url(2027),
            slf::MEASURES_URL.to_owned()
        ]
    );
    // The file of the new year is not written yet: the one of the year before is enough.
    assert!(report.networks[&Network::MeteoFrance].answered);
    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Fetch { url, .. }] if *url == yearly_url(2027)
    ));
    assert_eq!(
        memory.stored_depths().networks[&Network::MeteoFrance].readings["07953"].depth_cm,
        55
    );
}

#[tokio::test]
async fn answer_that_is_not_read_or_holds_no_measure_is_a_failure() {
    let mut memory = Memory::answering();
    memory
        .answers
        .insert(yearly_url(2026), b"<html>maintenance</html>".to_vec());
    memory
        .answers
        .insert(slf::MEASURES_URL.to_owned(), b"[]".to_vec());

    let report = pass::run(&memory, &links()).await;

    assert!(!report.stored);
    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Answer { .. }, PassError::Empty(Network::Slf)]
    ));
}

#[tokio::test]
async fn store_that_fails_is_reported() {
    let mut memory = Memory::answering();
    memory.refuses_writes = true;

    let report = pass::run(&memory, &links()).await;

    assert!(!report.stored);
    assert_eq!(
        report
            .failures
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["snow-depths.json: R2 is unavailable"]
    );
}

/// The snow sensors of ARPA Lombardia of 2026-12-23, trimmed to a few.
const LOMBARDY_SENSORS: &str = include_str!("fixtures/arpa-lombardia-sensors.json");

/// The measures of two sensors of ARPA Lombardia of 2026-12-23, trimmed to two hours.
const LOMBARDY_MEASURES: &str = include_str!("fixtures/arpa-lombardia-measures.json");

#[tokio::test]
async fn lombardy_is_asked_the_last_day_of_its_linked_sensors_only() {
    let mut links = links();
    links.sensors.extend(
        ubac_measures::arpa_lombardia::read_sensors(LOMBARDY_SENSORS.as_bytes())
            .expect("should read the sensors"),
    );
    links.sensors.sort_by_key(ubac_measures::Sensor::id);
    links.stations.insert(
        "san-bernardino-pian-cales".to_owned(),
        vec![Link {
            sensor: SensorId::new(Network::ArpaLombardia, "14252"),
            distance_m: 13_893,
        }],
    );
    let mut memory = Memory::answering();
    let url = ubac_measures::arpa_lombardia::measures_url(
        &std::collections::BTreeSet::from(["14252"]),
        memory.now,
    )
    .expect("should ask one sensor");
    memory
        .answers
        .insert(url.clone(), LOMBARDY_MEASURES.as_bytes().to_vec());

    let report = pass::run(&memory, &links).await;

    assert!(report.is_complete(), "{:?}", report.failures);
    assert_eq!(memory.urls.borrow().last(), Some(&url));
    assert!(url.contains("%2714252%27"), "{url}");
    assert!(!url.contains("32384"), "a sensor of no station is asked");
    let lombardy = &memory.stored_depths().networks[&Network::ArpaLombardia];
    assert_eq!(
        lombardy.readings.keys().collect::<Vec<_>>(),
        ["14252"],
        "only the sensors of a station are stored"
    );
    assert_eq!(
        lombardy.readings["14252"],
        Reading {
            depth_cm: 74,
            measured_at: at("2026-12-23T05:50:00Z"),
        }
    );
}
