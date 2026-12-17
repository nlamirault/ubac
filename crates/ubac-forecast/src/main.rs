// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Runs one forecast pass from a developer machine and writes its answers under
//! `.cache/forecasts`, where the local server reads them: `make forecasts`. It is the pass the
//! Worker runs from its Cron Trigger, with a directory in place of the R2 bucket. The work is
//! in `src/pass.rs`.
use anyhow::{Context as _, Result};
use core::time::Duration;
use std::path::{Path, PathBuf};
use ubac_core::USER_AGENT;
use ubac_core::stations::{STATIONS, Station};
use ubac_core::status::Timestamp;
use ubac_forecast::open_meteo::FORECAST_ENDPOINT;
use ubac_forecast::{Altitudes, Services, Target, pass};

/// The services of a pass on a developer machine: Open-Meteo over HTTP, and a directory.
struct Local {
    client: reqwest::Client,
    /// Where the answers are written: a key of the pass is a path under it.
    directory: PathBuf,
}

impl Services for Local {
    type Error = anyhow::Error;

    /// The error leaves its URL out: it holds a hundred locations, and the pass names the
    /// request.
    async fn fetch(&self, url: String) -> Result<String> {
        let sent = self.client.get(url).send().await;
        let response = sent
            .and_then(reqwest::Response::error_for_status)
            .map_err(reqwest::Error::without_url)?;
        Ok(response.text().await?)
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

    async fn pause(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }

    fn now(&self) -> Timestamp {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
    }
}

/// The altitudes of `station`, read from its domain file in the first of `directories` that
/// holds one. A station without a file is asked at its reference altitude, as its page says.
/// `None` when a file is there and cannot be read: the pass then leaves the forecast of the
/// station as it is, rather than ask it at the wrong altitudes.
fn altitudes(directories: &[PathBuf], station: &Station) -> Option<Altitudes> {
    for directory in directories {
        let path = directory.join(format!("{}.json", station.slug));
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                eprintln!("{}: {error}", path.display());
                return None;
            }
        };
        return Altitudes::from_domain_file(station.alt, &text)
            .inspect_err(|error| eprintln!("{}: {error}", path.display()))
            .ok();
    }
    Some(Altitudes::Reference(station.alt))
}

/// The root of the repository, two directories above the manifest of this crate.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[tokio::main]
async fn main() -> Result<()> {
    let root = repository();
    // The domain files of the first stations are in the repository; `make domains-catalogue`
    // writes those of the catalogue under `.cache/domains`.
    let domains = [root.join("data/domains"), root.join(".cache/domains")];
    let targets: Vec<Target<'_>> = STATIONS
        .iter()
        .map(|station| Target {
            station,
            altitudes: altitudes(&domains, station),
        })
        .collect();
    let local = Local {
        client: reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(60))
            .build()?,
        directory: root.join(".cache/forecasts"),
    };
    println!(
        "{} stations: the requests are spaced to stay under the Open-Meteo quota, a pass takes \
         a few minutes",
        targets.len()
    );
    let report = pass::run(&local, FORECAST_ENDPOINT, &targets).await;
    println!("{report}");
    println!("written in {}", local.directory.display());
    for failure in &report.failures {
        eprintln!("failed: {failure}");
    }
    anyhow::ensure!(
        report.is_complete(),
        "the pass is not complete: what it could not write keeps the forecast of the pass before"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Local, altitudes};
    use ubac_core::stations::station_par_slug;
    use ubac_forecast::{Altitudes, Services as _};

    fn local(directory: &std::path::Path) -> Local {
        Local {
            client: reqwest::Client::new(),
            directory: directory.to_path_buf(),
        }
    }

    #[tokio::test]
    async fn store_writes_a_key_as_a_path_and_replaces_the_file_whole() {
        let directory = tempfile::tempdir().expect("should create a directory");
        let local = local(directory.path());
        let path = directory.path().join("stations/gourette.json");

        local
            .store(
                "stations/gourette.json".to_owned(),
                "{\"pass\":1}".to_owned(),
            )
            .await
            .expect("should write the file");
        local
            .store(
                "stations/gourette.json".to_owned(),
                "{\"pass\":2}".to_owned(),
            )
            .await
            .expect("should replace the file");

        assert_eq!(
            std::fs::read_to_string(&path).expect("should read the file"),
            "{\"pass\":2}"
        );
        let left: Vec<_> = std::fs::read_dir(directory.path().join("stations"))
            .expect("should list the directory")
            .collect();
        assert_eq!(left.len(), 1, "no partial file is left");
    }

    #[test]
    fn altitudes_come_from_the_first_directory_that_holds_the_domain_file() {
        let first = tempfile::tempdir().expect("should create a directory");
        let second = tempfile::tempdir().expect("should create a directory");
        let directories = [first.path().to_path_buf(), second.path().to_path_buf()];
        let gourette = station_par_slug("gourette").expect("should be a known station");
        let ends = Altitudes::BottomAndTop {
            bottom: 1353,
            top: 2455,
        };

        let without_file = altitudes(&directories, gourette);
        std::fs::write(
            second.path().join("gourette.json"),
            r#"{"km":{},"bottom_m":1353,"top_m":2455,"ways":[]}"#,
        )
        .expect("should write the file");
        let from_second = altitudes(&directories, gourette);
        std::fs::write(first.path().join("gourette.json"), "not JSON")
            .expect("should write the file");
        let unreadable = altitudes(&directories, gourette);

        assert_eq!(without_file, Some(Altitudes::Reference(1800)));
        assert_eq!(from_second, Some(ends));
        assert_eq!(unreadable, None, "never a forecast at the wrong altitudes");
    }
}
