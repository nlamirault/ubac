// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A whole avalanche pass through the public API, with services held in memory: recorded
//! answers in place of the avalanche services, and a map in place of the R2 bucket. No test
//! here reaches another host.
use core::cell::RefCell;
use core::time::Duration;
use std::collections::BTreeMap;
use ubac_avalanche::pass::{self, PassError};
use ubac_avalanche::{Level, Ratings, RegionRating, Source};
use ubac_core::status::Timestamp;
use ubac_forecast::Services;

/// Recorded answer of the SLF, `https://aws.slf.ch/api/bulletin/caaml/en/json`, on 2026-12-23
/// at about 14:00 UTC, trimmed to the bulletins of three micro-regions: CH-5221 (Domleschg -
/// Lenzerheide, considerable), CH-4115 (Martigny - Verbier, moderate) and CH-3221 (Toggenburg,
/// low). Each bulletin is kept whole.
const SLF: &str = include_str!("fixtures/slf-caaml-three-regions.json");

/// Recorded answer of Lauegi,
/// `https://static.lauegi.report/albina_files_local/latest/ES-CT-L_en_CAAMLv6.json`, on
/// 2026-12-23 at about 14:00 UTC, whole: one bulletin for ES-CT-L-01, -02 and -03.
const LAUEGI: &str = include_str!("fixtures/lauegi-caaml.json");

/// 2026-12-22T16:00:00Z, 2026-12-23T07:00:00Z, 12:00:00Z and 16:00:00Z.
const EVENING_BEFORE: Timestamp = Timestamp(1_797_955_200_000);
const MORNING: Timestamp = Timestamp(1_798_009_200_000);
const NOON: Timestamp = Timestamp(1_798_027_200_000);
const AFTERNOON: Timestamp = Timestamp(1_798_041_600_000);

/// The services of a pass, in memory.
#[derive(Default)]
struct Memory {
    /// The answer to each URL; a URL without one fails.
    answers: BTreeMap<&'static str, &'static str>,
    /// The URLs asked, in their order.
    urls: RefCell<Vec<String>>,
    /// What is stored, by key.
    stored: RefCell<BTreeMap<String, String>>,
    /// The keys the store refuses.
    refused_keys: Vec<String>,
}

impl Memory {
    fn recorded() -> Self {
        Self {
            answers: BTreeMap::from([(Source::Slf.url(), SLF), (Source::Lauegi.url(), LAUEGI)]),
            ..Self::default()
        }
    }

    fn ratings(&self, source: Source) -> Ratings {
        let stored = self.stored.borrow();
        let text = stored.get(&source.key()).expect("should be stored");
        Ratings::read(text).expect("should read the stored ratings")
    }
}

impl Services for Memory {
    type Error = String;

    async fn fetch(&self, url: String) -> Result<String, String> {
        let answer = self.answers.get(url.as_str()).copied();
        self.urls.borrow_mut().push(url);
        answer
            .map(str::to_owned)
            .ok_or_else(|| "HTTP status server error (503 Service Unavailable)".to_owned())
    }

    async fn store(&self, key: String, body: String) -> Result<(), String> {
        if self.refused_keys.contains(&key) {
            return Err("R2 refused the write".to_owned());
        }
        self.stored.borrow_mut().insert(key, body);
        Ok(())
    }

    async fn load(&self, _key: String) -> Result<Option<String>, String> {
        Err("an avalanche pass reads nothing back".to_owned())
    }

    async fn pause(&self, _duration: Duration) {}

    fn now(&self) -> Timestamp {
        NOON
    }
}

/// Runs `future` to its end on this thread: the services of a test never wait.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = core::pin::pin!(future);
    let mut context = core::task::Context::from_waker(core::task::Waker::noop());
    loop {
        if let core::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}

#[test]
fn a_pass_asks_each_source_once_and_stores_its_ratings() {
    let services = Memory::recorded();

    let report = block_on(pass::run(&services, &Source::ALL));

    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.requests, 2);
    assert_eq!(report.stored, 2);
    assert_eq!(report.regions, 6);
    assert_eq!(
        *services.urls.borrow(),
        [Source::Slf.url(), Source::Lauegi.url()]
    );
    assert_eq!(
        services.stored.borrow().keys().collect::<Vec<_>>(),
        ["avalanche/lauegi.json", "avalanche/slf.json"]
    );
}

