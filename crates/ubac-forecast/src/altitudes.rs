// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The altitudes a station is asked its forecast for: both ends of its pistes when the station
//! holds them, its reference altitude otherwise.
use serde::{Deserialize, Serialize};
use ubac_core::stations::Station;

/// Smallest difference of altitude between the bottom and the top of the pistes, in metres, for
/// which a station is asked a forecast at both: the difference must be greater. Under it the
/// station is asked once, at its reference altitude, and its page shows that single forecast.
///
/// Each location is a call or more of the free tier of Open-Meteo, which counts the calls a
/// day (issue #118, see [`CALLS_PER_MINUTE`](crate::pass::CALLS_PER_MINUTE)). Of the 569
/// stations of 2026-12-21 (France, Andorra, Spain and Switzerland), 298 hold ends more than
/// 400 m apart and are asked at both, and 114 hold ends 200 to 400 m apart: three passes a day
/// cost 2 157 calls, where they would cost 2 397 over 200 m (about 2 804 and 3 116 at the
/// 1.3 calls a location of the query before issue #120). Two ends that close differ little: the
/// standard atmosphere cools by 6.5 K a geopotential kilometre up to 11 km (U.S. Standard
/// Atmosphere, 1976, NASA-TM-X-74335, table 4, "−6.5" K/km′ from 0 to 11 km′;
/// ntrs.nasa.gov/citations/19770009539, read on 2026-12-22), about 2.6 °C over 400 m and
/// 1.3 °C over 200 m, and the page already shows once a measure that reads the same at both
/// ends. On 2026-12-17 the eleven embedded domain files span 624 m (La Pierre Saint-Martin) to
/// 1 102 m (Gourette), so each of them stays above it.
pub const MIN_ALTITUDE_SPAN_M: u32 = 400;

/// Which altitude of a station a forecast is for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// The reference altitude of the station, the `alt` of `stations.json`.
    Reference,
    /// The lowest point of the pistes, the `bottom_m` of the station.
    Bottom,
    /// The highest point of the pistes, the `top_m` of the station.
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

impl Altitudes {
    /// The altitudes of a station whose reference altitude is `reference` and whose pistes go
    /// from `bottom` to `top`. Both ends of the pistes when both are known and they are more
    /// than [`MIN_ALTITUDE_SPAN_M`] apart; the reference altitude otherwise, as for a station
    /// without a domain.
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

    /// The altitudes of `station`, from the bottom and the top of its pistes it holds, which
    /// `make stations` writes from the same computation as its domain file (issue #101): no
    /// domain file is read, so a forecast pass never waits for the place they are kept in.
    #[must_use]
    pub fn for_station(station: &Station) -> Self {
        Self::new(station.alt, station.bottom_m, station.top_m)
    }

    /// The locations of the request, in its order: the bottom before the top.
    #[must_use]
    pub fn levels(self) -> Vec<(Level, u32)> {
        match self {
            Self::Reference(altitude) => vec![(Level::Reference, altitude)],
            Self::BottomAndTop { bottom, top } => vec![(Level::Bottom, bottom), (Level::Top, top)],
        }
    }

    /// The level the bulletins read, and its altitude: the top of the pistes when the station
    /// is asked at both ends, its only level otherwise (issue #114). The new snow of the week
    /// and the strong wind mark of the station page also come from the top.
    #[must_use]
    pub const fn bulletin(self) -> (Level, u32) {
        match self {
            Self::Reference(altitude) => (Level::Reference, altitude),
            Self::BottomAndTop { top, .. } => (Level::Top, top),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Altitudes, Level, MIN_ALTITUDE_SPAN_M};
    use ubac_core::stations::{lire_stations, station_par_slug};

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
        assert_eq!(MIN_ALTITUDE_SPAN_M, 400);
        assert_eq!(Altitudes::new(1800, Some(1353), Some(2455)), GOURETTE_ENDS);
        assert_eq!(
            Altitudes::new(1800, Some(1500), Some(1901)),
            Altitudes::BottomAndTop {
                bottom: 1500,
                top: 1901
            },
            "401 m, one metre above the threshold"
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
            (None, None, "a station without the ends of its pistes"),
            (Some(1353), None, "no top"),
            (None, Some(2455), "no bottom"),
            (Some(1500), Some(1900), "400 m, exactly the threshold"),
            (Some(1500), Some(1700), "200 m, the threshold until #118"),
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

    // Issue #114: the bulletins read the top of a station asked at both ends, one of the
    // levels of its request.
    #[test]
    fn bulletins_read_the_top_or_the_only_level() {
        assert_eq!(GOURETTE_ENDS.bulletin(), (Level::Top, 2455));
        assert_eq!(REFERENCE.bulletin(), (Level::Reference, 1800));
        for altitudes in [GOURETTE_ENDS, REFERENCE] {
            assert!(altitudes.levels().contains(&altitudes.bulletin()));
        }
    }

    // Issue #101: the altitudes are those the station holds, the figures of its domain file;
    // a station that lacks one end is asked at its reference altitude.
    #[test]
    fn altitudes_of_a_station_are_the_ends_of_the_pistes_it_holds() {
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let bare = lire_stations(
            r#"[{"slug": "bare", "nom": "Bare", "pays": "FR", "lat": 42.9, "lon": 0.0, "alt": 1800, "top_m": 2455}]"#,
        )
        .expect("should read the station");

        assert_eq!(Altitudes::for_station(gourette), GOURETTE_ENDS);
        assert_eq!(Altitudes::for_station(&bare[0]), REFERENCE, "no bottom");
    }

    // Issue #118: Valdesquí holds pistes from 1 870 m to 2 261 m in the catalogue of
    // 2026-12-21, 391 m apart: it is asked once, at its reference altitude.
    #[test]
    fn station_whose_ends_are_close_is_asked_at_its_reference_altitude() {
        let valdesqui = station_par_slug("valdesqui").expect("should be a known station");

        assert_eq!(
            (valdesqui.bottom_m, valdesqui.top_m, valdesqui.alt),
            (Some(1870), Some(2261), 2065)
        );
        assert_eq!(
            Altitudes::for_station(valdesqui),
            Altitudes::Reference(2065)
        );
    }
}
