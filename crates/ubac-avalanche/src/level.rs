// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The levels of the European avalanche danger scale.
use serde::{Deserialize, Serialize};

/// A level of the European avalanche danger scale of EAWS, from 1 (low) to 5 (very high). The
/// order of the variants is the order of the scale: the highest of several levels is their
/// `max`.
///
/// A region its service does not rate has no level: it is never level 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// 1, low.
    Low,
    /// 2, moderate.
    Moderate,
    /// 3, considerable.
    Considerable,
    /// 4, high.
    High,
    /// 5, very high.
    VeryHigh,
}

impl Level {
    /// Every level, from 1 to 5.
    pub const ALL: [Self; 5] = [
        Self::Low,
        Self::Moderate,
        Self::Considerable,
        Self::High,
        Self::VeryHigh,
    ];

    /// The number of the level on the scale, from 1 to 5.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Low => 1,
            Self::Moderate => 2,
            Self::Considerable => 3,
            Self::High => 4,
            Self::VeryHigh => 5,
        }
    }

    /// The level a CAAML v6 `mainValue` names. `None` for `no_rating` and `no_snow`, which rate
    /// nothing, and for any other value: an unknown word is never read as a level.
    #[must_use]
    pub fn from_main_value(value: &str) -> Option<Self> {
        match value {
            "low" => Some(Self::Low),
            "moderate" => Some(Self::Moderate),
            "considerable" => Some(Self::Considerable),
            "high" => Some(Self::High),
            "very_high" => Some(Self::VeryHigh),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Level;

    #[test]
    fn levels_are_numbered_from_one_to_five_in_their_order() {
        let numbers: Vec<u8> = Level::ALL.iter().map(|level| level.number()).collect();

        assert_eq!(numbers, [1, 2, 3, 4, 5]);
        assert!(
            Level::ALL.windows(2).all(|pair| pair[0] < pair[1]),
            "the order of the variants should be the order of the scale"
        );
    }

    #[test]
    fn main_values_of_caaml_name_the_levels() {
        assert_eq!(Level::from_main_value("low"), Some(Level::Low));
        assert_eq!(Level::from_main_value("moderate"), Some(Level::Moderate));
        assert_eq!(
            Level::from_main_value("considerable"),
            Some(Level::Considerable)
        );
        assert_eq!(Level::from_main_value("high"), Some(Level::High));
        assert_eq!(Level::from_main_value("very_high"), Some(Level::VeryHigh));
    }

    #[test]
    fn values_that_rate_nothing_are_no_level() {
        for value in ["no_rating", "no_snow", "", "Low", "5", "extreme"] {
            assert_eq!(Level::from_main_value(value), None, "{value:?}");
        }
    }

    #[test]
    fn a_level_is_stored_as_the_word_of_caaml() {
        let stored = serde_json::to_string(&Level::VeryHigh).expect("should write a level");

        assert_eq!(stored, "\"very_high\"");
        assert_eq!(
            serde_json::from_str::<Level>("\"considerable\"").expect("should read a level"),
            Level::Considerable
        );
    }
}
