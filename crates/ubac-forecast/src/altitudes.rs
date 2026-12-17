// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The altitudes a station is asked its forecast for: both ends of its pistes when its domain
//! file gives them, its reference altitude otherwise.
use serde::{Deserialize, Serialize};

/// Smallest difference of altitude between the bottom and the top of the pistes, in metres, for
/// which a station is asked a forecast at both: the difference must be greater. Under it the
/// two forecasts would say nearly the same thing twice, and the page keeps the single forecast at
/// the reference altitude. A first value, to adjust with use: on 2026-12-17 the eleven domain
/// files span 624 m (La Pierre Saint-Martin) to 1 102 m (Gourette), so every station is above it.
pub const MIN_ALTITUDE_SPAN_M: u32 = 200;

/// Which altitude of a station a forecast is for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The reference altitude of the station, the `alt` of `stations.json`.
    Reference,
    /// The lowest point of the pistes, the `bottom_m` of the domain file.
    Bottom,
    /// The highest point of the pistes, the `top_m` of the domain file.
    Top,
}

/// The altitudes a station page asks its forecast for, in metres.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Altitudes {
    /// One forecast, at the reference altitude of the station.
    Reference(u32),
    /// Two forecasts of the same point: the bottom and the top of the pistes.
    BottomAndTop {
        /// The lowest point of the pistes, in metres.
        bottom: u32,
        /// The highest point of the pistes, in metres.
        top: u32,
    },
}

/// What a domain file says of the two ends of the pistes. A file written before these figures
/// existed holds neither.
#[derive(Debug, Deserialize)]
struct PisteEnds {
    #[serde(default)]
    bottom_m: Option<i32>,
    #[serde(default)]
    top_m: Option<i32>,
}

impl Altitudes {
    /// The altitudes of a station whose reference altitude is `reference` and whose domain file
    /// gives `bottom` and `top`. Both ends of the pistes when the file holds the two and they are
    /// more than [`MIN_ALTITUDE_SPAN_M`] apart; the reference altitude otherwise, as for a
    /// station without a domain file.
    #[must_use]
    pub fn new(reference: u32, bottom: Option<i32>, top: Option<i32>) -> Self {
        let metres = |altitude: Option<i32>| altitude.and_then(|metres| u32::try_from(metres).ok());
        match (metres(bottom), metres(top)) {
            (Some(bottom), Some(top))
                if top
                    .checked_sub(bottom)
                    .is_some_and(|span| span > MIN_ALTITUDE_SPAN_M) =>
            {
                Self::BottomAndTop { bottom, top }
            }
            _ => Self::Reference(reference),
        }
    }

    /// The altitudes of a station whose reference altitude is `reference`, read from `text`,
    /// the text of its domain file: its `bottom_m` and its `top_m`, when it holds them. The
    /// ways of the file are skipped as they are read.
    ///
    /// # Errors
    ///
    /// When `text` is not the JSON of a domain file.
    pub fn from_domain_file(reference: u32, text: &str) -> serde_json::Result<Self> {
        let ends: PisteEnds = serde_json::from_str(text)?;
        Ok(Self::new(reference, ends.bottom_m, ends.top_m))
    }

    /// The locations of the request, in its order: the bottom before the top.
    #[must_use]
    pub fn levels(self) -> Vec<(Level, u32)> {
        match self {
            Self::Reference(altitude) => vec![(Level::Reference, altitude)],
            Self::BottomAndTop { bottom, top } => vec![(Level::Bottom, bottom), (Level::Top, top)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Altitudes, Level, MIN_ALTITUDE_SPAN_M};

    /// The bottom and the top of the pistes of Gourette in its domain file of the dump of
    /// 2026-12-16.
    const GOURETTE_ENDS: Altitudes = Altitudes::BottomAndTop {
        bottom: 1353,
        top: 2455,
    };

    /// The altitudes of a station asked at the reference altitude of Gourette.
    const REFERENCE: Altitudes = Altitudes::Reference(1800);

    #[test]
    fn altitudes_are_both_ends_of_the_pistes_above_the_threshold() {
        assert_eq!(MIN_ALTITUDE_SPAN_M, 200);
        assert_eq!(Altitudes::new(1800, Some(1353), Some(2455)), GOURETTE_ENDS);
        assert_eq!(
            Altitudes::new(1800, Some(1500), Some(1701)),
            Altitudes::BottomAndTop {
                bottom: 1500,
                top: 1701
            },
            "one metre above the threshold"
        );
        assert_eq!(
            GOURETTE_ENDS.levels(),
            [(Level::Bottom, 1353), (Level::Top, 2455)],
            "the order of the request"
        );
    }

    #[test]
    fn altitudes_fall_back_to_the_reference_altitude() {
        for (bottom, top, why) in [
            (None, None, "no domain file, or one without altitudes"),
            (Some(1353), None, "no top"),
            (None, Some(2455), "no bottom"),
            (Some(1500), Some(1700), "exactly the threshold"),
            (Some(1500), Some(1500), "a flat domain"),
            (Some(2455), Some(1353), "the ends the wrong way round"),
            (Some(-20), Some(900), "a bottom under the sea"),
        ] {
            assert_eq!(
                Altitudes::new(1800, bottom, top),
                Altitudes::Reference(1800),
                "{why}"
            );
        }
        assert_eq!(REFERENCE.levels(), [(Level::Reference, 1800)]);
    }

    #[test]
    fn altitudes_are_read_from_a_domain_file_without_its_ways() {
        let gourette = include_str!("../../../data/domains/gourette.json");
        let old = r#"{"km":{"easy":1.25},"ways":[]}"#;

        assert_eq!(
            Altitudes::from_domain_file(1800, gourette).expect("should read the file"),
            GOURETTE_ENDS
        );
        assert_eq!(
            Altitudes::from_domain_file(1800, old).expect("should read an old file"),
            REFERENCE,
            "a file written before the key figures"
        );
        assert!(Altitudes::from_domain_file(1800, "not JSON").is_err());
    }
}
