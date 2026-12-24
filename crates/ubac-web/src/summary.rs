// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The summary of a station: the introduction of its article in the Wikipedia of a language,
//! or of another language when that Wikipedia has none, and the photo of that article with its
//! credit (issue #128).
//!
//! The photo is the page image of the article, which the request of the text names too
//! (`prop=pageimages`): the photo always goes with the text it is shown next to. Its file is on
//! Wikimedia Commons, which a second request asks for the thumbnail, the author and the licence
//! (`prop=imageinfo`). A page shows the photo only under a licence that lets any site show it
//! with a credit ([`Licence`]).
use crate::cache::{CACHE_NONE, CACHE_WEEK, Cached, cached, store_json, stored_text};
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
use std::collections::BTreeMap;
use ubac_core::stations::{Station, station_par_slug};

/// MediaWiki Action API of the Wikipedia of a language: `{lang}` stands for the code of the
/// language, which is the subdomain of its Wikipedia (fr.wikipedia.org, en.wikipedia.org and
/// es.wikipedia.org answered this query on 2026-12-17). The router keeps the address in its
/// state, so a test can point the summary route at a local stand-in and never reach Wikipedia.
pub(crate) const WIKIPEDIA_ENDPOINT: &str = "https://{lang}.wikipedia.org/w/api.php";

/// MediaWiki Action API of Wikimedia Commons, where the file of the page image of an article
/// is described: its thumbnail, its author and its licence. Kept in the state of the router
/// too, for the same reason.
pub(crate) const COMMONS_ENDPOINT: &str = "https://commons.wikimedia.org/w/api.php";

/// What stands for the code of the language in the address of the API.
const LANG_PLACEHOLDER: &str = "{lang}";

/// Start of the address of every article of the Wikipedia of `lang`. A page writes the address
/// of an article in a link: an address anywhere else is no article of that Wikipedia.
fn articles_of(lang: Lang) -> String {
    format!("https://{lang}.wikipedia.org/")
}

/// How long the server waits for Wikipedia, which answered this query in under a second on
/// 2026-12-15. The request to Commons waits as long.
const WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a station page waits for Wikipedia, and then for Commons: past that, the page
/// leaves without its summary, or without its photo, and says so. The wait is shorter than for
/// /api/summary/{slug}, where nothing else is held up.
const PAGE_WIKIPEDIA_TIMEOUT: Duration = Duration::from_secs(3);

/// Width of the photo in pixels: one of the widths Wikimedia serves its thumbnails at, 20, 40,
/// 60, 120, 250, 330, 500, 960, 1280, 1920 and 3840 ("Common thumbnail sizes",
/// mediawiki.org, read on 2026-12-23). The API rounds another width up to one of them, and the
/// server of the thumbnails refuses another one to a browser. 500 fills the column of the
/// station page, about 420 pixels wide on a computer.
pub(crate) const PHOTO_WIDTH: u32 = 500;

/// Where the browser loads the photo from: the thumbnails of the files of Commons. The
/// Content-Security-Policy allows images from this address and no other place of Wikimedia.
pub(crate) const PHOTO_THUMBNAILS: &str = "https://upload.wikimedia.org/wikipedia/commons/thumb/";

/// Where the answer of Commons put the same thumbnails on 2026-12-23: another host, with the
/// same path and an `utm_…` query. upload.wikimedia.org served the same bytes at the same path
/// that day, without a redirect, so the server writes the address of [`PHOTO_THUMBNAILS`].
const THUMBNAILS_ELSEWHERE: &str = "https://thumb.wikimedia.org/wikipedia/commons/thumb/";

/// Start of the address of the page that describes a file of Commons, the link of the credit.
const COMMONS_FILE_PAGES: &str = "https://commons.wikimedia.org/wiki/File:";

/// Start of the address of a licence the credit links to: the deed of a Creative Commons
/// licence, as Commons names it in `LicenseUrl`.
const LICENCE_DEEDS: &str = "https://creativecommons.org/";

/// How Commons starts the `Artist` of a file whose page names no author it can read, before the
/// name of the uploader it assumes: "No machine-readable author provided. Patrick.charpiat
/// assumed (based on copyright claims)." for `File:Gourette4.JPG`, the page image of the English
/// article about Gourette, on 2026-12-23. The metadata is asked in English
/// (`iiextmetadatalanguage=en`), so the words are these. Such an author is unknown: under a
/// licence that asks for the author, the page shows no photo.
const UNREADABLE_AUTHOR: &str = "No machine-readable author provided";

