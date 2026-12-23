// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The networks that measure the snow on the ground, their sensors and what a sensor measures.
//! What each network gives, and under which licence, is in `docs/reference/snow-measurement-sources.md`.
use core::fmt;
use serde::{Deserialize, Serialize};
use ubac_core::status::Timestamp;

/// Milliseconds in an hour.
const HOUR_MS: u64 = 60 * 60 * 1000;

/// A network of sensors whose measures the site shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Network {
    /// The nivo-meteorological network of Météo-France: the observation sites of the ski areas
    /// of France, partners of Météo-France, read once or twice a day.
    MeteoFrance,
    /// The IMIS network of the WSL Institute for Snow and Avalanche Research SLF: automatic
    /// stations of the Swiss Alps, every 30 minutes.
    Slf,
    /// The sensors of ARPA Lombardia, the environmental agency of Lombardy: every 10 minutes,
    /// published every 6 hours. Those near the border reach Swiss stations.
    ArpaLombardia,
}

impl Network {
    /// Every network, in the order a pass asks them and the stored measures list them.
    pub const ALL: [Self; 3] = [Self::MeteoFrance, Self::Slf, Self::ArpaLombardia];

    /// The code of the network in a [`SensorId`] and in the stored measures.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::MeteoFrance => "meteo-france",
            Self::Slf => "slf",
            Self::ArpaLombardia => "arpa-lombardia",
        }
    }

    /// The age after which a measure of the network is not shown, in milliseconds.
    ///
    /// Météo-France writes its file once a day, at about 06:30 UTC, with the observations up to
    /// the day before, which a post reads mostly between 07:00 and 09:00 UTC. In the file of
    /// 2026, at the passes of the week to 22 December, the last measure of a post was a median
    /// 27 hours old at 11:00 UTC, 33 hours at 17:00 and 43 hours at 03:00, and 77 % of the posts
    /// had one younger than 48 hours: three days keep the measure of the day before at every
    /// hour, and of the day before that when a post missed a day.
    ///
    /// SLF measures every 30 minutes and answers the last 24 hours: a measure of the last day is
    /// one of the passes of the day, three a day and at most ten hours apart. ARPA Lombardia
    /// measures every 10 minutes and publishes "every 6 hours": its last measure is a few hours
    /// old at a pass, and one day holds it as for SLF.
    #[must_use]
    pub const fn max_age_ms(self) -> u64 {
        match self {
            Self::MeteoFrance => 72 * HOUR_MS,
            Self::Slf | Self::ArpaLombardia => 24 * HOUR_MS,
        }
    }

    /// The name the credit of a measure gives: "Météo-France", "la source à indiquer"
    /// (Licence Ouverte 2.0), "WSL Institute for Snow and Avalanche Research SLF", the
    /// "data source" SLF asks for, and "ARPA - Regione Lombardia", the attribution of the
    /// dataset of ARPA Lombardia, whose CC0 asks for none.
    #[must_use]
    pub const fn source_name(self) -> &'static str {
        match self {
            Self::MeteoFrance => "Météo-France",
            Self::Slf => "WSL Institute for Snow and Avalanche Research SLF",
            Self::ArpaLombardia => "ARPA - Regione Lombardia",
        }
    }

    /// The address the credit of a measure links to: the dataset of Météo-France, www.slf.ch,
    /// the link SLF asks for "in the case of digital products", and the dataset of ARPA
    /// Lombardia.
    #[must_use]
    pub const fn source_url(self) -> &'static str {
        match self {
            Self::MeteoFrance => {
                "https://www.data.gouv.fr/datasets/archive-reseau-nivo-meteorologique"
            }
            Self::Slf => "https://www.slf.ch/",
            Self::ArpaLombardia => {
                "https://www.dati.lombardia.it/Ambiente/Dati-sensori-meteo/647i-nhxk"
            }
        }
    }
}

impl fmt::Display for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// A sensor named by its network and its code in it, written `meteo-france:07393` or
/// `slf:DAV2`: the key of a sensor in `data/snow-sensors.json` and in the stored measures.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(transparent)]
pub struct SensorId(String);

impl SensorId {
    /// The sensor `code` of `network`.
    #[must_use]
    pub fn new(network: Network, code: &str) -> Self {
        Self(format!("{}:{code}", network.code()))
    }

