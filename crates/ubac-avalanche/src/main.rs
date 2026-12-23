// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The avalanche tasks of a developer machine.
//!
//! - `ubac-avalanche areas` (`make avalanche-areas`): writes `data/avalanche-areas.json`, the
//!   micro-region of each station, from the shapes of `eaws/eaws-regions` at the pinned tag,
//!   downloaded once into `.cache/eaws-regions/{tag}/`.
//! - `ubac-avalanche ratings` (`make avalanche`): runs the avalanche pass of the Worker and
//!   writes its ratings under `.cache/forecasts/avalanche/`, where the local server reads them.
use anyhow::{Context as _, Result, bail};
use core::time::Duration;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use ubac_avalanche::shapes::{
    EAWS_REGIONS_TAG, RegionNames, SHAPE_FILES, Shape, build_areas, read_shapes,
};
use ubac_avalanche::{Source, pass};
use ubac_core::USER_AGENT;
use ubac_core::stations::STATIONS;
use ubac_core::status::Timestamp;
use ubac_forecast::Services;

/// Where the files of `eaws/eaws-regions` are downloaded from, at a tag.
const EAWS_REGIONS_RAW: &str = "https://gitlab.com/eaws/eaws-regions/-/raw";

/// The services of a pass on a developer machine: the sources over HTTP, and a directory.
struct Local {
    client: reqwest::Client,
    /// Where the ratings are written: a key of the pass is a path under it.
    directory: PathBuf,
}

impl Services for Local {
    type Error = anyhow::Error;

    async fn fetch(&self, url: String) -> Result<String> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)?;
        Ok(response.text().await?)
    }

    /// The file is written beside its place, then moved there: a server that reads it during
    /// the pass sees the whole file of this pass or of the one before.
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

/// The root of the repository, two directories above the manifest of this crate.
fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The HTTP client of the binary, which names the project.
fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(60))
        .build()
        .context("should build the HTTP client")
}

/// The text of `path` under `eaws/eaws-regions` at the pinned tag, from the cache, downloaded
/// into it the first time.
async fn eaws_file(client: &reqwest::Client, cache: &Path, path: &str) -> Result<String> {
    let cached = cache.join(path);
    if let Ok(text) = std::fs::read_to_string(&cached) {
        return Ok(text);
    }
    let url = format!("{EAWS_REGIONS_RAW}/{EAWS_REGIONS_TAG}/{path}");
    eprintln!("downloading {url}");
    let text = client
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("should download {url}"))?
        .text()
        .await
        .with_context(|| format!("should read {url}"))?;
    let parent = cached.parent().context("a cached file has a folder")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("should create {}", parent.display()))?;
    std::fs::write(&cached, &text).with_context(|| format!("should write {}", cached.display()))?;
    Ok(text)
}

/// The names of the micro-regions in `lang`, a file of `public/micro-regions_names/`.
async fn names(
    client: &reqwest::Client,
    cache: &Path,
    lang: &str,
) -> Result<BTreeMap<String, String>> {
    let path = format!("public/micro-regions_names/{lang}.json");
    let text = eaws_file(client, cache, &path).await?;
    serde_json::from_str(&text).with_context(|| format!("should read {path}"))
}

/// `make avalanche-areas`: writes `data/avalanche-areas.json`.
async fn areas(root: &Path) -> Result<()> {
    let client = client()?;
    let cache = root
        .join(".cache")
        .join("eaws-regions")
        .join(EAWS_REGIONS_TAG);
    let mut shapes: Vec<Shape> = Vec::new();
    for file in SHAPE_FILES {
        let path = format!("public/micro-regions/{file}");
        let text = eaws_file(&client, &cache, &path).await?;
        shapes.extend(read_shapes(&text).with_context(|| format!("should read {path}"))?);
    }
    let names = RegionNames {
        fr: names(&client, &cache, "fr").await?,
        en: names(&client, &cache, "en").await?,
        es: names(&client, &cache, "es").await?,
    };
    let areas = build_areas(&STATIONS, &shapes, &names)?;

    let output = root.join("data").join("avalanche-areas.json");
    let mut text = serde_json::to_string_pretty(&areas)?;
    text.push('\n');
    std::fs::write(&output, text).with_context(|| format!("should write {}", output.display()))?;
    let linked = areas.stations.values().flatten().count();
    eprintln!(
        "{}: {linked} of {} stations in {} micro-regions (eaws-regions {EAWS_REGIONS_TAG})",
        output.display(),
        areas.stations.len(),
        areas.regions.len(),
    );
    Ok(())
}

/// `make avalanche`: runs the avalanche pass into `.cache/forecasts`.
async fn ratings(root: &Path) -> Result<()> {
    let services = Local {
        client: client()?,
        directory: root.join(".cache").join("forecasts"),
    };
    let report = pass::run(&services, &Source::ALL).await;
    eprintln!(
        "avalanche pass: {} requests, {} objects stored, {} micro-regions",
        report.requests, report.stored, report.regions
    );
    for failure in &report.failures {
        eprintln!("failed: {failure}");
    }
    if report.stored == 0 {
        bail!("no source answered");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let root = repository();
    match std::env::args().nth(1).as_deref() {
        Some("areas") => areas(&root).await,
        Some("ratings") => ratings(&root).await,
        _ => bail!("usage: ubac-avalanche areas | ratings"),
    }
}
