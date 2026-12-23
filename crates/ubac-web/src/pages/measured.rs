// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The snow measured near a station (issue #123), as its page shows it beside the modelled one:
//! the depth of the nearest sensor of the station with a measure young enough, its name, its
//! altitude, its distance, the time of the measure and its source.
//!
//! The sensors of a station are those `data/snow-sensors.json` gives it, computed from the
//! catalogue at build time (`ubac_measures::links`); the measures are the ones the last measure
//! pass stored in the bucket of the forecasts. A station without a sensor, or whose sensors
//! have no measure young enough, has its page as before.
use crate::forecast::ForecastFiles;
use crate::format::{date_time, grouped, tenths};
use crate::i18n::{Lang, fill, messages};
use crate::upstream::journal;
use ubac_core::status::Timestamp;
use ubac_measures::links::{SENSOR_LINKS, SensorLinks};
use ubac_measures::stored::{KEY, StoredDepths};
use ubac_measures::{Network, Reading, Sensor};

/// The snow measured near a station, written in the language of its page by `web/measure.html`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MeasuredSnow {
    /// The depth, such as `55 cm`.
    pub(super) depth: String,
    /// The sensor: its name, its altitude and its distance to the station.
    pub(super) sensor: String,
    /// The time of the measure, in UTC.
    pub(super) when: String,
    /// The name of the source, written as the credit it asks for.
    pub(super) source: &'static str,
    /// The address the source asks its credit to link to.
    pub(super) source_url: &'static str,
    /// What the sensor measures: natural snow near the ski area, not the one of the pistes.
    pub(super) note: &'static str,
}

/// The time it is: `Date.now()` in the Worker, the clock of the machine natively.
pub(super) fn now() -> Timestamp {
    #[cfg(target_arch = "wasm32")]
    {
        Timestamp(worker::Date::now().as_millis())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
    }
}

/// The measures the last pass stored: `None` when none is, or when they cannot be read, which
/// is logged. One read of the bucket for each station page that is written.
pub(super) async fn page_measures(files: &ForecastFiles) -> Option<StoredDepths> {
    let text = files
        .read(KEY)
        .await
        .inspect_err(|error| journal(&format!("measured snow: {error}")))
        .ok()
        .flatten()?;
    let stored = StoredDepths::from_json(&text);
    if stored.is_none() {
        journal(&format!(
            "measured snow: {KEY} is not the format of the site"
        ));
    }
    stored
}

/// The snow measured near the station `slug` at `now`, written in `lang`: the nearest of its
/// sensors in `links` whose measure in `stored` is not too old for its network.
pub(super) fn measured_snow(
    lang: Lang,
    slug: &str,
    links: &SensorLinks,
    stored: &StoredDepths,
    now: Timestamp,
) -> Option<MeasuredSnow> {
    links.of_station(slug).iter().find_map(|link| {
        let sensor = links.sensor(&link.sensor)?;
        let reading = stored.reading(sensor)?;
        if reading.is_older_than_max_age(sensor.network, now) {
            return None;
        }
        written(lang, sensor, reading, link.distance_m)
    })
}

/// The snow measured near the station `slug`, as [`measured_snow`] finds it among the sensors of
/// the catalogue.
pub(super) fn station_measured_snow(
    lang: Lang,
    slug: &str,
    stored: &StoredDepths,
    now: Timestamp,
) -> Option<MeasuredSnow> {
    measured_snow(lang, slug, &SENSOR_LINKS, stored, now)
}

