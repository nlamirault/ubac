// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The summary of a station: the introduction of its article in the Wikipedia of a language,
//! or of another language when that Wikipedia has none.
use crate::cache::{CACHE_WEEK, Cached, cached, store_json, stored_text};
use crate::i18n::{Lang, fill, messages};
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

/// MediaWiki Action API of the Wikipedia of a language: `{lang}` stands for the code of the
/// language, which is the subdomain of its Wikipedia (fr.wikipedia.org, en.wikipedia.org and
/// es.wikipedia.org answered this query on 2026-12-17). The router keeps the address in its
/// state, so a test can point the summary route at a local stand-in and never reach Wikipedia.
pub(crate) const WIKIPEDIA_ENDPOINT: &str = "https://{lang}.wikipedia.org/w/api.php";

/// What stands for the code of the language in the address of the API.
const LANG_PLACEHOLDER: &str = "{lang}";

/// Start of the address of every article of the Wikipedia of `lang`. A page writes the address
/// of an article in a link: an address anywhere else is no article of that Wikipedia.
fn articles_of(lang: Lang) -> String {
    format!("https://{lang}.wikipedia.org/")
}

/// How long the server waits for Wikipedia, which answered this query in under a second on
/// 2026-12-15.
const WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a station page waits for Wikipedia: past that, the page leaves without its summary
/// and says so. The wait is shorter than for /api/summary/{slug}, where nothing else is held up.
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

/// Answer of /api/summary/{slug}/{lang}: the introduction of the Wikipedia article about a
/// station, with what its attribution needs, the title and the address of the article
/// (CC BY-SA), and the language the text is written in, which is not always the one asked for.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Summary {
    pub(crate) title: String,
    pub(crate) extract: String,
    pub(crate) url: String,
    pub(crate) lang: Lang,
}

impl Summary {
    /// Whether the summary has a text and an address a page can write in a link: the address
    /// of an article of the Wikipedia of its language, over HTTPS, and nothing else.
    fn is_sound(&self) -> bool {
        !self.extract.is_empty() && self.url.starts_with(&articles_of(self.lang))
    }
}

/// Reads the body of an answer of the Wikipedia of `lang`; `None` when the search found no
/// article with a text, or one whose address is not on that Wikipedia. No network here: the
/// function is tested on recorded answers.
fn parse_summary(lang: Lang, body: &str) -> serde_json::Result<Option<Summary>> {
    let answer: WikipediaAnswer = serde_json::from_str(body)?;
    let page = answer
        .query
        .and_then(|query| query.pages.into_iter().next());
    Ok(page
        .map(|page| Summary {
            title: page.title,
            extract: page.extract,
            url: page.fullurl,
            lang,
        })
        .filter(Summary::is_sound))
}

/// The language most articles about a resort of the country `code` are first written in, when
/// it is a language of the site.
fn language_of_country(code: &str) -> Option<Lang> {
    match code.to_ascii_uppercase().as_str() {
        "FR" | "BE" | "MC" => Some(Lang::Fr),
        "ES" | "AD" | "AR" | "CL" => Some(Lang::Es),
        "GB" | "US" | "CA" | "AU" | "NZ" | "IE" => Some(Lang::En),
        _ => None,
    }
}

/// The Wikipedias asked for the summary of `station` on a page in `lang`, in their order: the
/// one of the page, then the one of the country of the station, then the others.
fn languages_to_ask(lang: Lang, station: &Station) -> Vec<Lang> {
    let mut languages = vec![lang];
    for other in language_of_country(&station.pays)
        .into_iter()
        .chain(Lang::ALL)
    {
        if !languages.contains(&other) {
            languages.push(other);
        }
    }
    languages
}