/// Most characters of the author a credit shows. An author of Commons can be long (several
/// people, a museum and its collection): past this, the credit ends with an ellipsis, and the
/// page of the file it links to names the author whole.
const AUTHOR_MOST_CHARS: usize = 120;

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
    /// The name of the page image of the article, without `File:`, such as
    /// `Cirque_de_Gourette_Pic_de_Ger.jpg`: absent when the article has none under a free
    /// licence (`pilicense=free`, the default of PageImages).
    pageimage: Option<String>,
}

/// The licences under which a page shows a photo: those that let any site show it, the
/// Creative Commons licences Attribution and Attribution-ShareAlike of any version, CC0 and the
/// public domain. Any other licence, or one that cannot be read, shows no photo.
///
/// Commons names the licence of a file in the `License` member of its `extmetadata`, a code
/// in lowercase: `cc-by-sa-4.0`, `cc-by-sa-3.0`, `cc-by-2.0`, `cc0` and `pd` in the answers
/// read on 2026-12-23. A ported licence adds its country (`cc-by-sa-3.0-de`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Licence {
    PublicDomain,
    Cc0,
    CcBy,
    CcBySa,
}

impl Licence {
    /// The licence of the code `code`, `None` for every other code: `cc-by-nc-…`, `cc-by-nd-…`,
    /// `gfdl`, an empty one.
    pub(crate) fn of(code: &str) -> Option<Self> {
        match code {
            "pd" => Some(Self::PublicDomain),
            "cc0" => Some(Self::Cc0),
            _ => {
                let (licence, version) = code
                    .strip_prefix("cc-by-sa-")
                    .map(|version| (Self::CcBySa, version))
                    .or_else(|| {
                        code.strip_prefix("cc-by-")
                            .map(|version| (Self::CcBy, version))
                    })?;
                is_version(version).then_some(licence)
            }
        }
    }

    /// Whether the licence asks for the author in the credit.
    pub(crate) const fn asks_for_the_author(self) -> bool {
        matches!(self, Self::CcBy | Self::CcBySa)
    }

    /// The name of the licence of the code `code` in `lang`, as the credit writes it: `CC BY-SA
    /// 3.0 DE`, `CC0`, `domaine public`. `None` when the code is none of [`Licence`].
    pub(crate) fn name(code: &str, lang: Lang) -> Option<String> {
        let version = |prefix: &str| {
            code.strip_prefix(prefix)
                .map(|version| version.replace('-', " ").to_ascii_uppercase())
        };
        Some(match Self::of(code)? {
            Self::PublicDomain => messages(lang).public_domain.to_owned(),
            Self::Cc0 => "CC0".to_owned(),
            Self::CcBy => format!("CC BY {}", version("cc-by-")?),
            Self::CcBySa => format!("CC BY-SA {}", version("cc-by-sa-")?),
        })
    }
}

/// Whether `text` is the version of a Creative Commons licence in a code of Commons: a digit,
/// then digits, dots, letters and hyphens, as `4.0` or `3.0-de`. A word first, as the `nc` of
/// `cc-by-nc-4.0`, is not.
fn is_version(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// The photo of the article of a summary, and what its credit needs: a thumbnail of
/// [`PHOTO_WIDTH`] pixels on Commons, the page of its file, its author and its licence.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Photo {
    /// Address of the thumbnail, under [`PHOTO_THUMBNAILS`].
    pub(crate) src: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Address of the page of the file on Commons.
    pub(crate) page: String,
    /// The author, as plain text; `None` when Commons names none, which only a licence that
    /// asks for no credit allows.
    pub(crate) author: Option<String>,
    /// The code of the licence, as Commons writes it: `cc-by-sa-4.0`, `cc0`, `pd`.
    pub(crate) licence: String,
    /// Address of the deed of the licence, under [`LICENCE_DEEDS`]; `None` for the public
    /// domain, which has none.
    pub(crate) licence_url: Option<String>,
}

impl Photo {
    /// Whether a page may show the photo: a thumbnail of the width asked for, under the one
    /// address the Content-Security-Policy allows, a link to its page on Commons, a licence of
    /// [`Licence`], an author when the licence asks for one, and nothing else in its links.
    fn is_sound(&self) -> bool {
        let licence = Licence::of(&self.licence);
        self.src.starts_with(PHOTO_THUMBNAILS)
            && !self.src.contains(['?', '#'])
            && self.width == PHOTO_WIDTH
            && self.height > 0
            && self.page.starts_with(COMMONS_FILE_PAGES)
            && licence.is_some_and(|licence| {
                !licence.asks_for_the_author()
                    || self
                        .author
                        .as_ref()
                        .is_some_and(|author| !author.is_empty())
            })
            && self
                .licence_url
                .as_ref()
                .is_none_or(|url| url.starts_with(LICENCE_DEEDS))
    }
}

