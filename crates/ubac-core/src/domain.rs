// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The ski domain of a station: its pistes and lifts, as a file of `data/domains` holds them.
//!
//! The generator writes one file per station from the daily dump of OpenSkiData, and the site
//! sends the text of a file as the answer of /api/domain/{slug}. These types are that answer: the
//! generator writes them and the tests read them back. The files themselves are embedded by the
//! site (`domain.rs` of `ubac-web`), the only crate that serves them.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Kind of a way of a ski domain: a lift, or a piste by its difficulty. The names in the JSON are
/// the keys of `PISTES` in `station.js`, which holds the label of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
pub enum WayCategory {
    /// A piste for beginners.
    #[serde(rename = "novice")]
    Novice,
    /// An easy piste.
    #[serde(rename = "easy")]
    Easy,
    /// An intermediate piste.
    #[serde(rename = "intermediate")]
    Intermediate,
    /// An advanced piste.
    #[serde(rename = "advanced")]
    Advanced,
    /// A piste with another difficulty (`expert`, `freeride`…) or with none.
    #[serde(rename = "autre")]
    Other,
    /// A lift.
    #[serde(rename = "remontee")]
    Lift,
}

/// A piste or a lift of the answer of /api/domain/{slug}.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DomainWay {
    /// `null` for a way without a name: the page then shows the label of its category.
    pub name: Option<String>,
    /// Kind of the way.
    pub category: WayCategory,
    /// Points of the way, each `[longitude, latitude]`: the coordinates of a GeoJSON LineString.
    pub line: Vec<[f64; 2]>,
}

/// A text that is not the identifier of a ski area at Skimap.org.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidSkimapId(pub String);

impl core::fmt::Display for InvalidSkimapId {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "\"{}\" is not a Skimap.org identifier: one to nine digits",
            self.0
        )
    }
}

impl core::error::Error for InvalidSkimapId {}

/// Identifier of a ski area at Skimap.org, such as `863` for Gourette: the number that ends the
/// address of its page there. The station page puts it in a link, so it is digits and nothing
/// else, whatever the dump or a domain file says.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct SkimapId(String);

impl SkimapId {
    /// Longest identifier accepted. Those of the dump of 2026-12-16 have at most five digits.
    const MAX_DIGITS: usize = 9;

    /// The digits of the identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SkimapId {
    type Error = InvalidSkimapId;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        let digits = !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit());
        if digits && id.len() <= Self::MAX_DIGITS {
            Ok(Self(id))
        } else {
            Err(InvalidSkimapId(id))
        }
    }
}

impl From<SkimapId> for String {
    fn from(id: SkimapId) -> Self {
        id.0
    }
}

/// The key figures of a ski domain, which the header of the station page shows next to the
/// kilometres of pistes. Each one is `None` when the generator could not compute it: the page
/// then leaves it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyFigures {
    /// Altitude of the lowest point of the pistes, in metres.
    pub bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres.
    pub top_m: Option<i32>,
    /// Number of lifts in operation.
    pub lifts: Option<u32>,
}

/// Answer of /api/domain/{slug}: what the station page shows of a ski domain, and nothing else.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SkiDomain {
    /// Kilometres of ways of each category that has at least one way.
    pub km: BTreeMap<WayCategory, f64>,
    /// The ski area at Skimap.org, where the official piste maps of the resort are: the station
    /// page links to it. Left out of the file when OpenSkiData names none, or several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skimap: Option<SkimapId>,
    /// Altitude of the lowest point of the pistes, in metres: see [`KeyFigures`]. Left out of
    /// the file, like the two figures after it, when it is unknown; a file written before these
    /// figures existed has none of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_m: Option<i32>,
    /// Number of lifts in operation, a lift drawn as several ways counted once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifts: Option<u32>,
    /// The pistes and the lifts of the domain.
    pub ways: Vec<DomainWay>,
}

impl SkiDomain {
    /// The key figures the file holds.
    pub fn key_figures(&self) -> KeyFigures {
        KeyFigures {
            bottom_m: self.bottom_m,
            top_m: self.top_m,
            lifts: self.lifts,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidSkimapId, KeyFigures, SkiDomain, SkimapId};

    #[test]
    fn skimap_identifier_is_digits_only() {
        for id in ["1", "863", "19760", "123456789"] {
            let parsed = SkimapId::try_from(id.to_owned()).expect("should accept digits");

            assert_eq!(parsed.as_str(), id);
        }
        for id in [
            "",
            " 863",
            "863 ",
            "-863",
            "8.63",
            "863/..",
            "٨٦٣",
            "1234567890",
        ] {
            assert_eq!(
                SkimapId::try_from(id.to_owned()),
                Err(InvalidSkimapId(id.to_owned())),
                "{id}"
            );
        }
    }

    // A domain file is sent as it is: one changed by hand cannot bring another text than a
    // number to the link of the station page.
    #[test]
    fn domain_file_with_a_skimap_identifier_that_is_not_a_number_is_refused() {
        let error = serde_json::from_str::<SkiDomain>(
            r#"{"km":{},"skimap":"863\" onclick=\"x","ways":[]}"#,
        )
        .expect_err("should refuse the identifier");

        assert!(
            error.to_string().contains("is not a Skimap.org identifier"),
            "{error}"
        );
    }

    // Issue #62. A file written before the key figures existed still parses, and a figure that
    // is unknown is absent from the file: never a `null`, which a reader could take for a zero.
    #[test]
    fn key_figures_are_optional_and_left_out_of_the_file_when_unknown() {
        let old = r#"{"km":{},"ways":[]}"#;

        let domain: SkiDomain = serde_json::from_str(old).expect("should parse an old file");

        assert_eq!(domain.key_figures(), KeyFigures::default());
        assert_eq!(
            serde_json::to_string(&domain).expect("should serialize"),
            old
        );
    }

    #[test]
    fn key_figures_are_written_between_the_identifier_and_the_ways() {
        let text = r#"{"km":{},"skimap":"863","bottom_m":1353,"top_m":2455,"lifts":12,"ways":[]}"#;

        let domain: SkiDomain = serde_json::from_str(text).expect("should parse");

        assert_eq!(
            domain.key_figures(),
            KeyFigures {
                bottom_m: Some(1353),
                top_m: Some(2455),
                lifts: Some(12),
            }
        );
        assert_eq!(
            serde_json::to_string(&domain).expect("should serialize"),
            text
        );
    }
}
