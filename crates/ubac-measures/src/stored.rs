// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The measures a pass stores: one JSON object, [`KEY`], in the R2 bucket of the forecasts,
//! beside `bulletins.json`, and in `.cache/forecasts` on a developer machine. It holds the
//! latest measure of each sensor linked to a station, by network: a network whose request
//! failed keeps its measures of the pass before, as a station keeps its forecast.
use crate::sensor::{Network, Reading, Sensor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ubac_core::status::Timestamp;

/// The key of the measures in the bucket of the forecasts.
pub const KEY: &str = "snow-depths.json";

/// The version of the format: an object of another version is read as no measure.
pub const VERSION: u32 = 1;

/// The measures of the last pass.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StoredDepths {
    /// [`VERSION`].
    pub version: u32,
    /// The measures of each network that has answered a pass.
    pub networks: BTreeMap<Network, NetworkDepths>,
}

/// The measures of a network, as the last pass it answered gave them.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkDepths {
    /// When the pass received the answer.
    pub fetched_at: Timestamp,
    /// The latest measure of each sensor linked to a station, by its code in the network.
    pub readings: BTreeMap<String, Reading>,
}

impl StoredDepths {
    /// The measures of `json`, `None` for a text that is not the JSON of this [`VERSION`].
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str::<Self>(json)
            .ok()
            .filter(|stored| stored.version == VERSION)
    }

    /// The latest measure of `sensor`, as stored: [`Reading::is_older_than_max_age`] tells
    /// whether it may still be shown.
    #[must_use]
    pub fn reading(&self, sensor: &Sensor) -> Option<Reading> {
        self.networks
            .get(&sensor.network)
            .and_then(|depths| depths.readings.get(&sensor.code))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::{NetworkDepths, StoredDepths, VERSION};
    use crate::sensor::{Network, Reading, Sensor};
    use std::collections::BTreeMap;
    use ubac_core::status::Timestamp;

    fn stored() -> StoredDepths {
        let reading = Reading {
            depth_cm: 43,
            measured_at: Timestamp(1_798_034_400_000),
        };
        StoredDepths {
            version: VERSION,
            networks: BTreeMap::from([(
                Network::Slf,
                NetworkDepths {
                    fetched_at: Timestamp(1_798_035_000_000),
                    readings: BTreeMap::from([("SLF2".to_owned(), reading)]),
                },
            )]),
        }
    }

    #[test]
    fn measures_are_written_by_network_and_read_back() {
        let json = serde_json::to_string(&stored()).expect("should write the measures");

        assert_eq!(
            json,
            "{\"version\":1,\"networks\":{\"slf\":{\"fetched_at\":1798035000000,\
             \"readings\":{\"SLF2\":{\"depth_cm\":43,\"measured_at\":1798034400000}}}}}"
        );
        assert_eq!(StoredDepths::from_json(&json), Some(stored()));
    }

    #[test]
    fn measures_of_another_version_or_format_are_no_measure() {
        assert_eq!(
            StoredDepths::from_json("{\"version\":2,\"networks\":{}}"),
            None
        );
        assert_eq!(StoredDepths::from_json("[]"), None);
        assert_eq!(StoredDepths::from_json(""), None);
    }

    #[test]
    fn reading_of_a_sensor_is_the_one_of_its_network() {
        let davos = |network| Sensor {
            network,
            code: "SLF2".to_owned(),
            name: "Davos Stilli (SLF)".to_owned(),
            lat: 46.81,
            lon: 9.85,
            alt: 1563,
        };

        assert_eq!(
            stored()
                .reading(&davos(Network::Slf))
                .map(|reading| reading.depth_cm),
            Some(43)
        );
        assert_eq!(stored().reading(&davos(Network::MeteoFrance)), None);
    }
}
