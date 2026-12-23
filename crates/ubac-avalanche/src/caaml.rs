// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The reading of a CAAML v6 JSON answer: the level, the times and the regions of each
//! bulletin, and nothing of its words.
//!
//! A bulletin of CAAML v6 holds `publicationTime`, `validTime` (`startTime`, `endTime`), the
//! EAWS micro-regions it covers (`regions`, each with its `regionID`) and its `dangerRatings`,
//! one per altitude band or part of the day, each with its `mainValue`.
use crate::level::Level;
use crate::ratings::RegionRating;
use crate::time::{InvalidTime, parse_time};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

/// Why an answer could not be read.
#[derive(Debug, thiserror::Error)]
pub enum CaamlError {
    /// The answer is not CAAML v6 JSON.
    #[error("not a CAAML v6 JSON answer: {0}")]
    Json(#[from] serde_json::Error),
    /// A time of a bulletin is not one.
    #[error(transparent)]
    Time(#[from] InvalidTime),
}

/// A CAAML v6 JSON answer.
#[derive(Deserialize)]
struct Answer {
    bulletins: Vec<Bulletin>,
}

/// One bulletin of an answer, the fields the site reads.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bulletin {
    publication_time: String,
    valid_time: ValidTime,
    regions: Vec<Region>,
    #[serde(default)]
    danger_ratings: Vec<DangerRating>,
}

/// When a bulletin is valid.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ValidTime {
    start_time: String,
    end_time: String,
}

/// A micro-region a bulletin covers.
#[derive(Deserialize)]
struct Region {
    #[serde(rename = "regionID")]
    region_id: String,
}

/// One danger rating of a bulletin: for the whole day and every altitude, or for a part.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DangerRating {
    main_value: String,
}

/// The rating of each micro-region of `answer` whose id starts with `prefix`.
///
/// The level of a bulletin is the highest of its ratings, whatever the altitude band or the part
/// of the day: the page shows the highest level first. A bulletin with no level among its
/// ratings rates nothing, and its regions are not rated. When two bulletins of the answer cover
/// a region, the one valid from the later time is kept, and the higher level of the two when
/// they start together.
///
/// # Errors
///
/// [`CaamlError`] when `answer` is not CAAML v6 JSON or holds a time that is not one.
pub(crate) fn read_ratings(
    answer: &str,
    prefix: &str,
) -> Result<BTreeMap<String, RegionRating>, CaamlError> {
    let answer: Answer = serde_json::from_str(answer)?;
    let mut ratings = BTreeMap::new();
    for bulletin in answer.bulletins {
        let rating = RegionRating {
            level: bulletin
                .danger_ratings
                .iter()
                .filter_map(|rating| Level::from_main_value(&rating.main_value))
                .max(),
            published: parse_time(&bulletin.publication_time)?,
            valid_from: parse_time(&bulletin.valid_time.start_time)?,
            valid_until: parse_time(&bulletin.valid_time.end_time)?,
        };
        let own = bulletin
            .regions
            .into_iter()
            .filter(|region| region.region_id.starts_with(prefix));
        for region in own {
            match ratings.entry(region.region_id) {
                Entry::Vacant(entry) => {
                    entry.insert(rating);
                }
                Entry::Occupied(mut entry) => {
                    let kept: &RegionRating = entry.get();
                    if (rating.valid_from, rating.level) > (kept.valid_from, kept.level) {
                        entry.insert(rating);
                    }
                }
            }
        }
    }
    Ok(ratings)
}

#[cfg(test)]
mod tests {
    use super::{CaamlError, read_ratings};
    use crate::level::Level;
    use serde_json::{Value, json};
    use ubac_core::status::Timestamp;

    /// 2026-12-23T07:00:00Z and 16:00:00Z.
    const MORNING: Timestamp = Timestamp(1_798_009_200_000);
    const AFTERNOON: Timestamp = Timestamp(1_798_041_600_000);

