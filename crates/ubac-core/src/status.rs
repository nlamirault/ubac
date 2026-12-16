// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Which lifts and pistes of a station are open: the report of one reading, and the trait a
//! provider adapter implements.
//!
//! Resorts publish the state of their lifts and pistes through a few operators' feeds, each with
//! its own format. An adapter turns the bytes of one answer of a feed into a [`StatusReport`]. It
//! does not fetch and reads no clock: the caller does both and passes the answer and the time in,
//! so that an adapter builds for wasm32 and is tested from fixture files.
use serde::{Deserialize, Serialize};

/// A point in time, in milliseconds since the Unix epoch, UTC: what `Date.now()` gives in a
/// Worker and `SystemTime::now().duration_since(UNIX_EPOCH)` gives natively. A plain number, so
/// the type needs no date library and is the same on every target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Timestamp(pub u64);

/// What a status is about: a lift or a piste.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WayKind {
    /// A lift.
    Lift,
    /// A piste.
    Piste,
}

/// State of a lift or of a piste at the time of the reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WayState {
    /// The provider says it is open.
    Open,
    /// The provider says it is closed.
    Closed,
    /// The provider gives no state, or one the adapter does not understand. An adapter answers
    /// this rather than guess: a state it cannot read is never `Closed`.
    Unknown,
}

/// A lift or a piste, and its state.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WayStatus {
    /// Whether it is a lift or a piste.
    pub kind: WayKind,
    /// Its name, as the provider writes it.
    pub name: String,
    /// Its state.
    pub state: WayState,
}

/// The provider of a report, to credit wherever the report is shown.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    /// Name of the provider, as the credit writes it.
    pub name: String,
    /// Address the credit links to.
    pub url: String,
}

/// The lifts and the pistes of one station, as one answer of a provider gives them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StatusReport {
    /// The provider to credit.
    pub source: Source,
    /// Time of the reading: the time the provider gives for its states when its answer has one,
    /// otherwise the time the caller fetched the answer.
    pub read_at: Timestamp,
    /// The lifts and the pistes, in the order of the answer.
    pub ways: Vec<WayStatus>,
}

/// Why an adapter could not turn an answer into a report.
#[derive(Debug, PartialEq, Eq)]
pub enum StatusError {
    /// The answer is not in the format the adapter reads. The text says what was expected.
    Malformed(String),
    /// The answer is well formed and names no lift and no piste.
    Empty,
}

impl core::fmt::Display for StatusError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Malformed(reason) => {
                write!(f, "the answer of the provider is malformed: {reason}")
            }
            Self::Empty => write!(f, "the answer of the provider names no lift and no piste"),
        }
    }
}

impl core::error::Error for StatusError {}

/// An adapter of one provider: from the bytes of an answer of its feed to a [`StatusReport`].
///
/// An implementation is pure. It does not fetch the answer, and it reads no clock: `fetched_at`
/// is the time the caller received `answer`, which the report keeps as its
/// [`read_at`](StatusReport::read_at) unless the answer carries its own time. A state the adapter
/// does not understand becomes [`WayState::Unknown`], not an error; an answer it cannot read at
/// all is a [`StatusError`].
pub trait StatusAdapter {
    /// Reads the report of a station from `answer`, the body of one answer of the provider.
    ///
    /// # Errors
    ///
    /// [`StatusError::Malformed`] when `answer` is not in the format of the provider, and
    /// [`StatusError::Empty`] when it names no lift and no piste.
    fn parse(&self, answer: &[u8], fetched_at: Timestamp) -> Result<StatusReport, StatusError>;
}

#[cfg(test)]
mod tests {
    use super::{
        Source, StatusAdapter, StatusError, StatusReport, Timestamp, WayKind, WayState, WayStatus,
    };

    /// A stand-in for a provider, whose answer is lines of `kind;name;state`. It is no real feed:
    /// it shows that the trait can be implemented without I/O and used behind `dyn`.
    struct Lines;