/// Answer of /api/summary/{slug}/{lang}: the introduction of the Wikipedia article about a
/// station, with what its attribution needs, the title and the address of the article
/// (CC BY-SA), the language the text is written in, which is not always the one asked for, and
/// the photo of the article.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub(crate) struct Summary {
    pub(crate) title: String,
    pub(crate) extract: String,
    pub(crate) url: String,
    pub(crate) lang: Lang,
    /// `null` when the article has no photo a page may show. A stored summary must hold the
    /// member, even `null`: one stored before the photos lacks it, and is asked again, so a
    /// page shows its photo at once rather than after the week of the store.
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) photo: Option<Photo>,
}

impl Summary {
    /// Whether the summary has a text and an address a page can write in a link: the address
    /// of an article of the Wikipedia of its language, over HTTPS, and nothing else; and a
    /// photo a page may show, when it has one.
    fn is_sound(&self) -> bool {
        !self.extract.is_empty()
            && self.url.starts_with(&articles_of(self.lang))
            && self.photo.as_ref().is_none_or(Photo::is_sound)
    }
}

/// An article a Wikipedia found for a station: its summary, without a photo yet, and the name
/// of its page image, when it has one.
#[derive(Debug, PartialEq)]
struct Article {
    summary: Summary,
    page_image: Option<String>,
}

/// Reads the body of an answer of the Wikipedia of `lang`; `None` when the search found no
/// article with a text, or one whose address is not on that Wikipedia. No network here: the
/// function is tested on recorded answers.
fn parse_summary(lang: Lang, body: &str) -> serde_json::Result<Option<Article>> {
    let answer: WikipediaAnswer = serde_json::from_str(body)?;
    let page = answer
        .query
        .and_then(|query| query.pages.into_iter().next());
    Ok(page
        .map(|page| Article {
            summary: Summary {
                title: page.title,
                extract: page.extract,
                url: page.fullurl,
                lang,
                photo: None,
            },
            page_image: page.pageimage.filter(|name| !name.is_empty()),
        })
        .filter(|article| article.summary.is_sound()))
}

/// What is read from the answer of Commons to `prop=imageinfo`, asked with `formatversion=2`.
#[derive(Debug, Deserialize)]
struct CommonsAnswer {
    query: Option<CommonsQuery>,
}

#[derive(Debug, Deserialize)]
struct CommonsQuery {
    #[serde(default)]
    pages: Vec<CommonsFile>,
}

/// A file of the answer. A name Commons does not hold, such as a file of one Wikipedia only,
/// comes back `missing`, without `imageinfo`.
#[derive(Debug, Deserialize)]
struct CommonsFile {
    #[serde(default)]
    imageinfo: Vec<ImageInfo>,
}

#[derive(Debug, Deserialize)]
struct ImageInfo {
    thumburl: Option<String>,
    thumbwidth: Option<u32>,
    thumbheight: Option<u32>,
    descriptionurl: Option<String>,
    /// The members of `iiextmetadatafilter`, each as `{"value": …, "source": …}`; the value of
    /// `Artist` is HTML.
    #[serde(default)]
    extmetadata: BTreeMap<String, MetadataValue>,
}

#[derive(Debug, Deserialize)]
struct MetadataValue {
    value: serde_json::Value,
}