    /// A synthetic bulletin, written for these tests: one region, the ratings given.
    fn bulletin(region: &str, start: &str, main_values: &[&str]) -> Value {
        json!({
            "publicationTime": "2026-12-23T07:00:00Z",
            "validTime": {"startTime": start, "endTime": "2026-12-23T16:00:00Z"},
            "regions": [{"regionID": region, "name": "a region"}],
            "dangerRatings": main_values
                .iter()
                .map(|value| json!({"mainValue": value, "validTimePeriod": "all_day"}))
                .collect::<Vec<_>>(),
        })
    }

    fn answer(bulletins: &[Value]) -> String {
        json!({ "bulletins": bulletins }).to_string()
    }

    #[test]
    fn a_split_bulletin_is_rated_at_its_highest_level() {
        let text = answer(&[bulletin(
            "CH-5221",
            "2026-12-23T07:00:00Z",
            &["moderate", "considerable", "low"],
        )]);

        let ratings = read_ratings(&text, "CH-").expect("should read the answer");

        let rating = ratings.get("CH-5221").expect("should rate the region");
        assert_eq!(rating.level, Some(Level::Considerable));
        assert_eq!(rating.valid_from, MORNING);
        assert_eq!(rating.valid_until, AFTERNOON);
        assert_eq!(rating.published, MORNING);
    }

    // Early season: a service publishes `no_rating` or `no_snow` for a region it does not rate
    // yet. A synthetic answer: no recorded one holds such a rating.
    #[test]
    fn a_region_without_a_level_is_not_rated_and_never_level_one() {
        let text = answer(&[
            bulletin("CH-1111", "2026-12-23T07:00:00Z", &["no_rating"]),
            bulletin("CH-1112", "2026-12-23T07:00:00Z", &["no_snow"]),
            bulletin("CH-1113", "2026-12-23T07:00:00Z", &[]),
            bulletin("CH-1114", "2026-12-23T07:00:00Z", &["no_snow", "low"]),
        ]);

        let ratings = read_ratings(&text, "CH-").expect("should read the answer");

        let levels: Vec<Option<Level>> = ratings.values().map(|rating| rating.level).collect();
        assert_eq!(levels, [None, None, None, Some(Level::Low)]);
    }

    #[test]
    fn regions_of_another_service_are_not_kept() {
        let text = answer(&[
            bulletin("ES-CT-L-01", "2026-12-23T07:00:00Z", &["high"]),
            bulletin("ES-CT-RF", "2026-12-23T07:00:00Z", &["low"]),
        ]);

        let ratings = read_ratings(&text, "ES-CT-L-").expect("should read the answer");

        assert_eq!(ratings.keys().collect::<Vec<_>>(), ["ES-CT-L-01"]);
    }

    #[test]
    fn of_two_bulletins_for_a_region_the_later_one_is_kept() {
        let text = answer(&[
            bulletin("CH-5221", "2026-12-23T07:00:00Z", &["considerable"]),
            bulletin("CH-5221", "2026-12-23T08:00:00Z", &["moderate"]),
            bulletin("CH-4115", "2026-12-23T07:00:00Z", &["low"]),
            bulletin("CH-4115", "2026-12-23T07:00:00Z", &["moderate"]),
        ]);

        let ratings = read_ratings(&text, "CH-").expect("should read the answer");

        assert_eq!(ratings["CH-5221"].level, Some(Level::Moderate));
        assert_eq!(ratings["CH-4115"].level, Some(Level::Moderate));
    }

    #[test]
    fn an_answer_that_is_not_caaml_is_refused() {
        for text in ["", "[]", "{}", r#"{"bulletins": [{"regions": []}]}"#] {
            assert!(
                matches!(read_ratings(text, "CH-"), Err(CaamlError::Json(_))),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_bulletin_with_a_wrong_time_refuses_the_answer() {
        let text = answer(&[bulletin("CH-5221", "23.12.2026 08:00", &["low"])]);

        assert!(matches!(
            read_ratings(&text, "CH-"),
            Err(CaamlError::Time(_))
        ));
    }

    #[test]
    fn an_answer_without_bulletins_rates_nothing() {
        let ratings = read_ratings(&answer(&[]), "CH-").expect("should read the answer");

        assert!(ratings.is_empty());
    }
}
