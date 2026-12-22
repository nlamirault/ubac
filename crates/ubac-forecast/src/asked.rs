// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Which stations a pass asks Open-Meteo (issue #116): every station once a day, and the
//! larger ones at the other passes. A small resort, a lift or two, costs as many calls as a
//! large one, and the free tier of Open-Meteo counts the calls a day.
use ubac_core::stations::Station;

/// Kilometres of pistes under which a station is a small resort, asked by the first pass of
/// the day only: its pistes, the lifts left out, add up to less. The figure of issue #116,
/// computed on 2026-12-21 from the figures each station holds: 212 of the 569 stations of
/// France, Andorra, Spain and Switzerland are under it, and three passes a day then cost about
/// 3 116 calls instead of 3 826; about 2 804 instead of 3 381 since issue #118 asks fewer
/// stations at both ends of their pistes; 2 157 instead of 2 601 since issue #120 asks 10
/// variables, a call a location. A first value, to adjust with use.
pub const SMALL_RESORT_KM: f64 = 5.0;

/// Whether `station` is a small resort: its pistes, the lifts left out, add up to less than
/// [`SMALL_RESORT_KM`]. A station without the figures of its domain, or whose domain has no
/// piste, is not: what it is is not known, and it is asked at every pass.
#[must_use]
pub fn is_small_resort(station: &Station) -> bool {
    station
        .domain_figures()
        .and_then(|figures| figures.piste_km())
        .is_some_and(|km| km < SMALL_RESORT_KM)
}

/// The stations a pass asks. The others keep what the pass before stored: their forecast, and
/// their days in the bulletins, matched by date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Every station: the first pass of the day, and `make forecasts`.
    Every,
    /// Every station but the small resorts ([`is_small_resort`]): the other passes of the day.
    LargerResorts,
}

impl Asked {
    /// Whether a pass that asks these stations asks `station`.
    #[must_use]
    pub fn includes(self, station: &Station) -> bool {
        match self {
            Self::Every => true,
            Self::LargerResorts => !is_small_resort(station),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, SMALL_RESORT_KM, is_small_resort};
    use ubac_core::stations::{Station, lire_stations, station_par_slug};

    /// A made-up station whose domain holds `km`, a JSON object of kilometres by category.
    fn with_km(km: &str) -> Station {
        let text = format!(
            r#"[{{"slug": "s", "nom": "S", "pays": "FR", "lat": 42.9, "lon": 0.0, "alt": 1800,
                "km": {km}}}]"#
        );
        lire_stations(&text)
            .expect("should read the station")
            .remove(0)
    }

    #[test]
    fn small_resort_counts_its_pistes_without_its_lifts() {
        assert!((SMALL_RESORT_KM - 5.0).abs() < f64::EPSILON);
        assert!(is_small_resort(&with_km(
            r#"{"easy": 2.5, "intermediate": 2.499}"#
        )));
        assert!(
            !is_small_resort(&with_km(r#"{"easy": 2.5, "intermediate": 2.5}"#)),
            "exactly the threshold"
        );
        assert!(
            is_small_resort(&with_km(r#"{"easy": 3.0, "remontee": 12.0}"#)),
            "the lifts are left out"
        );
        let gourette = station_par_slug("gourette").expect("should be a known station");
        assert!(!is_small_resort(gourette));
    }

    #[test]
    fn station_without_pistes_is_asked_at_every_pass() {
        for (station, why) in [
            (with_km("{}"), "no figure"),
            (with_km(r#"{"remontee": 1.2}"#), "lifts alone"),
        ] {
            assert!(!is_small_resort(&station), "{why}");
            assert!(Asked::LargerResorts.includes(&station), "{why}");
        }
    }

    #[test]
    fn larger_resorts_leave_the_small_ones_out() {
        let small = with_km(r#"{"easy": 1.0}"#);
        let large = with_km(r#"{"easy": 30.0}"#);

        assert!(Asked::Every.includes(&small) && Asked::Every.includes(&large));
        assert!(!Asked::LargerResorts.includes(&small));
        assert!(Asked::LargerResorts.includes(&large));
    }
}