    impl StatusAdapter for Lines {
        fn parse(&self, answer: &[u8], fetched_at: Timestamp) -> Result<StatusReport, StatusError> {
            let text = core::str::from_utf8(answer)
                .map_err(|error| StatusError::Malformed(error.to_string()))?;
            let ways = text
                .lines()
                .map(|line| {
                    let mut fields = line.split(';');
                    let (Some(kind), Some(name), Some(state), None) =
                        (fields.next(), fields.next(), fields.next(), fields.next())
                    else {
                        return Err(StatusError::Malformed(format!(
                            "expected kind;name;state, read {line:?}"
                        )));
                    };
                    let kind = match kind {
                        "lift" => WayKind::Lift,
                        "piste" => WayKind::Piste,
                        other => {
                            return Err(StatusError::Malformed(format!("unknown kind {other:?}")));
                        }
                    };
                    let state = match state {
                        "open" => WayState::Open,
                        "closed" => WayState::Closed,
                        _ => WayState::Unknown,
                    };
                    Ok(WayStatus {
                        kind,
                        name: name.to_owned(),
                        state,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if ways.is_empty() {
                return Err(StatusError::Empty);
            }
            Ok(StatusReport {
                source: Source {
                    name: "Lines".to_owned(),
                    url: "https://lines.example".to_owned(),
                },
                read_at: fetched_at,
                ways,
            })
        }
    }

    fn way(kind: WayKind, name: &str, state: WayState) -> WayStatus {
        WayStatus {
            kind,
            name: name.to_owned(),
            state,
        }
    }

    #[test]
    fn adapter_turns_the_bytes_of_an_answer_into_a_report() {
        let adapter: &dyn StatusAdapter = &Lines;

        let report = adapter
            .parse(
                b"lift;Bezou;open\npiste;Les Marmottes;closed",
                Timestamp(1_797_436_800_000),
            )
            .expect("should read the answer");

        assert_eq!(report.source.name, "Lines");
        assert_eq!(report.read_at, Timestamp(1_797_436_800_000));
        assert_eq!(
            report.ways,
            [
                way(WayKind::Lift, "Bezou", WayState::Open),
                way(WayKind::Piste, "Les Marmottes", WayState::Closed),
            ]
        );
    }

    #[test]
    fn state_the_adapter_does_not_understand_is_unknown_and_never_closed() {
        let report = Lines
            .parse(b"lift;Bezou;en attente\npiste;Cotch;", Timestamp(0))
            .expect("should read the answer");

        assert_eq!(
            report.ways,
            [
                way(WayKind::Lift, "Bezou", WayState::Unknown),
                way(WayKind::Piste, "Cotch", WayState::Unknown),
            ]
        );
    }

    #[test]
    fn answer_the_adapter_cannot_read_is_a_typed_error() {
        assert_eq!(Lines.parse(b"", Timestamp(0)), Err(StatusError::Empty));
        assert_eq!(
            Lines.parse(b"lift;Bezou", Timestamp(0)),
            Err(StatusError::Malformed(
                "expected kind;name;state, read \"lift;Bezou\"".to_owned()
            ))
        );
        assert!(matches!(
            Lines.parse(&[0xff, 0xfe], Timestamp(0)),
            Err(StatusError::Malformed(_))
        ));
    }

    #[test]
    fn errors_say_what_went_wrong() {
        assert_eq!(
            StatusError::Malformed("expected a JSON object".to_owned()).to_string(),
            "the answer of the provider is malformed: expected a JSON object"
        );
        assert_eq!(
            StatusError::Empty.to_string(),
            "the answer of the provider names no lift and no piste"
        );
    }

    #[test]
    fn report_is_written_as_json_and_read_back() {
        let report = StatusReport {
            source: Source {
                name: "Lines".to_owned(),
                url: "https://lines.example".to_owned(),
            },
            read_at: Timestamp(1_797_436_800_000),
            ways: vec![
                way(WayKind::Lift, "Bezou", WayState::Open),
                way(WayKind::Piste, "Cotch", WayState::Unknown),
            ],
        };

        let json = serde_json::to_string(&report).expect("should write the report");

        assert_eq!(
            json,
            r#"{"source":{"name":"Lines","url":"https://lines.example"},"read_at":1797436800000,"ways":[{"kind":"lift","name":"Bezou","state":"open"},{"kind":"piste","name":"Cotch","state":"unknown"}]}"#
        );
        assert_eq!(
            serde_json::from_str::<StatusReport>(&json).expect("should read the report"),
            report
        );
    }

    #[test]
    fn report_with_an_unknown_state_or_member_is_refused() {
        for json in [
            r#"{"source":{"name":"a","url":"b"},"read_at":0,"ways":[{"kind":"lift","name":"x","state":"ouvert"}]}"#,
            r#"{"source":{"name":"a","url":"b"},"read_at":0,"ways":[],"station":"gourette"}"#,
            r#"{"source":{"name":"a","url":"b"},"read_at":-1,"ways":[]}"#,
        ] {
            assert!(
                serde_json::from_str::<StatusReport>(json).is_err(),
                "{json}"
            );
        }
    }

    #[test]
    fn timestamps_are_ordered_by_time() {
        assert!(Timestamp(1_797_436_800_000) < Timestamp(1_797_436_800_001));
    }
}