    /// The text of the identifier, `meteo-france:07393`.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SensorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A sensor of a network, as its network lists it: a post of Météo-France or an IMIS station
/// of SLF.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sensor {
    /// The network of the sensor.
    pub network: Network,
    /// Its code in the network: the five digits of a post of Météo-France (`07393`), the code
    /// of an IMIS station (`DAV2`).
    pub code: String,
    /// Its name, as the network writes it.
    pub name: String,
    /// Latitude, in degrees.
    pub lat: f64,
    /// Longitude, in degrees.
    pub lon: f64,
    /// Altitude, in metres.
    pub alt: u32,
}

impl Sensor {
    /// The identifier of the sensor.
    #[must_use]
    pub fn id(&self) -> SensorId {
        SensorId::new(self.network, &self.code)
    }
}

/// A depth of snow measured by a sensor of the network whose answer it was read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Measure {
    /// The code of the sensor in its network ([`Sensor::code`]).
    pub code: String,
    /// The measure.
    pub reading: Reading,
}

/// What a sensor measured, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reading {
    /// Depth of the snow on the ground, in centimetres, rounded.
    pub depth_cm: u32,
    /// Time of the measure, as the network gives it.
    pub measured_at: Timestamp,
}

impl Reading {
    /// Whether the reading is too old to show at `now` for a sensor of `network`
    /// ([`Network::max_age_ms`]). A reading after `now` is not too old.
    #[must_use]
    pub const fn is_older_than_max_age(self, network: Network, now: Timestamp) -> bool {
        now.0.saturating_sub(self.measured_at.0) > network.max_age_ms()
    }
}

/// `value` rounded half up to a whole number, `None` for one that is negative or no number: a
/// depth of snow in centimetres or an altitude in metres. A sensor reads a few centimetres below
/// zero on bare ground, which is no depth.
#[must_use]
pub(crate) fn rounded(value: f64) -> Option<u32> {
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    let rounded = (value + 0.5).floor();
    // A depth of snow is a few metres, an altitude a few thousand: one above the range of u32
    // is neither.
    (rounded <= f64::from(u32::MAX)).then(|| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a finite number between 0 and u32::MAX, already rounded"
        )]
        let whole = rounded as u32;
        whole
    })
}

#[cfg(test)]
mod tests {
    use super::{Network, Reading, Sensor, SensorId, rounded};
    use ubac_core::status::Timestamp;

    #[test]
    fn sensor_is_named_by_its_network_and_its_code() {
        let sensor = Sensor {
            network: Network::MeteoFrance,
            code: "07393".to_owned(),
            name: "LE TOUR BALME".to_owned(),
            lat: 46.020_833,
            lon: 6.970_833,
            alt: 2196,
        };

        assert_eq!(sensor.id().as_str(), "meteo-france:07393");
        assert_eq!(SensorId::new(Network::Slf, "DAV2").to_string(), "slf:DAV2");
        assert_eq!(
            serde_json::to_string(&sensor.id()).expect("should write an identifier"),
            "\"meteo-france:07393\""
        );
    }

    #[test]
    fn reading_is_shown_up_to_the_age_of_its_network() {
        let hour = 3_600_000;
        let measured_at = Timestamp(100 * hour);
        let reading = Reading {
            depth_cm: 52,
            measured_at,
        };
        let at = |hours: u64| Timestamp(measured_at.0 + hours * hour);

        assert!(!reading.is_older_than_max_age(Network::MeteoFrance, at(72)));
        assert!(reading.is_older_than_max_age(Network::MeteoFrance, Timestamp(at(72).0 + 1)));
        assert!(!reading.is_older_than_max_age(Network::Slf, at(24)));
        assert!(reading.is_older_than_max_age(Network::Slf, at(25)));
        assert!(!reading.is_older_than_max_age(Network::ArpaLombardia, at(24)));
        assert!(reading.is_older_than_max_age(Network::ArpaLombardia, at(25)));
        assert!(
            !reading.is_older_than_max_age(Network::Slf, Timestamp(0)),
            "a reading after the clock is not too old"
        );
    }

    #[test]
    fn value_is_rounded_half_up_and_never_negative() {
        assert_eq!(rounded(65.13), Some(65));
        assert_eq!(rounded(0.5), Some(1));
        assert_eq!(rounded(0.0), Some(0));
        assert_eq!(rounded(-0.0), Some(0));
        assert_eq!(rounded(-1.2), None, "bare ground");
        assert_eq!(rounded(f64::NAN), None);
        assert_eq!(rounded(f64::INFINITY), None);
        assert_eq!(rounded(1e12), None);
    }
}