/// `reading` of `sensor`, `distance_m` from the station, written in `lang`.
fn written(lang: Lang, sensor: &Sensor, reading: Reading, distance_m: u32) -> Option<MeasuredSnow> {
    let t = messages(lang);
    let date = date_time(lang, reading.measured_at, 0)?;
    // Kilometres with one decimal: 859 m is `0,9 km`.
    let distance = format!("{} km", tenths(lang, distance_m.saturating_add(50) / 100));
    let altitude = format!("{} m", grouped(lang, i64::from(sensor.alt)));
    Some(MeasuredSnow {
        depth: format!("{} cm", grouped(lang, i64::from(reading.depth_cm))),
        sensor: fill(
            t.measured_where,
            &[
                ("name", sensor.name.as_str()),
                ("altitude", altitude.as_str()),
                ("distance", distance.as_str()),
            ],
        ),
        when: fill(t.measured_when, &[("date", date.as_str())]),
        source: sensor.network.source_name(),
        source_url: sensor.network.source_url(),
        note: match sensor.network {
            Network::MeteoFrance => t.measured_post_note,
            Network::Slf => t.measured_flat_field_note,
            Network::ArpaLombardia => t.measured_field_sensor_note,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::{MeasuredSnow, measured_snow};
    use crate::i18n::{Lang, messages};
    use std::collections::BTreeMap;
    use ubac_core::status::Timestamp;
    use ubac_measures::links::{Link, SensorLinks};
    use ubac_measures::stored::{NetworkDepths, StoredDepths, VERSION};
    use ubac_measures::{Network, Reading, Sensor, SensorId};

    const HOUR: u64 = 3_600_000;

    /// 2026-12-22T09:40:00Z.
    const MEASURED_AT: Timestamp = Timestamp(1_797_932_400_000);

    /// Luz Ardiden, linked to its post and to the one of Cauterets, and a Swiss station linked
    /// to Davos Stilli.
    fn links() -> SensorLinks {
        let sensor = |network, code: &str, name: &str, alt| Sensor {
            network,
            code: code.to_owned(),
            name: name.to_owned(),
            lat: 0.0,
            lon: 0.0,
            alt,
        };
        let link = |network, code: &str, distance_m| Link {
            sensor: SensorId::new(network, code),
            distance_m,
        };
        let mut links = SensorLinks::compute(
            vec![
                sensor(Network::MeteoFrance, "07953", "Luz Ardiden", 1800),
                sensor(Network::MeteoFrance, "07952", "CAUTERETS_LYS", 1920),
                sensor(Network::Slf, "SLF2", "Davos Stilli (SLF)", 1563),
                sensor(
                    Network::ArpaLombardia,
                    "32384",
                    "Veddasca Monte Cadrigna",
                    1302,
                ),
            ],
            &[],
        );
        links.stations = BTreeMap::from([
            (
                "luz-ardiden".to_owned(),
                vec![
                    link(Network::MeteoFrance, "07953", 671),
                    link(Network::MeteoFrance, "07952", 7797),
                ],
            ),
            ("davos".to_owned(), vec![link(Network::Slf, "SLF2", 2400)]),
            (
                "alpe-di-neggia".to_owned(),
                vec![link(Network::ArpaLombardia, "32384", 7258)],
            ),
        ]);
        links
    }

    fn stored(readings: &[(Network, &str, u32, Timestamp)]) -> StoredDepths {
        let mut networks: BTreeMap<Network, NetworkDepths> = BTreeMap::new();
        for (network, code, depth_cm, measured_at) in readings {
            networks
                .entry(*network)
                .or_insert_with(|| NetworkDepths {
                    fetched_at: *measured_at,
                    readings: BTreeMap::new(),
                })
                .readings
                .insert(
                    (*code).to_owned(),
                    Reading {
                        depth_cm: *depth_cm,
                        measured_at: *measured_at,
                    },
                );
        }
        StoredDepths {
            version: VERSION,
            networks,
        }
    }

    #[test]
    fn nearest_sensor_with_a_measure_is_shown_with_its_source_and_time() {
        let stored = stored(&[
            (Network::MeteoFrance, "07953", 55, MEASURED_AT),
            (Network::MeteoFrance, "07952", 80, MEASURED_AT),
        ]);
        let now = Timestamp(MEASURED_AT.0 + 30 * HOUR);

        let measured = measured_snow(Lang::Fr, "luz-ardiden", &links(), &stored, now);

        assert_eq!(
            measured,
            Some(MeasuredSnow {
                depth: "55 cm".to_owned(),
                sensor: "Luz Ardiden, 1\u{202f}800 m, à 0,7 km de la station.".to_owned(),
                when: "Mesure du 22 décembre à 9 h 40 (UTC).".to_owned(),
                source: "Météo-France",
                source_url: "https://www.data.gouv.fr/datasets/archive-reseau-nivo-meteorologique",
                note: messages(Lang::Fr).measured_post_note,
            })
        );
    }

    #[test]
    fn measure_too_old_gives_way_to_the_next_sensor_then_to_none() {
        let links = links();
        let old = Timestamp(MEASURED_AT.0 - 48 * HOUR);
        let stored = stored(&[
            (Network::MeteoFrance, "07953", 55, old),
            (Network::MeteoFrance, "07952", 80, MEASURED_AT),
        ]);
        let at = |hours: u64| Timestamp(MEASURED_AT.0 + hours * HOUR);

        let next = measured_snow(Lang::En, "luz-ardiden", &links, &stored, at(30));
        let none = measured_snow(Lang::En, "luz-ardiden", &links, &stored, at(73));

        assert_eq!(
            next.map(|measured| (measured.depth, measured.sensor)),
            Some((
                "80 cm".to_owned(),
                "CAUTERETS_LYS, 1,920 m, 7.8 km from the resort.".to_owned()
            ))
        );
        assert_eq!(none, None, "no measure of the last three days");
    }

    #[test]
    fn station_without_a_sensor_or_a_measure_shows_none() {
        let links = links();
        let stored = stored(&[(Network::MeteoFrance, "07953", 55, MEASURED_AT)]);

        assert_eq!(
            measured_snow(Lang::Fr, "gourette", &links, &stored, MEASURED_AT),
            None
        );
        assert_eq!(
            measured_snow(Lang::Fr, "davos", &links, &stored, MEASURED_AT),
            None
        );
        assert_eq!(
            measured_snow(
                Lang::Fr,
                "luz-ardiden",
                &links,
                &StoredDepths::default(),
                MEASURED_AT
            ),
            None
        );
    }

    #[test]
    fn swiss_measure_is_credited_with_a_link_and_aged_by_its_network() {
        let links = links();
        let stored = stored(&[(Network::Slf, "SLF2", 43, MEASURED_AT)]);

        let fresh = measured_snow(
            Lang::Es,
            "davos",
            &links,
            &stored,
            Timestamp(MEASURED_AT.0 + 24 * HOUR),
        )
        .expect("should be young enough");
        let stale = measured_snow(
            Lang::Es,
            "davos",
            &links,
            &stored,
            Timestamp(MEASURED_AT.0 + 25 * HOUR),
        );

        assert_eq!(fresh.depth, "43 cm");
        assert_eq!(
            fresh.sensor,
            "Davos Stilli (SLF), 1563 m, a 2,4 km de la estación."
        );
        assert_eq!(fresh.when, "Medición del 22 de diciembre, 9:40 (UTC).");
        assert_eq!(
            fresh.source,
            "WSL Institute for Snow and Avalanche Research SLF"
        );
        assert_eq!(fresh.source_url, "https://www.slf.ch/");
        assert_eq!(fresh.note, messages(Lang::Es).measured_flat_field_note);
        assert_eq!(stale, None, "SLF measures every half hour");
    }

    #[test]
    fn lombard_measure_names_its_agency_and_does_not_claim_flat_ground() {
        let stored = stored(&[(Network::ArpaLombardia, "32384", 17, MEASURED_AT)]);
        let now = Timestamp(MEASURED_AT.0 + 2 * HOUR);

        let measured = measured_snow(Lang::En, "alpe-di-neggia", &links(), &stored, now)
            .expect("should be young enough");

        assert_eq!(measured.depth, "17 cm");
        assert_eq!(
            measured.sensor,
            "Veddasca Monte Cadrigna, 1,302 m, 7.3 km from the resort."
        );
        assert_eq!(measured.source, "ARPA - Regione Lombardia");
        assert_eq!(
            measured.source_url,
            "https://www.dati.lombardia.it/Ambiente/Dati-sensori-meteo/647i-nhxk"
        );
        assert_eq!(measured.note, messages(Lang::En).measured_field_sensor_note);
        assert_eq!(
            measured_snow(
                Lang::En,
                "alpe-di-neggia",
                &links(),
                &stored,
                Timestamp(MEASURED_AT.0 + 25 * HOUR),
            ),
            None,
            "a measure of ARPA Lombardia is shown for a day"
        );
    }
}
