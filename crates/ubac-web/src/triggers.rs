// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The Cron Triggers of the Worker, `triggers.crons` in `wrangler.jsonc`, and the stations the
//! forecast pass of each one asks (issue #116). The module is compiled for WebAssembly, where
//! the `scheduled` handler reads it, and for the tests, which check it against `wrangler.jsonc`.
use ubac_forecast::Asked;

/// The first pass of the day, at 03:00 UTC: every station, the small resorts too. The first
/// one, so that the days of a small resort start on the same date as those of the other
/// stations until the evening: asked at 17:00, it would lack the last day of the week every
/// morning.
pub(crate) const EVERY_STATION: &str = "0 3 * * *";

/// The two other passes of the day, at 11:00 and 17:00 UTC: every station but the small
/// resorts, which keep their forecast of the first pass.
pub(crate) const LARGER_RESORTS: &str = "0 11,17 * * *";

/// The stations the pass of the Cron Trigger `cron` asks, `None` for an expression the Worker
/// does not know. The `scheduled` handler gets the expression as it is written in
/// `wrangler.jsonc`: "The value of `controller.cron` is the exact cron expression string from
/// your configuration. It must match character-for-character, including spacing"
/// (developers.cloudflare.com/workers/runtime-apis/handlers/scheduled/, read on 2026-12-22).
pub(crate) fn asked_by(cron: &str) -> Option<Asked> {
    match cron {
        EVERY_STATION => Some(Asked::Every),
        LARGER_RESORTS => Some(Asked::LargerResorts),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{EVERY_STATION, LARGER_RESORTS, asked_by};
    use serde_json::Value;
    use ubac_forecast::Asked;

    /// `wrangler.jsonc`, at the root of the repository.
    const WRANGLER: &str = include_str!("../../../wrangler.jsonc");

    /// The expressions of `triggers.crons` in `wrangler.jsonc`. The file is JSON with comments,
    /// each on a line of its own: without them it is read as JSON.
    fn wrangler_crons() -> Vec<String> {
        let json: String = WRANGLER
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let wrangler: Value = serde_json::from_str(&json)
            .expect("should read wrangler.jsonc once its comment lines are left out");
        serde_json::from_value(wrangler["triggers"]["crons"].clone())
            .expect("should hold triggers.crons, a list of expressions")
    }

    // Issue #116: an expression of `wrangler.jsonc` the Worker does not know would ask every
    // station, at a cost of calls the free tier of Open-Meteo does not give.
    #[test]
    fn worker_knows_every_cron_trigger_of_wrangler() {
        let crons = wrangler_crons();

        assert_eq!(crons, [EVERY_STATION, LARGER_RESORTS]);
        for cron in &crons {
            assert!(
                asked_by(cron).is_some(),
                "{cron} is not known to the Worker"
            );
        }
        assert!(
            crons
                .iter()
                .any(|cron| asked_by(cron) == Some(Asked::Every)),
            "a pass of the day asks the small resorts"
        );
    }

    #[test]
    fn unknown_expression_is_not_a_pass_of_the_worker() {
        assert_eq!(asked_by(EVERY_STATION), Some(Asked::Every));
        assert_eq!(asked_by(LARGER_RESORTS), Some(Asked::LargerResorts));
        assert_eq!(asked_by("0 3,11,17 * * *"), None, "the expression before");
        assert_eq!(
            asked_by("0  3 * * *"),
            None,
            "matched character for character"
        );
        assert_eq!(asked_by(""), None);
    }
}
