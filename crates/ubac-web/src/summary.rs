// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The summary of a station: the introduction of its article in the French Wikipedia.
use crate::cache::{CACHE_WEEK, Cached, cached, store_json, stored_text};
use crate::upstream::{CLIENT, Upstream, journal};
use anyhow::{Context, Result};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use core::time::Duration;
use serde::{Deserialize, Serialize};
use ubac_core::stations::{Station, station_par_slug};

/// MediaWiki Action API of the French Wikipedia. The router keeps it in its state, so a test can
/// point the summary route at a local stand-in and never reach Wikipedia.
pub(crate) const WIKIPEDIA_ENDPOINT: &str = "https://fr.wikipedia.org/w/api.php";

/// How long the server waits for Wikipedia, which answered this query in under a second on
/// 2026-12-15.
const WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a station page waits for Wikipedia: past that, the page leaves without its summary
/// and says so. The wait is shorter than for /api/resume/{slug}, where nothing else is held up.
const PAGE_WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(3);

/// What is read from the answer of the MediaWiki Action API, asked with `formatversion=2`. A
/// search without a result has no `query` at all.
#[derive(Debug, Deserialize)]
struct WikipediaAnswer {
    query: Option<WikipediaQuery>,
}

#[derive(Debug, Deserialize)]
struct WikipediaQuery {
    #[serde(default)]
    pages: Vec<WikipediaPage>,
}

#[derive(Debug, Deserialize)]
struct WikipediaPage {
    title: String,
    #[serde(default)]
    extract: String,
    #[serde(default)]
    fullurl: String,
}

/// Answer of /api/resume/{slug}: the introduction of the Wikipedia article about a station, with
/// what its attribution needs, the title and the address of the article (CC BY-SA).
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Summary {
    pub(crate) title: String,
    pub(crate) extract: String,
    pub(crate) url: String,
}

impl Summary {
    /// Whether the summary has a text and an address a page can write in a link: an address that
    /// is not `https://` is no article.
    fn is_sound(&self) -> bool {
        !self.extract.is_empty() && self.url.starts_with("https://")
    }
}

/// Reads the body of a Wikipedia answer; `None` when the search found no article with a text.
/// The page writes the address of the article in a link: an address that is not `https://` is
/// no article. No network here: the function is tested on recorded answers.
fn parse_summary(body: &str) -> serde_json::Result<Option<Summary>> {
    let answer: WikipediaAnswer = serde_json::from_str(body)?;
    let page = answer
        .query
        .and_then(|query| query.pages.into_iter().next());
    Ok(page
        .map(|page| Summary {
            title: page.title,
            extract: page.extract,
            url: page.fullurl,
        })
        .filter(Summary::is_sound))
}

/// Summary of the first article the French Wikipedia finds for `station`, asked at `endpoint`:
/// one request searches the article and reads the plain text of its introduction and its address.
/// The request waits at most `timeout`.
async fn fetch_summary(
    endpoint: &str,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Summary>> {
    let search = format!("{} station de ski", station.nom);
    let body = CLIENT
        .get(endpoint)
        .timeout(timeout)
        .query(&[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("generator", "search"),
            ("gsrsearch", search.as_str()),
            ("gsrlimit", "1"),
            ("prop", "extracts|info"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("inprop", "url"),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_summary(&body).context("unexpected Wikipedia answer")
}

/// Wikipedia summary of a station, for its page: /api/resume/{slug}. An unknown slug answers 404
/// before any call to Wikipedia. A station for which Wikipedia finds no article answers 404 too:
/// like every error it is not stored, so an article written later shows at once.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn summary(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    let station = station_par_slug(&slug).ok_or(StatusCode::NOT_FOUND)?;
    let summary = fetch_summary(&upstream.wikipedia_endpoint, station, WIKIPEDIA_TIMEOUT)
        .await
        .map_err(|e| {
            journal(&format!("summary of {}: {e:#}", station.slug));
            StatusCode::BAD_GATEWAY
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(cached(CACHE_WEEK, Json(summary)))
}

/// The summary read from `text`, a stored answer of /api/resume/{slug}. `None` when the text is
/// not such an answer: the summary is then asked again.
fn stored_summary(text: &str) -> Option<Summary> {
    serde_json::from_str::<Summary>(text)
        .ok()
        .filter(Summary::is_sound)
}

/// Summary of `station` for its page; `None` when Wikipedia finds no article. `key` is the
/// address of /api/resume/{slug}: the page reads what the Worker stored for that route, and on a
/// miss asks Wikipedia and stores the summary under that key, for a week. Nothing is stored when
/// Wikipedia fails or finds no article, so an article written later shows at once.
pub(crate) async fn page_summary(
    endpoint: &str,
    key: Option<&str>,
    station: &Station,
) -> Result<Option<Summary>> {
    if let Some(text) = stored_text(key).await
        && let Some(summary) = stored_summary(&text)
    {
        return Ok(Some(summary));
    }
    let summary = fetch_summary(endpoint, station, PAGE_WIKIPEDIA_TIMEOUT).await?;
    if let Some(summary) = &summary {
        store_json(key, CACHE_WEEK, summary).await;
    }
    Ok(summary)
}
