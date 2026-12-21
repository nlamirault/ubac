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

/// A text that is not a time of the form [`DumpTime`] keeps.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidDumpTime(pub String);

impl core::fmt::Display for InvalidDumpTime {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "\"{}\" is not a UTC time written YYYY-MM-DDTHH:MM:SS, with or without a fraction, \
             and a Z",
            self.0
        )
    }
}

impl core::error::Error for InvalidDumpTime {}

/// When OpenSkiData finished building the dump a domain file was written from: the
/// `run.finishedAt` of the `metadata.json` of the dump, kept as it is written there, such as
/// `2026-12-16T23:43:57.227Z`. It is a time in UTC, and nothing else is accepted: the station
/// page prints its day, so a text of another shape must never reach it.
///
/// Only the shape and the range of each number are checked, not that the day exists in its
/// month: the page checks the calendar when it writes the day, and writes none it cannot read.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(try_from = "String", into = "String")]
pub struct DumpTime(String);

impl DumpTime {
    /// Length of `YYYY-MM-DD`, the day at the start of the time.
    const DAY_LENGTH: usize = 10;

    /// The whole time, as the dump writes it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The UTC day of the time, written `YYYY-MM-DD`.
    pub fn utc_day(&self) -> &str {
        &self.0[..Self::DAY_LENGTH]
    }

    /// Whether `text` is `YYYY-MM-DDTHH:MM:SS`, an optional fraction of a second, and `Z`.
    fn well_formed(text: &str) -> bool {
        let Some(time) = text.strip_suffix('Z') else {
            return false;
        };
        let (seconds, fraction) = match time.split_once('.') {
            Some((seconds, fraction)) => (seconds, Some(fraction)),
            None => (time, None),
        };
        let digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        if fraction.is_some_and(|fraction| !digits(fraction) || fraction.len() > 9) {
            return false;
        }
        // The pattern of the time: a digit for `0`, the separator itself otherwise.
        let pattern = b"0000-00-00T00:00:00";
        let shaped = seconds.len() == pattern.len()
            && seconds.bytes().zip(pattern).all(|(byte, expected)| {
                if *expected == b'0' {
                    byte.is_ascii_digit()
                } else {
                    byte == *expected
                }
            });
        if !shaped {
            return false;
        }
        // Every slice below holds two ASCII digits: the shape was checked above.
        let number = |start: usize| seconds[start..start + 2].parse::<u32>().unwrap_or(u32::MAX);
        (1..=12).contains(&number(5))
            && (1..=31).contains(&number(8))
            && number(11) < 24
            && number(14) < 60
            // 60 is a leap second.
            && number(17) <= 60
    }
}

impl TryFrom<String> for DumpTime {
    type Error = InvalidDumpTime;

    fn try_from(time: String) -> Result<Self, Self::Error> {
        if Self::well_formed(&time) {
            Ok(Self(time))
        } else {
            Err(InvalidDumpTime(time))
        }
    }
}

impl From<DumpTime> for String {
    fn from(time: DumpTime) -> Self {
        time.0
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
    /// When OpenSkiData finished building the dump the file was written from: the station page
    /// dates the domain with it. Left out of the file when the generator could not tell which
    /// build its dump was; a file written before the date existed has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dump_built_at: Option<DumpTime>,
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

    /// What a station page shows of the domain, without its ways: the figures `make stations`
    /// copies into the station of the catalogue (issue #101).
    pub fn figures(&self) -> DomainFigures {
        DomainFigures {
            km: self.km.clone(),
            bottom_m: self.bottom_m,
            top_m: self.top_m,
            lifts: self.lifts,
            dump_built_at: self.dump_built_at.clone(),
        }
    }
}

/// The figures of a ski domain that a station page shows and a forecast pass reads, without its
/// ways: the kilometres by category, the [`KeyFigures`] and the date of the dump.
///
/// A station carries them (`ubac_core::stations::Station`): `make stations` writes them into
/// each station of the catalogue from the same computation as its domain file, so the page and
/// the forecast never read the domain file, which only the map needs. Each member has the
/// meaning of the member of [`SkiDomain`] with the same name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DomainFigures {
    /// Kilometres of ways of each category that has at least one way, the lifts among them.
    pub km: BTreeMap<WayCategory, f64>,
    /// Altitude of the lowest point of the pistes, in metres.
    pub bottom_m: Option<i32>,
    /// Altitude of the highest point of the pistes, in metres.
    pub top_m: Option<i32>,
    /// Number of lifts in operation.
    pub lifts: Option<u32>,
    /// When OpenSkiData finished building the dump the figures were computed from.
    pub dump_built_at: Option<DumpTime>,
}

