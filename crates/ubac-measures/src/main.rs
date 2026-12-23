// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The measures of the snow from a developer machine.
//!
//! - `ubac-measures sensors` (`make snow-sensors`) downloads the list of the posts of
//!   Météo-France, the one of the IMIS stations of SLF and the one of the snow sensors of ARPA
//!   Lombardia, links each station of the catalogue to its sensors and writes
//!   `data/snow-sensors.json`, which the crate embeds.
//! - `ubac-measures links` links the stations again to the sensors the file already lists,
//!   without the network: after a change of the catalogue.
//! - `ubac-measures` (`make snow-depths`) runs one measure pass, the one the Worker runs from its
//!   Cron Triggers, and writes `.cache/forecasts/snow-depths.json`, where the local server reads
//!   it. The work is in `src/pass.rs`.
use anyhow::{Context as _, Result, bail};
use core::time::Duration;
use std::path::{Path, PathBuf};
use ubac_core::USER_AGENT;
use ubac_core::stations::STATIONS;
use ubac_core::status::Timestamp;
use ubac_measures::links::{SENSOR_LINKS, SensorLinks};
use ubac_measures::{Sensor, Services, arpa_lombardia, meteo_france, pass, slf};

/// The generated file, from the root of the repository.
const SENSOR_LINKS_PATH: &str = "data/snow-sensors.json";

/// The services of a pass on a developer machine: the networks over HTTP, and a directory.
struct Local {
    client: reqwest::Client,
    /// Where the measures are written: a key of the pass is a path under it.
    directory: PathBuf,
}

impl Services for Local {
    type Error = anyhow::Error;

    async fn fetch(&self, url: String) -> Result<Vec<u8>> {
        let sent = self.client.get(url).send().await;
        let response = sent.and_then(reqwest::Response::error_for_status)?;
        Ok(response.bytes().await?.to_vec())
    }

    /// The file is written beside its place, then moved there: a server that reads it during
    /// the pass sees the whole file of this pass or of the one before, never a part of one.
    async fn store(&self, key: String, body: String) -> Result<()> {
        let path = self.directory.join(&key);
        let parent = path.parent().context("a key names a file")?;
        std::fs::create_dir_all(parent)
            .with_context(|| format!("should create {}", parent.display()))?;
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, body)
            .with_context(|| format!("should write {}", partial.display()))?;
        std::fs::rename(&partial, &path)
            .with_context(|| format!("should write {}", path.display()))?;
        Ok(())
    }

    async fn load(&self, key: String) -> Result<Option<String>> {
        let path = self.directory.join(&key);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("should read {}", path.display())),
        }
    }

    fn now(&self) -> Timestamp {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
    }
}

/// The root of the repository, two directories above the manifest of this crate.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Downloads the sensors of the three networks.
async fn sensors(local: &Local) -> Result<Vec<Sensor>> {
    let posts = local
        .fetch(meteo_france::POSTS_URL.to_owned())
        .await
        .context("should download the posts of Météo-France")?;
    let posts = String::from_utf8(posts).context("the posts of Météo-France are no text")?;
    let mut sensors = meteo_france::read_posts(&posts)?;
    let stations = local
        .fetch(slf::STATIONS_URL.to_owned())
        .await
        .context("should download the IMIS stations of SLF")?;
    sensors.extend(slf::read_stations(&stations)?);
    let lombardy = local
        .fetch(arpa_lombardia::SENSORS_URL.to_owned())
        .await
        .context("should download the snow sensors of ARPA Lombardia")?;
    sensors.extend(arpa_lombardia::read_sensors(&lombardy)?);
    Ok(sensors)
}

/// Links the stations of the catalogue to `sensors` and writes the generated file.
fn write_links(root: &Path, sensors: Vec<Sensor>) -> Result<()> {
    let links = SensorLinks::compute(sensors, &STATIONS);
    let path = root.join(SENSOR_LINKS_PATH);
    std::fs::write(&path, links.to_json()?)
        .with_context(|| format!("should write {}", path.display()))?;
    let linked: usize = links.stations.values().map(Vec::len).sum();
    println!(
        "{} sensors, {} stations linked to {linked} of them, written in {}",
        links.sensors.len(),
        links.stations.len(),
        path.display()
    );
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let root = repository();
    let local = Local {
        client: reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(60))
            .build()?,
        directory: root.join(".cache/forecasts"),
    };
    let command = std::env::args().nth(1);
    match command.as_deref() {
        Some("sensors") => return write_links(&root, sensors(&local).await?),
        Some("links") => return write_links(&root, SENSOR_LINKS.sensors.clone()),
        Some(other) => bail!("unknown command {other:?}: sensors, links, or none for a pass"),
        None => {}
    }
    let report = pass::run(&local, &SENSOR_LINKS).await;
    println!("{report}");
    println!("written in {}", local.directory.display());
    for failure in &report.failures {
        eprintln!("failed: {failure}");
    }
    anyhow::ensure!(
        report.is_complete(),
        "the pass is not complete: a network that did not answer keeps the measures of the pass \
         before"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Local;
    use ubac_measures::Services as _;

    #[tokio::test]
    async fn store_writes_a_key_as_a_path_that_load_reads_back() {
        let directory = tempfile::tempdir().expect("should create a directory");
        let local = Local {
            client: reqwest::Client::new(),
            directory: directory.path().to_path_buf(),
        };

        assert!(
            local
                .load("snow-depths.json".to_owned())
                .await
                .expect("should read nothing")
                .is_none()
        );
        local
            .store("snow-depths.json".to_owned(), "{\"pass\":1}".to_owned())
            .await
            .expect("should write the file");
        local
            .store("snow-depths.json".to_owned(), "{\"pass\":2}".to_owned())
            .await
            .expect("should replace the file");

        assert_eq!(
            local
                .load("snow-depths.json".to_owned())
                .await
                .expect("should read the file")
                .as_deref(),
            Some("{\"pass\":2}")
        );
        let left = std::fs::read_dir(directory.path())
            .expect("should list the directory")
            .count();
        assert_eq!(left, 1, "no partial file is left");
    }
}
