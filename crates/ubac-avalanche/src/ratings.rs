// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stored format: the ratings of one source, which the pass writes and the site reads.
use crate::caaml::{self, CaamlError};
use crate::level::Level;
use crate::source::Source;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ubac_core::status::Timestamp;

/// Version of the stored ratings. It changes with their shape: stored ratings of another
/// version are not read, and the pages show no level until the next pass.
pub const RATINGS_VERSION: u32 = 1;

/// The rating of one EAWS micro-region in a bulletin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct RegionRating {
    /// The highest level of the region over the day, its altitudes and its parts of the day;
    /// `None` when its service does not rate it (`no_rating`, `no_snow`).
    pub level: Option<Level>,
    /// When the bulletin was published.
    pub published: Timestamp,
    /// When the bulletin starts to be valid.
    pub valid_from: Timestamp,
    /// When the bulletin stops being valid: from then on the rating is never shown.
    pub valid_until: Timestamp,
}

impl RegionRating {
    /// Whether the rating is valid at `now`.
    #[must_use]
    pub fn is_valid_at(&self, now: Timestamp) -> bool {
        self.valid_from <= now && now < self.valid_until
    }
}

/// The ratings of one source, as the last pass that reached it read them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Ratings {
    /// [`RATINGS_VERSION`] when they were written.
    pub version: u32,
    /// When the answer of the source was received.
    pub fetched_at: Timestamp,
    /// The rating of each micro-region of the answer, by its id.
    pub regions: BTreeMap<String, RegionRating>,
}

impl Ratings {
    /// The ratings of `answer`, a CAAML v6 JSON answer of `source` received at `fetched_at`.
    ///
    /// # Errors
    ///
    /// [`CaamlError`] when the answer is not CAAML v6 JSON, or holds a time that is not one.
    pub fn from_answer(
        source: Source,
        answer: &str,
        fetched_at: Timestamp,
    ) -> Result<Self, CaamlError> {
        Ok(Self {
            version: RATINGS_VERSION,
            fetched_at,
            regions: caaml::read_ratings(answer, source.region_prefix())?,
        })
    }

    /// The ratings read from `text`, what a pass stored under [`Source::key`]. `None` when the
    /// text is not such ratings or is of another [`RATINGS_VERSION`].
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let stored: Self = serde_json::from_str(text).ok()?;
        (stored.version == RATINGS_VERSION).then_some(stored)
    }

    /// The JSON text the pass stores.
    ///
    /// # Errors
    ///
    /// The error of `serde_json`, which a map of strings and numbers does not meet.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// What the page of a station in `region` shows at `now`: the rating of the region when it
    /// is valid; when the bulletin leaves the region out, "not rated", while another region of
    /// the same answer is valid; `None` otherwise, and the page shows no level.
    #[must_use]
    pub fn reading(&self, region: &str, now: Timestamp) -> Option<RegionRating> {
        if let Some(rating) = self.regions.get(region) {
            return rating.is_valid_at(now).then_some(*rating);
        }
        let valid = self
            .regions
            .values()
            .filter(|rating| rating.is_valid_at(now));
        valid
            .max_by_key(|rating| (rating.valid_until, rating.published))
            .map(|rating| RegionRating {
                level: None,
                ..*rating
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{RATINGS_VERSION, Ratings, RegionRating};
    use crate::level::Level;
    use std::collections::BTreeMap;
    use ubac_core::status::Timestamp;

    /// 2026-12-23T07:00:00Z, 12:00:00Z and 16:00:00Z.
    const MORNING: Timestamp = Timestamp(1_798_009_200_000);
    const NOON: Timestamp = Timestamp(1_798_027_200_000);
    const AFTERNOON: Timestamp = Timestamp(1_798_041_600_000);

    fn rating(level: Option<Level>) -> RegionRating {
        RegionRating {
            level,
            published: MORNING,
            valid_from: MORNING,
            valid_until: AFTERNOON,
        }
    }

    fn ratings(regions: &[(&str, RegionRating)]) -> Ratings {
        Ratings {
            version: RATINGS_VERSION,
            fetched_at: MORNING,
            regions: regions
                .iter()
                .map(|(id, rating)| ((*id).to_owned(), *rating))
                .collect(),
        }
    }

    #[test]
    fn a_rating_is_shown_while_it_is_valid() {
        let stored = ratings(&[("CH-5221", rating(Some(Level::Considerable)))]);

        assert_eq!(
            stored.reading("CH-5221", NOON),
            Some(rating(Some(Level::Considerable)))
        );
        assert_eq!(
            stored.reading("CH-5221", MORNING),
            Some(rating(Some(Level::Considerable)))
        );
    }

    #[test]
    fn a_rating_past_its_validity_is_never_shown() {
        let stored = ratings(&[("CH-5221", rating(Some(Level::Considerable)))]);

        assert_eq!(stored.reading("CH-5221", AFTERNOON), None);
        assert_eq!(stored.reading("CH-5221", Timestamp(u64::MAX)), None);
    }

    #[test]
    fn a_rating_not_yet_valid_is_not_shown() {
        let stored = ratings(&[("CH-5221", rating(Some(Level::Low)))]);

        assert_eq!(stored.reading("CH-5221", Timestamp(MORNING.0 - 1)), None);
    }

    #[test]
    fn a_region_the_bulletin_leaves_out_is_not_rated_while_the_bulletin_is_valid() {
        let stored = ratings(&[("CH-5221", rating(Some(Level::Moderate)))]);

        assert_eq!(stored.reading("CH-9311", NOON), Some(rating(None)));
        assert_eq!(stored.reading("CH-9311", AFTERNOON), None);
    }

    #[test]
    fn ratings_without_any_region_show_nothing() {
        let stored = ratings(&[]);

        assert_eq!(stored.reading("CH-5221", NOON), None);
    }

    #[test]
    fn stored_ratings_are_read_back() {
        let stored = ratings(&[
            ("CH-5221", rating(Some(Level::High))),
            ("CH-3221", rating(None)),
        ]);

        let text = stored.to_json().expect("should write the ratings");

        assert_eq!(Ratings::read(&text), Some(stored));
    }

    #[test]
    fn ratings_of_another_version_or_shape_are_not_read() {
        let other = Ratings {
            version: RATINGS_VERSION + 1,
            fetched_at: MORNING,
            regions: BTreeMap::new(),
        };
        let text = other.to_json().expect("should write the ratings");

        assert_eq!(Ratings::read(&text), None);
        assert_eq!(Ratings::read("{}"), None);
        assert_eq!(Ratings::read("not json"), None);
    }
}