impl ImageInfo {
    /// The text of the member `name` of the metadata, `None` when it is absent, empty or not a
    /// text.
    fn metadata(&self, name: &str) -> Option<&str> {
        self.extmetadata
            .get(name)
            .and_then(|member| member.value.as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }
}

/// Reads the body of an answer of Commons about the page image of an article; `None` when no
/// page may show the photo: no such file on Commons, a licence out of [`Licence`], no author
/// under a licence that asks for one, no thumbnail of [`PHOTO_WIDTH`] pixels (a file narrower
/// than that comes back whole, not as a thumbnail). No network here either.
fn parse_photo(body: &str) -> serde_json::Result<Option<Photo>> {
    let answer: CommonsAnswer = serde_json::from_str(body)?;
    let info = answer
        .query
        .and_then(|query| query.pages.into_iter().next())
        .and_then(|file| file.imageinfo.into_iter().next());
    Ok(info.and_then(|info| photo_of(&info)))
}

/// The photo `info` describes, when a page may show it.
fn photo_of(info: &ImageInfo) -> Option<Photo> {
    let licence = info.metadata("License")?.to_owned();
    // `Artist`, not `Attribution`: the latter is a whole credit line in English when a file
    // has one ("Photo: Myrabella / Wikimedia Commons" for the photo of Gourette on 2026-12-23),
    // which a credit in the language of the page would repeat.
    let author = info
        .metadata("Artist")
        .map(plain_text)
        .filter(|author| !author.is_empty() && !author.starts_with(UNREADABLE_AUTHOR))
        .map(|author| shortened(&author, AUTHOR_MOST_CHARS));
    let photo = Photo {
        src: thumbnail(info.thumburl.as_deref()?)?,
        width: info.thumbwidth?,
        height: info.thumbheight?,
        page: info.descriptionurl.clone()?,
        author,
        licence_url: info.metadata("LicenseUrl").and_then(licence_deed),
        licence,
    };
    photo.is_sound().then_some(photo)
}

/// The address of the thumbnail at `url`, an address of the answer of Commons, as a page writes
/// it: under [`PHOTO_THUMBNAILS`], without its query. `None` for an address elsewhere, or one
/// of the file itself rather than of a thumbnail.
fn thumbnail(url: &str) -> Option<String> {
    let url = url.split(['?', '#']).next()?;
    if url.starts_with(PHOTO_THUMBNAILS) {
        return Some(url.to_owned());
    }
    url.strip_prefix(THUMBNAILS_ELSEWHERE)
        .map(|path| format!("{PHOTO_THUMBNAILS}{path}"))
}

/// The address of the deed of a licence, `LicenseUrl` of Commons, over HTTPS: Commons writes
/// some of them with `http://` (`http://creativecommons.org/publicdomain/zero/1.0/deed.en` for
/// CC0 on 2026-12-23). `None` for an address that is no deed of Creative Commons.
fn licence_deed(url: &str) -> Option<String> {
    let url = url
        .strip_prefix("http://creativecommons.org/")
        .map_or_else(|| url.to_owned(), |path| format!("{LICENCE_DEEDS}{path}"));
    url.starts_with(LICENCE_DEEDS).then_some(url)
}

/// `html`, a member of the metadata of Commons, as plain text: the tags removed, the character
/// references read, and every run of white space turned into one space. A tag that ends a line
/// or a block (`<br>`, `</p>`, `</div>`, `</li>`) leaves a space, so two names never stick
/// together. The page escapes the text it writes, as every value.
fn plain_text(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('<') {
            let Some(end) = rest.find('>') else {
                // A `<` that opens no tag ends the text: what follows is not to be shown.
                rest = "";
                break;
            };
            let tag = rest[1..end].trim_start().to_ascii_lowercase();
            if ["br", "/p", "/div", "/li", "/tr", "/td"]
                .iter()
                .any(|name| tag.starts_with(name))
            {
                text.push(' ');
            }
            rest = &rest[end + 1..];
        } else {
            let (character, length) = character_reference(rest).unwrap_or(('&', 1));
            text.push(character);
            rest = &rest[length..];
        }
    }
    text.push_str(rest);
    text.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The character `text` starts with as a character reference of HTML, `&amp;`, `&#39;` or
/// `&#x27;`, and the length of the reference; `None` for a reference this function does not
/// read, which stays as it is written.
fn character_reference(text: &str) -> Option<(char, usize)> {
    // The longest reference read here, `&#x10FFFF;`, takes 10 bytes.
    let end = text.bytes().take(12).position(|byte| byte == b';')?;
    let name = &text[1..end];
    let character = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hexadecimal) => u32::from_str_radix(hexadecimal, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((character, end + 1))
}

/// `text` cut to `most` characters at most, with an ellipsis in place of the last one when it
/// is cut.
fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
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

/// The first article the Wikipedia of `lang` finds for `station`, asked at `endpoint`: one
/// request searches the article and reads the plain text of its introduction, its address and
/// the name of its page image. The search is written in the language of that Wikipedia. The
/// request waits at most `timeout`.
async fn fetch_article_in(
    endpoint: &str,
    lang: Lang,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Article>> {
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
            ("prop", "extracts|info|pageimages"),
            ("exintro", "1"),
            ("explaintext", "1"),
            ("inprop", "url"),
            // The name of the page image, and only a free one: the default of PageImages,
            // written so the request says what it relies on.
            ("piprop", "name"),
            ("pilicense", "free"),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_summary(lang, &body).context("unexpected Wikipedia answer")
}

/// The article about `station` for a page in `lang`: the one of the Wikipedia of that language,
/// or of the next language of [`languages_to_ask`] that has one. Its summary names the language
/// it is written in, so the page can say when it is another one. A Wikipedia that fails ends
/// the search with its error: only "no article" leads to the next language, so a page never
/// shows another language because of a timeout. Each request waits at most `timeout`.
async fn fetch_article(
    endpoint: &str,
    lang: Lang,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Article>> {
    for language in languages_to_ask(lang, station) {
        if let Some(article) = fetch_article_in(endpoint, language, station, timeout).await? {
            return Ok(Some(article));
        }
    }
    Ok(None)
}

/// The photo of the file `name` of Commons, asked at `endpoint`: one request reads the address
/// of its thumbnail of [`PHOTO_WIDTH`] pixels, the page of the file, and the three members of
/// its metadata the credit needs. `None` when no page may show it. The request waits at most
/// `timeout`.
async fn fetch_photo(endpoint: &str, name: &str, timeout: Duration) -> Result<Option<Photo>> {
    let title = format!("File:{name}");
    let width = PHOTO_WIDTH.to_string();
    let body = CLIENT
        .get(endpoint)
        .timeout(timeout)
        .query(&[
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("titles", title.as_str()),
            ("prop", "imageinfo"),
            ("iiprop", "url|extmetadata"),
            ("iiurlwidth", width.as_str()),
            ("iiextmetadatafilter", "Artist|License|LicenseUrl"),
            // The default of the API, written so the request says what it relies on: the
            // words of [`UNREADABLE_AUTHOR`] are the English ones.
            ("iiextmetadatalanguage", "en"),
        ])
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_photo(&body).context("unexpected Commons answer")
}

/// A summary as the services gave it.
#[derive(Debug)]
pub(crate) struct Fetched {
    pub(crate) summary: Summary,
    /// Whether every service answered: `false` when Commons failed for the photo, which the
    /// summary then lacks. Such a summary is shown and never stored, so the next request asks
    /// Commons again, as a failure of Wikipedia is never stored.
    pub(crate) whole: bool,
}

/// Summary of `station` for a page in `lang`, with the photo of its article: the article of
/// [`fetch_article`], then, when it has a page image, the file of that image on Commons. That
/// is one request to Wikipedia per language asked, and one more to Commons for an article with
/// a page image. A failure of Wikipedia is an error; a failure of Commons leaves the summary
/// without its photo, and not [`Fetched::whole`]. Each request waits at most `timeout`.
async fn fetch_summary(
    upstream: &Upstream,
    lang: Lang,
    station: &Station,
    timeout: Duration,
) -> Result<Option<Fetched>> {
    let Some(article) = fetch_article(&upstream.wikipedia_endpoint, lang, station, timeout).await?
    else {
        return Ok(None);
    };
    let mut summary = article.summary;
    let whole = match article.page_image {
        None => true,
        Some(name) => match fetch_photo(&upstream.commons_endpoint, &name, timeout).await {
            Ok(photo) => {
                summary.photo = photo;
                true
            }
            Err(e) => {
                journal(&format!("photo of {}, {name}: {e:#}", station.slug));
                false
            }
        },
    };
    Ok(Some(Fetched { summary, whole }))
}

/// Answer of the summary routes for the station `slug` in `lang`. An unknown slug answers 404
/// before any call to Wikipedia. A station for which no Wikipedia finds an article answers 404
/// too: like every error it is not stored, so an article written later shows at once. A
/// summary whose photo Commons did not give is answered without it, and not stored either.
async fn summary_response(
    upstream: &Upstream,
    slug: &str,
    lang: Lang,
) -> Result<Cached<Json<Summary>>, StatusCode> {
    let station = station_par_slug(slug).ok_or(StatusCode::NOT_FOUND)?;
    let fetched = fetch_summary(upstream, lang, station, WIKIPEDIA_TIMEOUT)
        .await
        .map_err(|e| {
            journal(&format!("summary of {}: {e:#}", station.slug));
            StatusCode::BAD_GATEWAY
        })?
        .ok_or(StatusCode::NOT_FOUND)?;
    let lifetime = if fetched.whole {
        CACHE_WEEK
    } else {
        CACHE_NONE
    };
    Ok(cached(lifetime, Json(fetched.summary)))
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

/// Summary of `station` for its page in `lang`, with its photo; `None` when no Wikipedia finds
/// an article. `key` is the address of /api/summary/{slug}/{lang}: the page reads what the
/// Worker stored for that route, photo and credit included, and on a miss asks the services
/// and stores the summary under that key, for a week. Nothing is stored when Wikipedia fails or
/// finds no article, so an article written later shows at once, nor when Commons fails, so the
/// photo shows at the next request.
pub(crate) async fn page_summary(
    upstream: &Upstream,
    key: Option<&str>,
    lang: Lang,
    station: &Station,
) -> Result<Option<Fetched>> {
    if let Some(text) = stored_text(key).await
        && let Some(summary) = stored_summary(&text)
    {
        return Ok(Some(Fetched {
            summary,
            whole: true,
        }));
    }
    let fetched = fetch_summary(upstream, lang, station, PAGE_WIKIPEDIA_TIMEOUT).await?;
    if let Some(fetched) = fetched.as_ref().filter(|fetched| fetched.whole) {
        store_json(key, CACHE_WEEK, &fetched.summary).await;
    }
    Ok(fetched)
}

#[cfg(test)]
mod tests {
    use super::{
        Article, Licence, PHOTO_THUMBNAILS, Photo, Summary, articles_of, languages_to_ask,
        licence_deed, parse_photo, parse_summary, plain_text, shortened, stored_summary, thumbnail,
    };
    use crate::i18n::Lang;
    use ubac_core::stations::station_par_slug;

    /// Real answer of the French Wikipedia to the search for Gourette with the name of its page
    /// image, recorded on 2026-12-23.
    const WIKIPEDIA_WITH_PHOTO: &str =
        include_str!("../tests/fixtures/wikipedia-gourette-photo.json");

    /// Real answer of Commons about that page image, recorded on 2026-12-23.
    const COMMONS_GOURETTE: &str = include_str!("../tests/fixtures/commons-gourette.json");

    fn summary(lang: Lang, url: &str) -> Summary {
        Summary {
            title: "Gourette".to_owned(),
            extract: "A resort.".to_owned(),
            url: url.to_owned(),
            lang,
            photo: None,
        }
    }

    /// The photo of Gourette, as the server reads it from [`COMMONS_GOURETTE`].
    fn gourette_photo() -> Photo {
        Photo {
            src: format!(
                "{PHOTO_THUMBNAILS}2/22/Cirque_de_Gourette_Pic_de_Ger.jpg/\
                 500px-Cirque_de_Gourette_Pic_de_Ger.jpg"
            ),
            width: 500,
            height: 338,
            page: "https://commons.wikimedia.org/wiki/File:Cirque_de_Gourette_Pic_de_Ger.jpg"
                .to_owned(),
            author: Some("Myrabella".to_owned()),
            licence: "cc-by-sa-3.0".to_owned(),
            licence_url: Some("https://creativecommons.org/licenses/by-sa/3.0".to_owned()),
        }
    }

    /// An answer of Commons about one file with the metadata `metadata`, members written as
    /// JSON, and a thumbnail of `width` pixels.
    fn commons_answer(width: u32, metadata: &str) -> String {
        format!(
            r#"{{"query":{{"pages":[{{"title":"File:A.jpg","imageinfo":[{{
            "thumburl":"https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/A.jpg/{width}px-A.jpg",
            "thumbwidth":{width},"thumbheight":300,
            "descriptionurl":"https://commons.wikimedia.org/wiki/File:A.jpg",
            "extmetadata":{{{metadata}}}}}]}}]}}}}"#
        )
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
            Some(Article {
                summary: summary(Lang::Es, "https://es.wikipedia.org/wiki/Gourette"),
                page_image: None,
            })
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

    // Issue #128: what the Worker stored before the photos has no `photo` member, and is asked
    // again; a summary stored without a photo says so with `null`.
    #[test]
    fn stored_summary_without_its_photo_member_is_asked_again() {
        let before_the_photos = r#"{"title":"Gourette","extract":"x",
            "url":"https://fr.wikipedia.org/wiki/Gourette","lang":"fr"}"#;
        let without_a_photo = r#"{"title":"Gourette","extract":"x",
            "url":"https://fr.wikipedia.org/wiki/Gourette","lang":"fr","photo":null}"#;

        assert_eq!(stored_summary(before_the_photos), None);
        assert_eq!(
            stored_summary(without_a_photo).map(|summary| summary.photo),
            Some(None)
        );
    }

    #[test]
    fn stored_summary_keeps_its_photo_and_one_with_an_unsound_photo_is_asked_again() {
        let mut with_photo = summary(Lang::Fr, "https://fr.wikipedia.org/wiki/Gourette");
        with_photo.photo = Some(gourette_photo());
        let stored = serde_json::to_string(&with_photo).expect("should serialize");

        assert_eq!(stored_summary(&stored), Some(with_photo));
        for unsound in [
            stored.replace("https://upload.wikimedia.org/", "https://evil.example/"),
            stored.replace("https://commons.wikimedia.org/", "javascript:alert(1)//"),
            stored.replace("cc-by-sa-3.0\"", "cc-by-nc-sa-3.0\""),
            stored.replace("\"Myrabella\"", "null"),
            stored.replace("\"width\":500", "\"width\":501"),
            stored.replace(
                "https://creativecommons.org/licenses",
                "https://evil.example/licenses",
            ),
        ] {
            assert_ne!(stored, unsound, "the case should change the answer");
            assert_eq!(stored_summary(&unsound), None, "{unsound}");
        }
    }

    #[test]
    fn answer_names_the_page_image_of_its_article() {
        let read = parse_summary(Lang::Fr, WIKIPEDIA_WITH_PHOTO)
            .expect("should read the answer")
            .expect("should find the article");

        assert_eq!(read.summary.title, "Gourette");
        assert_eq!(read.summary.url, "https://fr.wikipedia.org/wiki/Gourette");
        assert_eq!(read.summary.photo, None, "the photo comes from Commons");
        assert_eq!(
            read.page_image.as_deref(),
            Some("Cirque_de_Gourette_Pic_de_Ger.jpg")
        );
    }

    #[test]
    fn photo_is_read_from_the_answer_of_commons() {
        let photo = parse_photo(COMMONS_GOURETTE).expect("should read the answer");

        assert_eq!(photo, Some(gourette_photo()));
    }

    #[test]
    fn photo_under_a_licence_that_lets_any_site_show_it_is_kept() {
        for (code, name_fr, name_en) in [
            ("cc-by-sa-4.0", "CC BY-SA 4.0", "CC BY-SA 4.0"),
            ("cc-by-sa-3.0-de", "CC BY-SA 3.0 DE", "CC BY-SA 3.0 DE"),
            ("cc-by-2.0", "CC BY 2.0", "CC BY 2.0"),
            ("cc-by-4.0", "CC BY 4.0", "CC BY 4.0"),
            ("cc0", "CC0", "CC0"),
            ("pd", "domaine public", "public domain"),
        ] {
            assert!(Licence::of(code).is_some(), "{code}");
            assert_eq!(Licence::name(code, Lang::Fr).as_deref(), Some(name_fr));
            assert_eq!(Licence::name(code, Lang::En).as_deref(), Some(name_en));
        }
        assert_eq!(
            Licence::name("pd", Lang::Es).as_deref(),
            Some("dominio público")
        );
    }

    #[test]
    fn photo_under_any_other_licence_is_refused() {
        for code in [
            "cc-by-nc-4.0",
            "cc-by-nd-4.0",
            "cc-by-nc-sa-4.0",
            "cc-by-nc-nd-3.0",
            "cc-by-",
            "cc-by-sa-",
            "cc-by-sa",
            "CC BY-SA 4.0",
            "gfdl",
            "fal",
            "attribution",
            "pd-self",
            "",
        ] {
            assert_eq!(Licence::of(code), None, "{code}");
            assert_eq!(Licence::name(code, Lang::Fr), None, "{code}");
            let answer = commons_answer(
                500,
                &format!(r#""Artist":{{"value":"A"}},"License":{{"value":"{code}"}}"#),
            );
            assert_eq!(parse_photo(&answer).expect("should read"), None, "{code}");
        }
        let without_licence = commons_answer(500, r#""Artist":{"value":"A"}"#);
        assert_eq!(parse_photo(&without_licence).expect("should read"), None);
        // The code itself is exact; the answer of Commons is read without its white space.
        assert_eq!(Licence::of("cc-by-sa-4.0 "), None);
    }

    #[test]
    fn photo_without_an_author_is_kept_only_when_its_licence_asks_for_none() {
        for (code, kept) in [
            ("cc-by-sa-4.0", false),
            ("cc-by-2.0", false),
            ("cc0", true),
            ("pd", true),
        ] {
            for artist in ["", r#""Artist":{"value":" <span></span> "},"#] {
                let answer =
                    commons_answer(500, &format!(r#"{artist}"License":{{"value":"{code}"}}"#));

                let photo = parse_photo(&answer).expect("should read");

                assert_eq!(photo.is_some(), kept, "{code} {artist}");
                assert_eq!(photo.and_then(|photo| photo.author), None);
            }
        }
    }

    // The `Artist` of `File:Gourette4.JPG` on 2026-12-23, word for word: Commons assumes the
    // author, and the page does not.
    #[test]
    fn author_commons_could_not_read_is_no_author() {
        let assumed = r#""Artist":{"value":"No machine-readable author provided. <a href=\"//commons.wikimedia.org/wiki/User:Patrick.charpiat\" title=\"User:Patrick.charpiat\">Patrick.charpiat</a> assumed (based on copyright claims)."}"#;

        for (code, kept) in [("cc-by-sa-2.5", false), ("cc0", true)] {
            let answer =
                commons_answer(500, &format!(r#"{assumed},"License":{{"value":"{code}"}}"#));

            let photo = parse_photo(&answer).expect("should read");

            assert_eq!(photo.is_some(), kept, "{code}");
            assert_eq!(photo.and_then(|photo| photo.author), None, "{code}");
        }
    }

    #[test]
    fn photo_needs_a_thumbnail_of_the_width_asked_for() {
        let metadata = r#""License":{"value":"cc0"}"#;
        assert!(
            parse_photo(&commons_answer(500, metadata))
                .expect("should read")
                .is_some()
        );
        // A file narrower than the thumbnail asked for comes back whole, at its own width.
        assert_eq!(
            parse_photo(&commons_answer(330, metadata)).expect("should read"),
            None
        );
    }

    #[test]
    fn file_that_commons_does_not_hold_has_no_photo() {
        let missing = r#"{"batchcomplete":true,"query":{"pages":[
            {"ns":6,"title":"File:Local only.jpg","missing":true}]}}"#;

        assert_eq!(parse_photo(missing).expect("should read"), None);
        assert_eq!(
            parse_photo(r#"{"batchcomplete":true}"#).expect("should read"),
            None
        );
        assert!(parse_photo("<html>not JSON</html>").is_err());
    }

    // The thumbnails were on thumb.wikimedia.org in the answers of 2026-12-23, and the same path
    // answered on upload.wikimedia.org: the page writes the second, the one host the policy
    // allows for a photo.
    #[test]
    fn thumbnail_is_written_on_the_host_the_policy_allows() {
        let path = "2/22/A.jpg/500px-A.jpg";

        assert_eq!(
            thumbnail(&format!(
                "https://thumb.wikimedia.org/wikipedia/commons/thumb/{path}?utm_source=x"
            )),
            Some(format!("{PHOTO_THUMBNAILS}{path}"))
        );
        assert_eq!(
            thumbnail(&format!("{PHOTO_THUMBNAILS}{path}#top")),
            Some(format!("{PHOTO_THUMBNAILS}{path}"))
        );
        for elsewhere in [
            "https://upload.wikimedia.org/wikipedia/commons/2/22/A.jpg",
            "https://upload.wikimedia.org/wikipedia/en/thumb/2/22/A.jpg/500px-A.jpg",
            "http://upload.wikimedia.org/wikipedia/commons/thumb/2/22/A.jpg/500px-A.jpg",
            "https://upload.wikimedia.org.evil.example/wikipedia/commons/thumb/A.jpg",
            "https://evil.example/https://upload.wikimedia.org/wikipedia/commons/thumb/A.jpg",
            "",
        ] {
            assert_eq!(thumbnail(elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn licence_link_goes_to_creative_commons_over_https() {
        assert_eq!(
            licence_deed("http://creativecommons.org/publicdomain/zero/1.0/deed.en").as_deref(),
            Some("https://creativecommons.org/publicdomain/zero/1.0/deed.en")
        );
        assert_eq!(
            licence_deed("https://creativecommons.org/licenses/by/2.0").as_deref(),
            Some("https://creativecommons.org/licenses/by/2.0")
        );
        for elsewhere in [
            "https://creativecommons.org.evil.example/",
            "//creativecommons.org/licenses/by/2.0",
            "javascript:alert(1)",
            "https://en.wikipedia.org/wiki/Public_domain",
        ] {
            assert_eq!(licence_deed(elsewhere), None, "{elsewhere}");
        }
    }

    // The values of `Artist` below are real ones of Commons (2026-12-23), with their markup.
    #[test]
    fn author_is_read_as_plain_text() {
        for (html, text) in [
            (
                r#"<a href="//commons.wikimedia.org/wiki/User:Myrabella" title="User:Myrabella">Myrabella</a>"#,
                "Myrabella",
            ),
            (
                "Kancelaria Sejmu / Krzysztof Kurek",
                "Kancelaria Sejmu / Krzysztof Kurek",
            ),
            (
                r#"<bdi><a href="https://www.wikidata.org/wiki/Q4480964" class="extiw" title="d:Q4480964"><span title="American lithographer">Strobridge &amp; Co. Lith.</span></a></bdi>"#,
                "Strobridge & Co. Lith.",
            ),
            ("<p>One<br>Two</p><p>Three</p>", "One Two Three"),
            (
                "Jos&#233; &#xE9;&nbsp;L\u{2019}H&ocirc;te &",
                "José é L’H&ocirc;te &",
            ),
            ("  spaced\n\tout  ", "spaced out"),
            ("Fa<b>ras</b>", "Faras"),
            ("before <script", "before"),
        ] {
            assert_eq!(plain_text(html), text, "{html}");
        }
    }

    #[test]
    fn long_author_is_shortened_with_an_ellipsis() {
        assert_eq!(shortened("Myrabella", 120), "Myrabella");
        assert_eq!(shortened("abcdef", 4), "abc…");
        assert_eq!(shortened("ab de", 4), "ab…");
        assert_eq!(shortened("éééé", 4), "éééé");
    }
}
