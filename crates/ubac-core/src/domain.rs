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
    /// The pistes and the lifts of the domain.
    pub ways: Vec<DomainWay>,
}

#[cfg(test)]
mod tests {
    use super::{InvalidSkimapId, SkiDomain, SkimapId};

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
}