/// Summary of the first article the Wikipedia of `lang` finds for `station`, asked at
/// `endpoint`: one request searches the article and reads the plain text of its introduction
/// and its address. The search is written in the language of that Wikipedia. The request waits
/// at most `timeout`.
async fn fetch_summary_in(
    endpoint: &str,
    lang: Lang,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Summary>> {
    let search = fill(messages(lang).wikipedia_search, &[("name", &station.nom)]);
    let body = CLIENT
        .get(endpoint.replace(LANG_PLACEHOLDER, lang.code()))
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
    parse_summary(lang, &body).context("unexpected Wikipedia answer")
}

/// Summary of `station` for a page in `lang`: the article of the Wikipedia of that language,
/// or of the next language of [`languages_to_ask`] that has one. The summary names the language
/// it is written in, so the page can say when it is another one. A Wikipedia that fails ends
/// the search with its error: only "no article" leads to the next language, so a page never
/// shows another language because of a timeout. Each request waits at most `timeout`.
async fn fetch_summary(
    endpoint: &str,
    lang: Lang,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Summary>> {
    for language in languages_to_ask(lang, station) {
        if let Some(summary) = fetch_summary_in(endpoint, language, station, timeout).await? {
            return Ok(Some(summary));
        }
    }
    Ok(None)
}

/// Answer of the summary routes for the station `slug` in `lang`. An unknown slug answers 404
/// before any call to Wikipedia. A station for which no Wikipedia finds an article answers 404
/// too: like every error it is not stored, so an article written later shows at once.
async fn summary_response(
    upstream: &Upstream,
    slug: &str,
    lang: Lang,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    let station = station_par_slug(slug).ok_or(StatusCode::NOT_FOUND)?;
    let summary = fetch_summary(
        &upstream.wikipedia_endpoint,
        lang,
        station,
        WIKIPEDIA_TIMEOUT,
    )
    .await
    .map_err(|e| {
        journal(&format!("summary of {}: {e:#}", station.slug));
        StatusCode::BAD_GATEWAY
    })?
    .ok_or(StatusCode::NOT_FOUND)?;
    Ok(cached(CACHE_WEEK, Json(summary)))
}

/// Wikipedia summary of a station in the default language: /api/summary/{slug}.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn summary(
    State(upstream): State<Upstream>,
    Path(slug): Path<String>,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    summary_response(&upstream, &slug, Lang::DEFAULT).await
}

/// Wikipedia summary of a station in a language, for its page: /api/summary/{slug}/{lang}. The
/// language is in the path, after the slug: the API has no language prefix, and the Worker
/// stores one answer per address, so each language has its own. An unknown language answers 404.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn summary_in(
    State(upstream): State<Upstream>,
    Path((slug, lang)): Path<(String, String)>,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    let lang = Lang::parse(&lang).ok_or(StatusCode::NOT_FOUND)?;
    summary_response(&upstream, &slug, lang).await
}

/// Path of the summary route of the station `slug` in `lang`: the address whose stored answer
/// a page in that language reads.
pub(crate) fn summary_path(slug: &str, lang: Lang) -> String {
    format!("/api/summary/{slug}/{lang}")
}

/// The summary read from `text`, a stored answer of /api/summary/{slug}/{lang}. `None` when the text is
/// not such an answer: the summary is then asked again.
fn stored_summary(text: &str) -> Option<Summary> {
    serde_json::from_str::<Summary>(text)
        .ok()
        .filter(Summary::is_sound)
}