impl DomainFigures {
    /// Whether no figure is known: the station has no domain the generator could compute.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Kilometres of pistes, the lifts left out. `None` for a domain without a piste.
    pub fn piste_km(&self) -> Option<f64> {
        let mut pistes = self
            .km
            .iter()
            .filter(|(category, _)| **category != WayCategory::Lift)
            .map(|(_, km)| *km)
            .peekable();
        pistes.peek().is_some().then(|| pistes.sum())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DomainFigures, DumpTime, InvalidDumpTime, InvalidSkimapId, KeyFigures, SkiDomain, SkimapId,
        WayCategory,
    };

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

    // Issue #64. The time is the `run.finishedAt` read in the `metadata.json` of the dump on
    // 2026-12-17.
    #[test]
    fn dump_time_is_a_utc_time_and_gives_its_day() {
        for time in ["2026-12-16T23:43:57.227Z", "2026-12-16T23:43:57Z"] {
            let parsed = DumpTime::try_from(time.to_owned()).expect("should accept a UTC time");

            assert_eq!(parsed.as_str(), time);
            assert_eq!(parsed.utc_day(), "2026-12-16");
        }
        for time in [
            "",
            "2026-12-16",
            "2026-12-16T23:43:57",
            "2026-12-16T23:43:57+01:00",
            "2026-12-16 23:43:57Z",
            "2026-13-16T23:43:57Z",
            "2026-12-32T23:43:57Z",
            "2026-12-16T24:43:57Z",
            "2026-12-16T23:60:57Z",
            "2026-12-16T23:43:57.Z",
            "2026-12-16T23:43:57.2x7Z",
            "٢٠٢٦-12-16T23:43:57Z",
            "<b>2026-12-16T23:43:57Z",
        ] {
            assert_eq!(
                DumpTime::try_from(time.to_owned()),
                Err(InvalidDumpTime(time.to_owned())),
                "{time}"
            );
        }
    }

    // A file written before the date existed still parses and is written back without it; a
    // date is written between the key figures and the ways, and one that is no UTC time is
    // refused with the whole file.
    #[test]
    fn dump_time_is_optional_and_written_after_the_key_figures() {
        let old = r#"{"km":{},"lifts":12,"ways":[]}"#;
        let dated = r#"{"km":{},"lifts":12,"dump_built_at":"2026-12-16T23:43:57.227Z","ways":[]}"#;

        let without: SkiDomain = serde_json::from_str(old).expect("should parse an old file");
        let with: SkiDomain = serde_json::from_str(dated).expect("should parse a dated file");

        assert_eq!(without.dump_built_at, None);
        assert_eq!(
            serde_json::to_string(&without).expect("should serialize"),
            old
        );
        assert_eq!(
            with.dump_built_at.as_ref().map(DumpTime::utc_day),
            Some("2026-12-16")
        );
        assert_eq!(
            serde_json::to_string(&with).expect("should serialize"),
            dated
        );
        let error =
            serde_json::from_str::<SkiDomain>(r#"{"km":{},"dump_built_at":"yesterday","ways":[]}"#)
                .expect_err("should refuse the time");
        assert!(error.to_string().contains("is not a UTC time"), "{error}");
    }

    // Issue #101: the figures are the file without its ways, the skimap identifier left out.
    #[test]
    fn figures_of_a_domain_are_its_file_without_the_ways() {
        let text = r#"{"km":{"easy":1.25,"autre":0.5,"remontee":3.0},"skimap":"863","bottom_m":1353,"top_m":2455,"lifts":12,"dump_built_at":"2026-12-16T23:43:57.227Z","ways":[]}"#;
        let domain: SkiDomain = serde_json::from_str(text).expect("should parse");

        let figures = domain.figures();

        assert_eq!(
            figures.km.keys().copied().collect::<Vec<_>>(),
            [WayCategory::Easy, WayCategory::Other, WayCategory::Lift]
        );
        assert_eq!(
            (figures.bottom_m, figures.top_m, figures.lifts),
            (Some(1353), Some(2455), Some(12))
        );
        assert_eq!(
            figures.dump_built_at.as_ref().map(DumpTime::as_str),
            Some("2026-12-16T23:43:57.227Z")
        );
        assert_eq!(figures.piste_km(), Some(1.75), "the lifts are left out");
        assert!(!figures.is_empty());
    }

    // A domain of lifts alone has no length of pistes, and a station without a domain has no
    // figure at all.
    #[test]
    fn figures_without_a_piste_have_no_length_and_none_are_empty() {
        let lifts_only: SkiDomain =
            serde_json::from_str(r#"{"km":{"remontee":3},"ways":[]}"#).expect("should parse");

        assert_eq!(lifts_only.figures().piste_km(), None);
        assert!(!lifts_only.figures().is_empty());
        assert_eq!(DomainFigures::default().piste_km(), None);
        assert!(DomainFigures::default().is_empty());
    }
}