#[test]
fn the_ratings_of_the_slf_hold_the_level_and_the_validity_of_each_region() {
    let services = Memory::recorded();

    block_on(pass::run(&services, &[Source::Slf]));

    let ratings = services.ratings(Source::Slf);
    assert_eq!(ratings.fetched_at, NOON);
    let levels: Vec<(&str, Option<Level>)> = ratings
        .regions
        .iter()
        .map(|(region, rating)| (region.as_str(), rating.level))
        .collect();
    assert_eq!(
        levels,
        [
            ("CH-3221", Some(Level::Low)),
            ("CH-4115", Some(Level::Moderate)),
            ("CH-5221", Some(Level::Considerable)),
        ]
    );
    assert_eq!(
        ratings.regions["CH-5221"],
        RegionRating {
            level: Some(Level::Considerable),
            published: MORNING,
            valid_from: MORNING,
            valid_until: AFTERNOON,
        }
    );
}

#[test]
fn the_ratings_of_lauegi_cover_the_three_regions_of_its_bulletin() {
    let services = Memory::recorded();

    block_on(pass::run(&services, &[Source::Lauegi]));

    let ratings = services.ratings(Source::Lauegi);
    let expected = RegionRating {
        level: Some(Level::Considerable),
        published: EVENING_BEFORE,
        valid_from: EVENING_BEFORE,
        valid_until: AFTERNOON,
    };
    assert_eq!(
        ratings.regions,
        BTreeMap::from([
            ("ES-CT-L-01".to_owned(), expected),
            ("ES-CT-L-02".to_owned(), expected),
            ("ES-CT-L-03".to_owned(), expected),
        ])
    );
}

#[test]
fn a_page_shows_a_stored_rating_only_while_its_bulletin_is_valid() {
    let services = Memory::recorded();
    block_on(pass::run(&services, &[Source::Slf]));
    let ratings = services.ratings(Source::Slf);

    let at_noon = ratings.reading("CH-5221", NOON).map(|rating| rating.level);
    let at_the_end = ratings.reading("CH-5221", AFTERNOON);
    let left_out = ratings.reading("CH-9311", NOON).map(|rating| rating.level);

    assert_eq!(at_noon, Some(Some(Level::Considerable)));
    assert_eq!(at_the_end, None);
    assert_eq!(
        left_out,
        Some(None),
        "a region left out should be not rated"
    );
}

#[test]
fn a_source_that_fails_keeps_the_ratings_before_and_the_others_are_stored() {
    let mut services = Memory::recorded();
    services.answers.remove(Source::Slf.url());
    services.stored.borrow_mut().insert(
        Source::Slf.key(),
        "the ratings of the pass before".to_owned(),
    );

    let report = block_on(pass::run(&services, &Source::ALL));

    assert_eq!(report.stored, 1);
    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Fetch {
            source_id: "slf",
            ..
        }]
    ));
    assert_eq!(
        services.stored.borrow()[&Source::Slf.key()],
        "the ratings of the pass before"
    );
    assert_eq!(services.ratings(Source::Lauegi).regions.len(), 3);
}

#[test]
fn an_answer_that_is_not_a_bulletin_is_not_stored() {
    let mut services = Memory::recorded();
    services
        .answers
        .insert(Source::Lauegi.url(), "<html>maintenance</html>");

    let report = block_on(pass::run(&services, &Source::ALL));

    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Answer {
            source_id: "lauegi",
            ..
        }]
    ));
    assert!(!services.stored.borrow().contains_key(&Source::Lauegi.key()));
}

#[test]
fn a_refused_write_is_reported() {
    let services = Memory {
        refused_keys: vec![Source::Slf.key()],
        ..Memory::recorded()
    };

    let report = block_on(pass::run(&services, &Source::ALL));

    assert_eq!(report.stored, 1);
    assert!(matches!(
        report.failures.as_slice(),
        [PassError::Store {
            source_id: "slf",
            ..
        }]
    ));
}