/// Summary of `station` for its page in `lang`; `None` when no Wikipedia finds an article.
/// `key` is the address of /api/summary/{slug}/{lang}: the page reads what the Worker stored for
/// that route, and on a miss asks Wikipedia and stores the summary under that key, for a week.
/// Nothing is stored when Wikipedia fails or finds no article, so an article written later shows
/// at once.
pub(crate) async fn page_summary(
    endpoint: &str,
    key: Option<&str>,
    lang: Lang,
    station: &Station,
) -> Result<Option<Summary>> {
    if let Some(text) = stored_text(key).await
        && let Some(summary) = stored_summary(&text)
    {
        return Ok(Some(summary));
    }
    let summary = fetch_summary(endpoint, lang, station, PAGE_WIKIPEDIA_TIMEOUT).await?;
    if let Some(summary) = &summary {
        store_json(key, CACHE_WEEK, summary).await;
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::{Summary, articles_of, languages_to_ask, parse_summary, stored_summary};
    use crate::i18n::Lang;
    use ubac_core::stations::station_par_slug;

    fn summary(lang: Lang, url: &str) -> Summary {
        Summary {
            title: "Gourette".to_owned(),
            extract: "A resort.".to_owned(),
            url: url.to_owned(),
            lang,
        }
    }

    #[test]
    fn page_asks_its_own_wikipedia_then_the_one_of_the_country_then_the_others() {
        let french = station_par_slug("gourette").expect("should know the station");
        let spanish = station_par_slug("baqueira-beret").expect("should know the station");

        assert_eq!(
            languages_to_ask(Lang::Fr, french),
            [Lang::Fr, Lang::En, Lang::Es]
        );
        assert_eq!(
            languages_to_ask(Lang::En, french),
            [Lang::En, Lang::Fr, Lang::Es]
        );
        assert_eq!(
            languages_to_ask(Lang::En, spanish),
            [Lang::En, Lang::Es, Lang::Fr]
        );
        assert_eq!(
            languages_to_ask(Lang::Fr, spanish),
            [Lang::Fr, Lang::Es, Lang::En]
        );
        assert_eq!(
            languages_to_ask(Lang::Es, spanish),
            [Lang::Es, Lang::Fr, Lang::En]
        );
    }

    // The only hosts a summary may link to: the Wikipedia of each language, over HTTPS.
    #[test]
    fn summary_links_to_the_wikipedia_of_its_language_and_nowhere_else() {
        for lang in Lang::ALL {
            assert_eq!(
                articles_of(lang),
                format!("https://{}.wikipedia.org/", lang.code())
            );
            assert!(summary(lang, &format!("{}wiki/Gourette", articles_of(lang))).is_sound());
        }
        for url in [
            "http://en.wikipedia.org/wiki/Gourette",
            "https://fr.wikipedia.org/wiki/Gourette",
            "https://en.wikipedia.org.evil.example/wiki/Gourette",
            "https://en.wikipedia.org",
            "https://de.wikipedia.org/wiki/Gourette",
            "https://en.m.wikipedia.org/wiki/Gourette",
            "javascript:alert(1)",
            "",
        ] {
            assert!(!summary(Lang::En, url).is_sound(), "{url}");
        }
    }

    #[test]
    fn answer_is_read_with_the_language_of_the_wikipedia_that_gave_it() {
        let body = r#"{"query":{"pages":[{"title":"Gourette","extract":"A resort.",
            "fullurl":"https://es.wikipedia.org/wiki/Gourette"}]}}"#;

        let read = parse_summary(Lang::Es, body).expect("should read the answer");

        assert_eq!(
            read,
            Some(summary(Lang::Es, "https://es.wikipedia.org/wiki/Gourette"))
        );
        assert_eq!(
            parse_summary(Lang::En, body).expect("should read the answer"),
            None,
            "an article of another Wikipedia is no article"
        );
        assert_eq!(
            parse_summary(Lang::Es, r#"{"batchcomplete":true}"#).expect("should read"),
            None
        );
    }

    #[test]
    fn stored_summary_keeps_its_language_and_one_without_it_is_asked_again() {
        let stored =
            serde_json::to_string(&summary(Lang::Fr, "https://fr.wikipedia.org/wiki/Gourette"))
                .expect("should serialize");

        assert!(stored.contains(r#""lang":"fr""#), "{stored}");
        assert_eq!(
            stored_summary(&stored).map(|summary| summary.lang),
            Some(Lang::Fr)
        );
        // What the Worker stored before the languages: no `lang` field.
        assert_eq!(
            stored_summary(
                r#"{"title":"Gourette","extract":"x","url":"https://fr.wikipedia.org/wiki/Gourette"}"#
            ),
            None
        );
    }
}
