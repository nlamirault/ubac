// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The HTML pages: the home page, the page of a country, the page of a station and the About
//! page, and the sitemap that lists them for search engines.
//!
//! The server writes a page whole: its head, its figures, its sentences and its lists. Each page
//! has a module that turns the forecasts into the texts of the page (`home`, `country`,
//! `station`) and a template of `web/` that places them. The About page (`about`) has no
//! forecast. Every page exists in each language of the site, under /{lang}/: a template holds no
//! text of its own, it places the texts of the catalogue of the language (`crate::i18n`) and
//! the `frame` every page shares. The templates are compiled into the binary by Askama, which
//! escapes every value it writes: no text reaches a page as markup. The one exception is the
//! structured data of a station page, JSON-LD that a `<script>` element holds as raw text: it is
//! written without the escaping of HTML, and with every `<` escaped for JSON instead (see
//! `station::JsonLd`).
mod about;
mod country;
mod frame;
mod full_map;
mod home;
mod measured;
mod nearby;
mod search;
mod sitemap;
mod station;

use crate::avalanche::{AvalancheView, Danger, page_danger};
use crate::cache::{CACHE_DAY, CACHE_NONE, CACHE_SITE, cached, route_key};
use crate::forecast::{Reponse, StationBulletin, page_bulletins, page_station_bulletin};
use crate::i18n::Lang;
use crate::security::AsksPosition;
use crate::summary::{Summary, page_summary, summary_path};
use crate::upstream::{Upstream, journal};
use askama::Template;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    response::{Html, IntoResponse, Redirect, Response},
};
use futures_util::future::join4;
use ubac_core::stations::{STATIONS, Station, station_par_slug, stations_in_country};

pub(crate) use country::Choice;
pub(crate) use frame::localized;

/// A whole number written in `lang`, its thousands apart as `toLocaleString` sets them.
fn milliers(lang: Lang, n: u32) -> String {
    crate::format::grouped(lang, i64::from(n))
}

/// Why a page cannot be written.
#[derive(Debug)]
pub(crate) enum PageError {
    /// No country, station or day is at this address.
    NotFound,
    /// The template could not be written.
    Render(askama::Error),
}

impl core::fmt::Display for PageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotFound => write!(f, "nothing at this address"),
            Self::Render(error) => write!(f, "page template: {error}"),
        }
    }
}

impl core::error::Error for PageError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::NotFound => None,
            Self::Render(error) => Some(error),
        }
    }
}

impl From<askama::Error> for PageError {
    fn from(error: askama::Error) -> Self {
        Self::Render(error)
    }
}

/// Answer for `page`. A page that holds everything it should may be kept for [`CACHE_SITE`]. A
/// page that is not `complete` lacks a block because another service failed: it is never kept,
/// so the next request asks that service again.
fn page_response(page: Result<String, PageError>, complete: bool) -> Response {
    match page {
        Ok(html) if complete => cached(CACHE_SITE, Html(html)).into_response(),
        Ok(html) => cached(CACHE_NONE, Html(html)).into_response(),
        Err(PageError::NotFound) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => {
            journal(&format!("{error}"));
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// The language a path starts with, or a 404 for a first segment that is no language of the
/// site: `/de/about` is no page.
fn language(segment: &str) -> Result<Lang, StatusCode> {
    Lang::parse(segment).ok_or(StatusCode::NOT_FOUND)
}

/// The root of the site, /: a temporary redirect to the home page in the language the browser
/// asks for with `Accept-Language`, French when it asks for none of the site. It is the only
/// answer that depends on that header, and so the only one that says so with `Vary`. It sets no
/// `Cache-Control`, so it is never stored: the next visitor may read another language.
pub(crate) async fn root(headers: HeaderMap) -> Response {
    let lang = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
        .map_or(Lang::DEFAULT, Lang::from_accept_language);
    let mut response = Redirect::temporary(&localized(lang, "/")).into_response();
    response
        .headers_mut()
        .insert(header::VARY, HeaderValue::from_static("Accept-Language"));
    response
}

/// A language without its last slash, /fr: the home page is /fr/, and the redirect is permanent.
pub(crate) async fn language_root(Path(lang): Path<String>) -> Response {
    match language(&lang) {
        Ok(lang) => cached(CACHE_DAY, Redirect::permanent(&localized(lang, "/"))).into_response(),
        Err(status) => status.into_response(),
    }
}

/// HTML of the home page in `lang`. `origin` starts its canonical URL, /{lang}/; empty, the URL
/// is the path alone. Without `bulletins` (no forecast is stored), the page keeps its frame,
/// shows dashes for the figures and says that the forecast is unavailable.
pub(crate) fn page_accueil(
    lang: Lang,
    origin: &str,
    bulletins: Option<&Reponse<'_>>,
) -> Result<String, PageError> {
    Ok(home::HomePage::new(lang, origin, &STATIONS, bulletins).render()?)
}

/// The home page, /{lang}/: the bulletin of the day of every station. It holds the origin of
/// the request, as a country page does.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn accueil(
    State(upstream): State<Upstream>,
    Path(lang): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let lang = match language(&lang) {
        Ok(lang) => lang,
        Err(status) => return status.into_response(),
    };
    let stations: Vec<&'static Station> = STATIONS.iter().collect();
    let bulletins = page_bulletins(&upstream.forecasts, &stations)
        .await
        .inspect_err(|e| journal(&format!("home page: {e:#}")))
        .ok();
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_response(
        page_accueil(lang, &origin, bulletins.as_ref()),
        bulletins.is_some(),
    )
}

/// HTML of the About page in `lang`: the data sources of the site. `origin` starts the
/// canonical URL, /{lang}/about; empty, the URL is the path alone. The page needs no other
/// service.
pub(crate) fn page_about(lang: Lang, origin: &str) -> Result<String, PageError> {
    Ok(about::AboutPage::new(lang, origin).render()?)
}

/// The About page: /{lang}/about. It calls no other service, so it is always complete and kept
/// as long as the other pages. It holds the origin of the request, as a country page does.
pub(crate) async fn about(Path(lang): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let lang = match language(&lang) {
        Ok(lang) => lang,
        Err(status) => return status.into_response(),
    };
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_response(page_about(lang, &origin), true)
}

/// The search page: /{lang}/search?q=…, the stations whose name holds the words of `q`. It
/// calls no other service, so it is always complete. The query is in the address: a search is
/// a link, and the form that sends it needs no script.
pub(crate) async fn search(Path(lang): Path<String>, uri: Uri, headers: HeaderMap) -> Response {
    let lang = match language(&lang) {
        Ok(lang) => lang,
        Err(status) => return status.into_response(),
    };
    let query = search::query_of(uri.query());
    let origin = origin(&uri, &headers).unwrap_or_default();
    let page = search::SearchPage::new(lang, &origin, &STATIONS, &query).render();
    page_response(page.map_err(PageError::from), true)
}

/// The sitemap of the site in XML, for the site at `origin`: every page in every language, with
/// its alternates (see [`sitemap::Sitemap`]).
pub(crate) fn sitemap_xml(origin: &str) -> Result<String, PageError> {
    Ok(sitemap::Sitemap::new(origin, &STATIONS).render()?)
}

/// The sitemap: /sitemap.xml. A sitemap lists whole URLs only, so it is written for the origin of
/// the request, as the canonical URLs of the pages are; a request without a sound host is a
/// `400`. It reads the catalogue alone, which changes with a deployment only: it is kept a day,
/// as the logos are.
pub(crate) async fn sitemap(uri: Uri, headers: HeaderMap) -> Response {
    let Some(origin) = origin(&uri, &headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match sitemap_xml(&origin) {
        Ok(xml) => cached(
            CACHE_DAY,
            (
                [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
                xml,
            ),
        )
        .into_response(),
        Err(error) => {
            journal(&format!("sitemap: {error}"));
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

/// Tells whether `host` is a plain `host` or `host:port`. It comes from the request, so anything
/// else (user info, path, spaces, markup) is refused before it is written into a page.
fn host_is_sound(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
}

/// Origin of the request, such as `https://ubac.example`, for the absolute URLs of the head:
/// Open Graph only accepts `http://` or `https://` URLs in `og:url`, and Google only reads
/// fully-qualified `hreflang` alternates. On Cloudflare the request URI is absolute and gives
/// the origin. The local server only receives a path and speaks plain HTTP: the origin is then
/// `http://` and the `Host` header. `None` when no sound host is found.
fn origin(uri: &Uri, headers: &HeaderMap) -> Option<String> {
    let (scheme, host) = match (uri.scheme_str(), uri.authority()) {
        (Some(scheme), Some(authority)) => (scheme, authority.as_str()),
        _ => ("http", headers.get(header::HOST)?.to_str().ok()?),
    };
    host_is_sound(host).then(|| format!("{scheme}://{host}"))
}

/// The page of the bulletin of a country in `lang`, if a station at least is in it. The server
/// writes the whole page: the name of the country, the figures of the day and of the measure of
/// `choice`, the list of the stations.
/// `origin` starts the canonical URL, /{lang}/country/{code} in lowercase; empty, the URL is the
/// path alone. Every day and measure of a country names that one canonical URL. Without
/// `bulletins` (no forecast is stored), the page keeps its frame and says that the forecast
/// is unavailable. [`PageError::NotFound`] for a country without a station and for a day the
/// bulletins do not hold.
pub(crate) fn page_pays(
    lang: Lang,
    code: &str,
    origin: &str,
    choice: Choice,
    bulletins: Option<&Reponse<'_>>,
) -> Result<String, PageError> {
    let page = country::CountryPage::new(lang, &STATIONS, code, origin, choice, bulletins)
        .ok_or(PageError::NotFound)?;
    Ok(page.render()?)
}

/// The page of a station in `lang`. Its name, its country and its altitude are known without a
/// network call; the figures of the day and of the week come from `bulletin`, the text from
/// `summary`.
/// `origin` starts the canonical URL, /{lang}/resort/{slug}; empty, the URL is the path alone.
/// Without `bulletin` (no forecast is stored) the page says that the forecast is
/// unavailable, and without `summary` (Wikipedia has no article, or did not answer) that the
/// description is: each block stands without the other.
#[cfg(test)]
pub(crate) fn page_station(
    lang: Lang,
    slug: &str,
    origin: &str,
    bulletin: Option<&StationBulletin>,
    summary: Option<&Summary>,
) -> Result<String, PageError> {
    let station = station_par_slug(slug).ok_or(PageError::NotFound)?;
    station_html(lang, station, origin, bulletin, summary, None, None)
}

/// HTML of the page of `station`. Every value written into it is escaped, in the head (title,
/// description, Open Graph tags, canonical URL) as in the body. The key figures of its domain
/// are those the station holds: no domain file is read. `danger` is the avalanche danger of the
/// day in its area, when a valid rating is stored, and `measured` the snow measured near it, when
/// one of its sensors has a measure young enough.
fn station_html(
    lang: Lang,
    station: &Station,
    origin: &str,
    bulletin: Option<&StationBulletin>,
    summary: Option<&Summary>,
    danger: Option<&Danger>,
    measured: Option<measured::MeasuredSnow>,
) -> Result<String, PageError> {
    // The times of the avalanche bulletin are written on the clock of the forecast.
    let utc_offset =
        bulletin.and_then(|bulletin| bulletin.fetched.map(|fetched| fetched.utc_offset_seconds));
    let avalanche = AvalancheView::new(lang, station, danger, utc_offset);
    let page = station::StationPage::new(lang, station, origin, bulletin, summary);
    Ok(page
        .with_measured(measured)
        .with_avalanche(avalanche)
        .render()?)
}

/// The view of a country page a path names: its language, its country, and the measure and the
/// day when the path holds them.
struct CountryView<'a> {
    lang: &'a str,
    code: &'a str,
    measure: Option<&'a str>,
    day: Option<&'a str>,
}

/// Answer of a country page for the view its path names.
async fn country_response(
    upstream: &Upstream,
    view: CountryView<'_>,
    uri: &Uri,
    headers: &HeaderMap,
) -> Response {
    let Ok(lang) = language(view.lang) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let stations = stations_in_country(view.code);
    let (Some(first), Some((choice, direct))) =
        (stations.first(), Choice::parse(view.measure, view.day))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let lowercase = first.pays.to_ascii_lowercase();
    if !direct {
        // A view has one address: /fr/country/fr/fresh and /fr/country/fr/ground/0 lead to the
        // short one.
        let address = choice.path(lang, &lowercase);
        return cached(CACHE_DAY, Redirect::permanent(&address)).into_response();
    }
    // The page is written from the bulletins the last forecast pass stored, the ones of the
    // home page and of the map: one object holds every station, and the page keeps its own.
    let bulletins = page_bulletins(&upstream.forecasts, &stations)
        .await
        .inspect_err(|e| journal(&format!("country page {lowercase}: {e:#}")))
        .ok();
    let origin = origin(uri, headers).unwrap_or_default();
    page_response(
        page_pays(lang, view.code, &origin, choice, bulletins.as_ref()),
        bulletins.is_some(),
    )
}

/// Bulletin of a country: /{lang}/country/{code}, a two-letter code, whatever its case.
/// The page holds the origin of the request: it may be kept by a cache whose key holds the host,
/// as a browser or a proxy does, and it is never stored in the cache of the Worker.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn pays(
    State(upstream): State<Upstream>,
    Path((lang, code)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = CountryView {
        lang: &lang,
        code: &code,
        measure: None,
        day: None,
    };
    country_response(&upstream, view, &uri, &headers).await
}

/// Bulletin of a country for another measure, today: /{lang}/country/{code}/{measure}, such as
/// /en/country/fr/ground. The measure is in the path and not in a query string: it is a real
/// address, which works without a script. Its name is the same in every language.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn pays_mesure(
    State(upstream): State<Upstream>,
    Path((lang, code, measure)): Path<(String, String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = CountryView {
        lang: &lang,
        code: &code,
        measure: Some(&measure),
        day: None,
    };
    country_response(&upstream, view, &uri, &headers).await
}

/// Bulletin of a country for a measure on another day: /{lang}/country/{code}/{measure}/{day},
/// the day being counted from today, such as /fr/country/fr/fresh/2 for the day after tomorrow.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn pays_jour(
    State(upstream): State<Upstream>,
    Path((lang, code, measure, day)): Path<(String, String, String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = CountryView {
        lang: &lang,
        code: &code,
        measure: Some(&measure),
        day: Some(&day),
    };
    country_response(&upstream, view, &uri, &headers).await
}

/// The map of every station in `lang`, for the measure and the day of `choice`. `origin` starts
/// the canonical URL, /{lang}/map, the same for every view; empty, the URL is the path alone.
/// Without `bulletins` (no forecast is stored) the page says so and still lists every
/// station, with dashes. [`PageError::NotFound`] for a day the bulletins do not hold.
pub(crate) fn page_map(
    lang: Lang,
    origin: &str,
    choice: Choice,
    bulletins: Option<&Reponse<'_>>,
) -> Result<String, PageError> {
    let page = full_map::MapPage::new(lang, &STATIONS, origin, choice, bulletins)
        .ok_or(PageError::NotFound)?;
    Ok(page.render()?)
}

/// The view of the map a path names: its language, and the measure and the day when the path
/// holds them.
struct MapView<'a> {
    lang: &'a str,
    measure: Option<&'a str>,
    day: Option<&'a str>,
}

/// Answer of the map of every station for the view its path names. The page is written from
/// the bulletins of /api/stations, as the home page is: one read of what the last forecast
/// pass stored, and no request to Open-Meteo.
async fn map_response(
    upstream: &Upstream,
    view: MapView<'_>,
    uri: &Uri,
    headers: &HeaderMap,
) -> Response {
    let (Ok(lang), Some((choice, direct))) =
        (language(view.lang), Choice::parse(view.measure, view.day))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !direct {
        // A view has one address, as on a country page: /fr/map/fresh leads to /fr/map.
        let address = localized(lang, &choice.under(frame::MAP_PATH));
        return cached(CACHE_DAY, Redirect::permanent(&address)).into_response();
    }
    let stations: Vec<&'static Station> = STATIONS.iter().collect();
    let bulletins = page_bulletins(&upstream.forecasts, &stations)
        .await
        .inspect_err(|e| journal(&format!("map page: {e:#}")))
        .ok();
    let origin = origin(uri, headers).unwrap_or_default();
    let page = page_map(lang, &origin, choice, bulletins.as_ref());
    let written = page.is_ok();
    let mut response = page_response(page, bulletins.is_some());
    if written {
        // The one page with a "near me" button: its answer alone lets the page ask for the
        // position of the visitor.
        response.extensions_mut().insert(AsksPosition);
    }
    response
}

/// The map of every station: /{lang}/map, fresh snow today.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn full_map(
    State(upstream): State<Upstream>,
    Path(lang): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = MapView {
        lang: &lang,
        measure: None,
        day: None,
    };
    map_response(&upstream, view, &uri, &headers).await
}

/// The map for another measure, today: /{lang}/map/{measure}, such as /en/map/ground. The
/// measure and the day are in the path, in the form of the country pages.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn full_map_measure(
    State(upstream): State<Upstream>,
    Path((lang, measure)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = MapView {
        lang: &lang,
        measure: Some(&measure),
        day: None,
    };
    map_response(&upstream, view, &uri, &headers).await
}

/// The map for a measure on another day: /{lang}/map/{measure}/{day}, the day being counted
/// from today.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn full_map_day(
    State(upstream): State<Upstream>,
    Path((lang, measure, day)): Path<(String, String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let view = MapView {
        lang: &lang,
        measure: Some(&measure),
        day: Some(&day),
    };
    map_response(&upstream, view, &uri, &headers).await
}

/// The page of a station: /{lang}/resort/{slug}.
/// The stored forecast and the stored measures are read and the summary is asked at the same
/// time, and the page is written with what answered. The forecast and the measures are the same
/// in every language; the summary is the one of the language of the page.
#[cfg_attr(target_arch = "wasm32", worker::send)]
pub(crate) async fn fiche(
    State(upstream): State<Upstream>,
    Path((lang, slug)): Path<(String, String)>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let (Ok(lang), Some(station)) = (language(&lang), station_par_slug(&slug)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    // The key figures of the domain are those the station holds (issue #101): the page reads
    // no domain file, so it shows them when the bucket of the domain files does not answer.
    let summary_key = route_key(&uri, &summary_path(&slug, lang));
    let now = crate::avalanche::now();
    let (bulletins, summary, danger, measures) = join4(
        page_station_bulletin(&upstream.forecasts, station),
        page_summary(&upstream, summary_key.as_deref(), lang, station),
        page_danger(&upstream.forecasts, station, now),
        measured::page_measures(&upstream.forecasts),
    )
    .await;
    let bulletins = bulletins
        .inspect_err(|e| journal(&format!("station page {slug}, forecast: {e:#}")))
        .ok();
    // No article is an answer, not a failure: only a failure keeps the page out of the caches,
    // a failure of Commons for the photo as one of Wikipedia for the text.
    let answered = summary
        .as_ref()
        .is_ok_and(|fetched| fetched.as_ref().is_none_or(|fetched| fetched.whole));
    let summary = summary
        .inspect_err(|e| journal(&format!("station page {slug}, summary: {e:#}")))
        .ok()
        .flatten()
        .map(|fetched| fetched.summary);
    // A failed read of the avalanche ratings keeps the page out of the caches, as a missing
    // forecast does; so does a bulletin that ends before the page would leave them.
    let danger = danger
        .inspect_err(|e| journal(&format!("station page {slug}, avalanche: {e}")))
        .ok();
    let rated = danger.is_some();
    let danger = danger.flatten();
    let lasting = danger.is_none_or(|danger| danger.outlasts_the_cache(now));
    // The measures are not needed to keep the page: a station without one is shown as before.
    let measured = measures.and_then(|stored| {
        measured::station_measured_snow(lang, &station.slug, &stored, measured::now())
    });
    let origin = origin(&uri, &headers).unwrap_or_default();
    page_response(
        station_html(
            lang,
            station,
            &origin,
            bulletins.as_ref(),
            summary.as_ref(),
            danger.as_ref(),
            measured,
        ),
        bulletins.is_some() && answered && rated && lasting,
    )
}

/// What the tests read the icons of a page with.
#[cfg(test)]
pub(crate) mod tests_support {
    /// Opening of an icon, up to the name of its symbol.
    const ICON: &str = "<svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-";
    /// What follows the name of the symbol.
    const ICON_END: &str = "\"/></svg>";

    /// Names of the icons `page` draws, in their order.
    pub(crate) fn icon_names(page: &str) -> Vec<String> {
        page.split(ICON)
            .skip(1)
            .filter_map(|rest| Some(rest.split_once(ICON_END)?.0.to_owned()))
            .collect()
    }

    /// Names of the symbols `page` holds.
    pub(crate) fn symbol_names(page: &str) -> Vec<String> {
        page.split("<symbol id=\"i-")
            .skip(1)
            .filter_map(|rest| Some(rest.split_once('"')?.0.to_owned()))
            .collect()
    }

    /// `page` without its icons, to read its words as they follow each other.
    pub(crate) fn without_icons(page: &str) -> String {
        let mut parts = page.split(ICON);
        let mut text = parts.next().unwrap_or_default().to_owned();
        for rest in parts {
            text.push_str(rest.split_once(ICON_END).map_or(rest, |(_, after)| after));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::country::CountryPage;
    use super::home::HomePage;
    use super::tests_support::without_icons;
    use super::{
        Choice, PageError, host_is_sound, milliers, origin, page_about, page_accueil, page_pays,
        page_station, station_html,
    };
    use crate::forecast::tests_support::{
        bulletins_of, day, gourette_bulletin, gourette_detailed_bulletin, station_days,
        three_bulletins,
    };
    use crate::forecast::{Bulletin, Reponse};
    use crate::i18n::Lang;
    use crate::summary::{Photo, Summary};
    use askama::Template as _;
    use axum::http::{HeaderMap, HeaderValue, Uri, header};
    use std::collections::BTreeMap;
    use ubac_core::stations::{Station, stations_in_country};

    /// The bulletins of the recorded answer for the stations of France only, as a country page
    /// receives them.
    fn french_bulletins() -> Reponse<'static> {
        let mut bulletins = three_bulletins();
        bulletins.stations.retain(|b| b.station.pays == "FR");
        bulletins
    }

    /// The page of France for `choice`, with the recorded bulletins.
    fn france(choice: Choice) -> String {
        page_pays(Lang::Fr, "fr", "", choice, Some(&french_bulletins()))
            .expect("should write the page")
    }

    fn summary() -> Summary {
        Summary {
            title: "Gourette".to_owned(),
            extract: "Gourette est une station de sports d'hiver des Pyrénées.".to_owned(),
            url: "https://fr.wikipedia.org/wiki/Gourette".to_owned(),
            lang: Lang::Fr,
            photo: None,
        }
    }

    /// Checks that `page` holds no mark of a template and nothing that is still loading: what
    /// the server sends is the finished page.
    fn assert_finished(page: &str) {
        for mark in ["{{", "}}", "{%", "%}", "__"] {
            assert!(!page.contains(mark), "the page holds {mark}");
        }
        for text in ["Chargement des prévisions", "Recherche sur Wikipédia"] {
            assert!(!page.contains(text), "the page still says: {text}");
        }
    }

    #[test]
    fn page_station_ecrit_le_nom_le_pays_et_l_altitude() {
        let page = page_station(Lang::Fr, "la-pierre-saint-martin", "", None, None)
            .expect("station du fichier");
        assert!(page.contains("<h1 class=\"mot\">La Pierre Saint-Martin</h1>"));
        assert!(page.contains("<title>La Pierre Saint-Martin : neige et météo · Ubac</title>"));
        assert!(page.contains("href=\"/fr/country/fr\">← France : toutes les stations</a>"));
        assert!(
            page.contains(
                "Prévisions en haut (2\u{202f}146 m) et en bas (1\u{202f}522 m) des pistes"
            )
        );
        assert_finished(&page);
    }

    #[test]
    fn page_station_inconnue() {
        assert!(matches!(
            page_station(Lang::Fr, "inconnue", "", None, None),
            Err(PageError::NotFound)
        ));
        assert!(
            matches!(
                page_station(Lang::Fr, "0", "", None, None),
                Err(PageError::NotFound)
            ),
            "une position n'est pas un slug"
        );
    }

    #[test]
    fn page_pays_ecrit_le_nom_sans_egard_a_la_casse() {
        for code in ["es", "ES"] {
            let page = page_pays(Lang::Fr, code, "", Choice::default(), None).expect("pays suivi");
            assert!(
                page.contains("<title>Espagne : bulletin neige des stations de ski · Ubac</title>")
            );
            assert!(page.contains("Espagne : le bulletin neige, <em>jour par jour.</em>"));
            assert_finished(&page);
        }
        assert!(matches!(
            page_pays(Lang::Fr, "xx", "", Choice::default(), None),
            Err(PageError::NotFound)
        ));
    }

    /// Value of the `content` attribute of the first tag that carries `marker`.
    fn head_content<'a>(page: &'a str, marker: &str) -> &'a str {
        let tag = page.split_once(marker).expect("should find the tag").1;
        let value = tag
            .split_once("content=\"")
            .expect("should carry a content attribute")
            .1;
        value.split_once('"').expect("should close the attribute").0
    }

    #[test]
    fn station_pages_have_their_own_title_and_description() {
        let gourette = page_station(Lang::Fr, "gourette", "https://ubac.example", None, None)
            .expect("known station");
        let baqueira = page_station(
            Lang::Fr,
            "baqueira-beret",
            "https://ubac.example",
            None,
            None,
        )
        .expect("known station");

        assert!(gourette.contains(
            "<title>Gourette : neige et météo en haut et en bas des pistes · Ubac</title>"
        ));
        assert!(baqueira.contains("<title>Baqueira Beret : neige et météo · Ubac</title>"));
        assert_eq!(
            head_content(&gourette, "name=\"description\""),
            "Gourette (France) : neige prévue et météo sur 7 jours en haut (2\u{202f}455 m) et \
             en bas (1\u{202f}353 m) des pistes, avec la carte des pistes de la station."
        );
        assert_ne!(
            head_content(&gourette, "name=\"description\""),
            head_content(&baqueira, "name=\"description\""),
            "two stations share a description"
        );
        for page in [&gourette, &baqueira] {
            assert_eq!(
                head_content(page, "property=\"og:description\""),
                head_content(page, "name=\"description\""),
                "og:description differs from the description"
            );
        }
        assert_eq!(
            head_content(&baqueira, "property=\"og:title\""),
            "Baqueira Beret : neige et météo · Ubac"
        );
    }

    #[test]
    fn station_page_points_to_its_canonical_url() {
        let page = page_station(Lang::Fr, "gourette", "https://ubac.example", None, None)
            .expect("known station");

        assert!(
            page.contains(
                "<link rel=\"canonical\" href=\"https://ubac.example/fr/resort/gourette\">"
            )
        );
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "https://ubac.example/fr/resort/gourette"
        );
        assert_eq!(head_content(&page, "property=\"og:type\""), "website");
    }

    #[test]
    fn country_page_has_its_own_head_and_a_lowercase_canonical_url() {
        let origin = "https://ubac.example";
        let spain =
            page_pays(Lang::Fr, "ES", origin, Choice::default(), None).expect("known country");
        let france =
            page_pays(Lang::Fr, "fr", origin, Choice::default(), None).expect("known country");

        assert!(
            spain.contains("<link rel=\"canonical\" href=\"https://ubac.example/fr/country/es\">")
        );
        assert_eq!(
            head_content(&spain, "property=\"og:url\""),
            "https://ubac.example/fr/country/es"
        );
        assert_eq!(
            head_content(&spain, "property=\"og:title\""),
            "Espagne : bulletin neige des stations de ski · Ubac"
        );
        assert!(head_content(&spain, "name=\"description\"").contains("Espagne"));
        assert_ne!(
            head_content(&spain, "name=\"description\""),
            head_content(&france, "name=\"description\""),
            "two countries share a description"
        );
    }

    #[test]
    fn every_view_of_a_country_names_the_one_canonical_url() {
        let bulletins = french_bulletins();
        let default = page_pays(
            Lang::Fr,
            "fr",
            "https://ubac.example",
            Choice::default(),
            Some(&bulletins),
        )
        .expect("should write the page");

        for (measure, day) in [
            (Some("ground"), None),
            (Some("fresh"), Some("3")),
            (Some("ground"), Some("6")),
        ] {
            let (choice, _) = Choice::parse(measure, day).expect("should be a view");

            let page = page_pays(
                Lang::Fr,
                "FR",
                "https://ubac.example",
                choice,
                Some(&bulletins),
            )
            .expect("should write the page");

            assert!(
                page.contains(
                    "<link rel=\"canonical\" href=\"https://ubac.example/fr/country/fr\">"
                ),
                "{measure:?} {day:?}"
            );
            assert_eq!(
                head_content(&page, "property=\"og:url\""),
                "https://ubac.example/fr/country/fr"
            );
            assert_eq!(
                page.split_once("</title>").map(|(head, _)| head),
                default.split_once("</title>").map(|(head, _)| head),
                "the title of a view is the title of its country"
            );
            assert_ne!(page, default, "the view shows the default bulletin");
        }
    }

    /// Values of the attribute `name` in `html`, in the order of the text.
    fn attribute_values<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
        html.split(&format!(" {name}=\""))
            .skip(1)
            .filter_map(|rest| rest.split('"').next())
            .collect()
    }

    /// Text of every `<h3>` of `section`, without its link.
    fn entry_names(section: &str) -> Vec<&str> {
        section
            .split("<h3><a href=\"")
            .skip(1)
            .filter_map(|rest| rest.split_once("\">")?.1.split("</a>").next())
            .collect()
    }

    #[test]
    fn about_page_has_its_own_title_description_and_canonical_url() {
        let about = page_about(Lang::Fr, "https://ubac.example").expect("should write the page");
        let home = page_accueil(Lang::Fr, "", None).expect("should write the page");

        let title = "Ubac : à propos, les sources de données";
        assert!(about.contains(&format!("<title>{title}</title>")));
        assert_eq!(head_content(&about, "property=\"og:title\""), title);
        assert!(about.contains("<h1 class=\"mot\">À propos</h1>"));
        assert_ne!(
            head_content(&about, "name=\"description\""),
            head_content(&home, "name=\"description\""),
            "the About page shares the description of the home page"
        );
        assert_eq!(
            head_content(&about, "property=\"og:description\""),
            head_content(&about, "name=\"description\""),
            "og:description differs from the description"
        );
        assert!(about.contains("<link rel=\"canonical\" href=\"https://ubac.example/fr/about\">"));
        assert_eq!(
            head_content(&about, "property=\"og:url\""),
            "https://ubac.example/fr/about"
        );
        assert_eq!(head_content(&about, "property=\"og:type\""), "website");
        assert_finished(&about);
    }

    // The list is the inventory of the sources the maps, the pistes and the forecasts come from:
    // a source that is added to the site, or dropped from it, changes this test with the page.
    #[test]
    fn about_page_lists_each_data_source_once() {
        let page = page_about(Lang::Fr, "").expect("should write the page");
        let (_, body) = page
            .split_once("<section id=\"sources\"")
            .expect("should hold the data sources");
        let (sources, _) = body
            .split_once("</section>")
            .expect("should close the section");

        assert_eq!(
            entry_names(sources),
            [
                "Open-Meteo",
                "Météo-France",
                "SLF",
                "ARPA Lombardia",
                "OpenSkiData",
                "OpenStreetMap",
                "Skimap.org",
                "Wikipedia",
                "OpenSnowMap",
                "CARTO",
                "Mapterhorn",
                "MapTiler",
                "Maptoolkit",
                "SLF",
                "Lauegi",
                "EAWS",
            ]
        );
        assert!(!page.contains("id=\"outils\""), "the tools are back");
        // Every entry says what it is used for: a name alone is not an entry.
        assert_eq!(
            page.matches("</h3><p>").count(),
            entry_names(&page).len(),
            "an entry has no text"
        );
    }

    #[test]
    fn about_page_links_to_other_sites_over_https_and_loads_nothing_from_them() {
        let page = page_about(Lang::Fr, "https://ubac.example").expect("should write the page");
        let (_, body) = page
            .split_once("<header")
            .expect("should hold a header after its head");

        let links = attribute_values(body, "href");
        let external: Vec<&str> = links
            .iter()
            .copied()
            .filter(|href| !href.starts_with('/') && !href.starts_with('#'))
            .collect();
        assert!(external.len() >= 8, "one link per entry: {external:?}");
        for href in &external {
            assert!(href.starts_with("https://"), "{href} is not an https link");
        }
        // The Content-Security-Policy stays as it is: the page only links to the other sites.
        assert_eq!(attribute_values(&page, "src"), ["/logo.svg"]);
        assert!(!page.contains("<script"), "the About page needs no script");
        for sheet in page.split("<link rel=\"stylesheet\"").skip(1) {
            assert!(sheet.starts_with(" href=\"/style.css\">"), "style sheet");
        }
    }

    #[test]
    fn every_page_links_to_the_about_page_from_its_footer() {
        let pages = [
            page_accueil(Lang::Fr, "", None),
            page_pays(Lang::Fr, "fr", "", Choice::default(), None),
            page_station(Lang::Fr, "gourette", "", None, None),
            page_about(Lang::Fr, ""),
        ];

        for page in pages {
            let page = page.expect("should write the page");
            let (_, footer) = page.split_once("<footer>").expect("should hold a footer");

            assert!(
                footer.contains("<a href=\"/fr/about\">À propos</a>"),
                "a footer lost its link to the About page"
            );
        }
    }

    // The home page credits its sources through the About page, in its footer: it has no
    // section of its own about them.
    #[test]
    fn home_page_has_no_open_data_section() {
        let page = page_accueil(Lang::Fr, "", None).expect("should write the page");

        assert!(!page.contains("open-data"));
        assert!(!page.contains("class=\"ouvert\""));
        assert!(page.contains("<a href=\"/fr/about\">À propos</a></span>"));
    }

    #[test]
    fn home_page_holds_the_figures_of_the_recorded_bulletins() {
        let page =
            page_accueil(Lang::Fr, "", Some(&three_bulletins())).expect("should write the page");

        for text in [
            "<div><b>58 cm</b><span>Hauteur max au sol</span></div>",
            "<div><b>3</b><span>Stations suivies</span></div>",
            "<div><b>2</b><span>Pays</span></div>",
            "<p class=\"jour\">Mardi · Nuages</p>",
            "<div><span>Neige au sol</span><b aria-hidden=\"true\">58<small>cm</small></b></div>",
            "<div><span>Températures</span><b class=\"accent\">1 / 10 °C</b></div>",
            "<p id=\"detail\">Aucune chute de neige attendue. Le plus de neige au sol : \
             Baqueira Beret (Espagne), vers 2\u{202f}600 m. \
             <a href=\"/fr/resort/baqueira-beret\">Voir la fiche ›</a></p>",
            "<span>Baqueira Beret<b>58 cm</b></span><span>Gourette<b>20 cm</b></span>",
            "<span class=\"bis\" aria-hidden=\"true\">Baqueira Beret<b>58 cm</b></span>",
            "<li><a href=\"/fr/country/fr\"><b>France</b><span>2 stations · jusqu’à 20 cm au sol</span>\
             <span class=\"suite\">Voir le bulletin ›</span></a></li>",
            "<li><a href=\"/fr/country/es\"><b>Espagne</b><span>1 station · jusqu’à 58 cm au sol</span>",
        ] {
            assert!(page.contains(text), "the home page lacks: {text}");
        }
        assert_finished(&page);
        assert!(!page.contains("<script"), "the home page needs no script");
        assert!(!page.contains("role=\"alert\""));
    }

    #[test]
    fn home_page_without_a_forecast_keeps_its_frame_and_says_so() {
        let page = page_accueil(Lang::Fr, "", None).expect("should write the page");

        for text in [
            "<div class=\"erreur\"><div role=\"alert\"><p>Prévisions indisponibles</p>\
             <p>Le chargement a échoué. Réessayez dans un instant.</p></div>\
             <a class=\"bouton clair\" href=\"\">Réessayer</a></div>",
            "<div><b>–</b><span>Hauteur max au sol</span></div>",
            "<div><span>Neige au sol</span><b aria-hidden=\"true\">–<small>cm</small></b></div>",
            "<div><span>Températures</span><b class=\"accent\">–</b></div>",
            "<p id=\"detail\"></p>",
            "<div class=\"defile\"></div>",
            "<li><a href=\"/fr/country/fr\"><b>France</b><span>Stations des Pyrénées</span>",
            "<li><a href=\"/fr/country/es\"><b>Espagne</b><span>Stations des Pyrénées</span>",
            "<h2 class=\"grand\">Choisir un pays.</h2>",
        ] {
            assert!(page.contains(text), "the home page lacks: {text}");
        }
        assert!(!page.contains("class=\"jour\""));
        assert_finished(&page);
    }

    #[test]
    fn country_page_holds_the_default_view_of_the_recorded_bulletins() {
        let page = france(Choice::default());

        for text in [
            "<a href=\"/fr/country/fr\" aria-current=\"page\">France</a><a href=\"/fr/country/es\">Espagne</a>",
            "<div><b>20 cm</b><span>Hauteur max au sol</span></div>",
            "<div><b>2</b><span>Stations suivies</span></div>",
            "<div><b>+0 cm</b><span>Neige fraîche max</span></div>",
            "<p class=\"jour\">Mardi · Nuages</p>",
            "<div><span>Neige fraîche</span><b aria-hidden=\"true\">+0<small>cm</small></b></div>",
            "<p id=\"detail\">Aucune chute de neige attendue sur les stations suivies.</p>",
            "<a href=\"/fr/country/fr\" aria-current=\"true\">Neige fraîche</a>\
             <a href=\"/fr/country/fr/ground\">Neige au sol</a>",
            "<a href=\"/fr/country/fr\" aria-current=\"true\"><span>mar. 15</span><b>+0 cm</b></a>\
             <a href=\"/fr/country/fr/fresh/1\"><span>mer. 16</span>",
            "<a href=\"/fr/country/fr/fresh/6\"><span>lun. 21</span>",
            "<span>La Pierre Saint-Martin<b>+0 cm</b></span><span>Gourette<b>+0 cm</b></span>",
            "<p id=\"compte\" role=\"status\" data-sorted=\"neige fraîche, mardi\">\
             2 stations, triées par neige fraîche, mardi</p>",
            "<li data-lat=\"42.958\" data-lon=\"-0.333\" data-valeur=\"+0 cm\">\
             <a class=\"station\" href=\"/fr/resort/gourette\"><div class=\"haut\">\
             <b>+0<small>cm attendus</small></b><span>Nuages</span></div>",
            "<p class=\"surtitre\">France · vers 2\u{202f}455 m</p><h4>Gourette</h4>",
            "<section class=\"region\" id=\"region-fr-64\">\n<h3 class=\"moyen\">\
             <svg class=\"icone\" aria-hidden=\"true\"><use href=\"#i-region\"/></svg>\
             Pyrénées-Atlantiques<span>2 stations</span></h3>",
            "<div><span>Au sol</span><b>20 cm</b></div>",
            "<p>Neige fraîche de chaque station, mardi. Un clic ouvre sa fiche.</p>",
            "<div class=\"carte\" id=\"carte\">Chargement de la carte…</div>",
            "<input id=\"q\" type=\"search\" placeholder=\"Chercher une station…\" \
             autocomplete=\"off\" hidden>",
        ] {
            assert!(page.contains(text), "the country page lacks: {text}");
        }
        assert_eq!(
            page.matches("<li data-lat=").count(),
            2,
            "one card per station"
        );
        assert!(
            page.find("<h4>Gourette</h4>") < page.find("<h4>La Pierre Saint-Martin</h4>"),
            "no snowfall: the deepest snow on the ground comes first"
        );
        assert_finished(&page);
    }

    #[test]
    fn country_page_of_another_measure_and_day_is_another_bulletin() {
        let (choice, _) = Choice::parse(Some("ground"), Some("2")).expect("should be a view");

        let page = france(choice);

        for text in [
            "<p class=\"jour\">Jeudi · ",
            "<a href=\"/fr/country/fr/fresh/2\">Neige fraîche</a>\
             <a href=\"/fr/country/fr/ground/2\" aria-current=\"true\">Neige au sol</a>",
            "<a href=\"/fr/country/fr/ground\"><span>mar. 15</span>",
            "<a href=\"/fr/country/fr/ground/2\" aria-current=\"true\"><span>jeu. 17</span>",
            "<small>cm au sol</small>",
            "<div><span>Fraîche</span><b>+",
            "data-sorted=\"neige au sol, jeudi\"",
            "<p>Neige au sol de chaque station, jeudi. Un clic ouvre sa fiche.</p>",
        ] {
            assert!(page.contains(text), "the country page lacks: {text}");
        }
        assert_eq!(
            page.matches("aria-current=\"true\"").count(),
            4,
            "the measure, the day and the language, in the band and in the footer"
        );
        assert_finished(&page);
    }

    #[test]
    fn country_page_without_a_forecast_keeps_its_frame_and_says_so() {
        let (choice, _) = Choice::parse(Some("ground"), Some("2")).expect("should be a view");

        let page = page_pays(Lang::Fr, "fr", "", choice, None).expect("should write the page");

        for text in [
            "<p>Prévisions indisponibles</p>",
            "<a class=\"bouton clair\" href=\"\">Réessayer</a>",
            "<div><b>–</b><span>Neige fraîche max</span></div>",
            "<div><span>Neige au sol</span><b aria-hidden=\"true\">–<small>cm</small></b></div>",
            "<div id=\"liste\"></div>",
            "<div class=\"carte\" id=\"carte\">Carte indisponible.</div>",
            "<a href=\"/fr/country/fr\" aria-current=\"page\">France</a>",
            "<h2 class=\"grand\">Les stations.</h2>",
        ] {
            assert!(page.contains(text), "the country page lacks: {text}");
        }
        assert_finished(&page);
    }

    #[test]
    fn country_page_of_a_day_without_a_forecast_is_not_found() {
        let stations = stations_in_country("fr");
        let days: Vec<_> = stations.iter().map(|_| day(None, None, None)).collect();
        let short = bulletins_of(&stations, &["2026-12-15", "2026-12-16"], &days);
        let (inside, _) = Choice::parse(Some("ground"), Some("1")).expect("should be a view");
        let (outside, _) = Choice::parse(Some("ground"), Some("2")).expect("should be a view");

        assert!(page_pays(Lang::Fr, "fr", "", inside, Some(&short)).is_ok());
        assert!(matches!(
            page_pays(Lang::Fr, "fr", "", outside, Some(&short)),
            Err(PageError::NotFound)
        ));
    }

    // The answer recorded with the AROME model and the query of the bulletins: a forecast that
    // lacks the snow depth, the days past the range of the model and every new measure.
    #[test]
    fn station_page_holds_the_recorded_forecast_and_the_summary() {
        let page = page_station(
            Lang::Fr,
            "gourette",
            "",
            Some(&gourette_bulletin()),
            Some(&summary()),
        )
        .expect("known station");
        let page = without_icons(&page);

        for text in [
            "<div class=\"tuiles\"><div><span>Neige fraîche du jour</span><b>+0 cm</b></div></div>",
            "<p class=\"note\">Prévision d’un modèle Open-Meteo, pas un relevé.</p>",
            "<caption>Prévisions jour par jour, du mar. 15 au lun. 21</caption>",
            "<thead role=\"rowgroup\"><tr role=\"row\"><th scope=\"col\" role=\"columnheader\">Jour</th>\
             <th scope=\"col\" role=\"columnheader\">Ciel</th>\
             <th scope=\"col\" role=\"columnheader\">Maxi</th>\
             <th scope=\"col\" role=\"columnheader\">Mini</th>\
             <th scope=\"col\" role=\"columnheader\">Neige fraîche</th>\
             <th scope=\"col\" role=\"columnheader\">Vent</th></tr></thead>",
            "<tr role=\"row\"><th scope=\"row\" role=\"rowheader\">mar. 15</th>\
             <td role=\"cell\" data-label=\"Ciel\">Nuages</td>\
             <td role=\"cell\" data-label=\"Maxi\">6 °C</td>\
             <td role=\"cell\" data-label=\"Mini\">0 °C</td>\
             <td role=\"cell\" data-label=\"Neige fraîche\">+0 cm</td>\
             <td role=\"cell\" data-label=\"Vent\">4 km/h</td></tr>",
            "<th scope=\"row\" role=\"rowheader\">lun. 21</th>\
             <td role=\"cell\" data-label=\"Ciel\"></td><td role=\"cell\" data-label=\"Maxi\"></td>",
            "<p lang=\"fr\">Gourette est une station de sports d&#39;hiver des Pyrénées.</p>",
            "<p class=\"note\"><a href=\"https://fr.wikipedia.org/wiki/Gourette\" hreflang=\"fr\">\
             Source : Wikipédia, « Gourette » (CC BY-SA)</a></p>",
            "<div class=\"carte\" id=\"carte\" data-slug=\"gourette\" data-lat=\"42.958\" \
             data-lon=\"-0.333\">Chargement de la carte…</div>",
            "<li><span class=\"point novice\"></span>Vertes</li>",
            "<li><span class=\"point remontee\"></span>Remontées</li>",
            "<ul class=\"domaine\"><li><span class=\"point novice\"></span><span>Vertes</span>\
             <b>4,5 km</b></li><li><span class=\"point easy\"></span><span>Bleues</span>\
             <b>9,9 km</b></li><li><span class=\"point intermediate\"></span><span>Rouges</span>\
             <b>12,8 km</b></li><li><span class=\"point advanced\"></span><span>Noires</span>\
             <b>2,3 km</b></li><li><span class=\"point remontee\"></span><span>Remontées</span>\
             <b>8,3 km</b></li></ul>",
        ] {
            assert!(page.contains(text), "the station page lacks: {text}");
        }
        assert_eq!(page.matches("scope=\"row\"").count(), 7, "one row per day");
        for absent in [
            "–",
            "Neige au sol",
            "En ce moment",
            "Rafale",
            "Isotherme 0\u{a0}°C</th>",
            "class=\"accent\"",
            "<details",
            "Vent fort",
            "role=\"alert\"",
        ] {
            assert!(!page.contains(absent), "the station page holds: {absent}");
        }
        assert_finished(&page);
    }

    // The answer to the station query recorded on 2026-12-16.
    #[test]
    fn station_page_holds_the_detailed_forecast() {
        let page = page_station(
            Lang::Fr,
            "gourette",
            "",
            Some(&gourette_detailed_bulletin()),
            None,
        )
        .expect("known station");
        let page = without_icons(&page);

        for text in [
            "<p class=\"surtitre\">En ce moment</p>\n<div class=\"tuiles calme\">\
             <div><span>Température</span><b>5 °C</b></div>\
             <div><span>Ciel du jour</span><b>Nuages</b></div>\
             <div><span>Rafales</span><b>59 km/h</b></div>\
             <div><span>Isotherme 0\u{a0}°C</span><b>2\u{202f}790 m</b></div></div>",
            "<div><span>Neige au sol</span><b>21 cm</b></div>",
            "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>\
             <div><span>Rafale maximale</span><b>68 km/h</b> \
             <strong class=\"alerte\">Vent fort</strong></div></div>",
            "<p class=\"cumul\"><b>132 cm</b> en 7 jours, dont 47 cm lundi. Vent fort en altitude \
             sur 6 jours (rafales jusqu’à 93 km/h). Neige à partir du mercredi 23, en tendance.</p>",
            "<caption>Prévisions jour par jour, du mer. 16 au mar. 22</caption>",
            "<tr role=\"row\"><th scope=\"row\" role=\"rowheader\">mer. 16</th>\
             <td role=\"cell\" data-label=\"Ciel\">Nuages</td>\
             <td role=\"cell\" data-label=\"Maxi\">8 °C</td>\
             <td role=\"cell\" data-label=\"Mini\">0 °C</td>\
             <td role=\"cell\" data-label=\"Neige fraîche\">+0 cm</td>\
             <td role=\"cell\" data-label=\"Vent\">32 km/h</td>\
             <td role=\"cell\" data-label=\"Rafales\">68 km/h <strong class=\"alerte\">Vent fort</strong></td>\
             <td role=\"cell\" data-label=\"Isotherme 0\u{a0}°C\">3\u{202f}080 m</td></tr>",
            "<tr role=\"row\" class=\"neige\"><th scope=\"row\" role=\"rowheader\">jeu. 17</th>",
            "<td role=\"cell\" data-label=\"Rafales\">47 km/h</td>",
            "<p class=\"note spaced\"><strong class=\"alerte\">Vent fort : rafales de plus de \
             60 km/h. Les remontées du haut du domaine peuvent s’arrêter.</strong></p>",
            "<details class=\"apres\">\n<summary>Jours 8 à 14, moins certains</summary>",
            "<caption>Prévisions jour par jour, du mer. 23 au mar. 29</caption>",
            "<th scope=\"row\" role=\"rowheader\">mar. 29</th>",
            "Prévision d’un modèle Open-Meteo vers 1\u{202f}800 m, pas un relevé.",
        ] {
            assert!(page.contains(text), "the station page lacks: {text}");
        }
        assert_eq!(page.matches("<table").count(), 2);
        assert_eq!(page.matches("<caption>").count(), 2);
        assert_eq!(page.matches("scope=\"row\"").count(), 14, "one row per day");
        assert!(
            !page.contains("<details class=\"apres\" open"),
            "closed at first"
        );
        assert!(!page.contains('–'), "no dash stands for a measure");
        assert!(
            !page.contains("data-label=\"Neige au sol\""),
            "the snow on the ground is today's alone, in the day card (issue #122)"
        );
        assert_finished(&page);
    }

    #[test]
    fn station_page_sets_apart_a_day_with_snowfall_and_says_when_none_is_expected() {
        let snowy = station_days(vec![
            (day(Some(84.6), Some(12.4), Some(73)), None, None),
            (day(Some(90.0), Some(0.2), Some(3)), None, None),
        ]);
        let dry = station_days(vec![(day(Some(84.6), Some(0.0), Some(0)), None, None); 2]);

        let page =
            page_station(Lang::Fr, "gourette", "", Some(&snowy), None).expect("known station");
        let page = without_icons(&page);
        let without =
            page_station(Lang::Fr, "gourette", "", Some(&dry), None).expect("known station");

        for text in [
            "<tr role=\"row\" class=\"neige\"><th scope=\"row\" role=\"rowheader\">mar. 15</th>\
             <td role=\"cell\" data-label=\"Ciel\">Neige</td>",
            "<tr role=\"row\"><th scope=\"row\" role=\"rowheader\">mer. 16</th>",
            "<div><span>Neige au sol</span><b>85 cm</b></div>",
            "<p class=\"cumul\"><b>13 cm</b> en 2 jours, dont 12 cm mardi.</p>",
        ] {
            assert!(page.contains(text), "the station page lacks: {text}");
        }
        assert!(
            without.contains(
                "<p class=\"cumul\">Aucune chute de neige prévue sur 2 jours. Grand beau mardi et \
                 mercredi.</p>"
            ),
            "two days of code 0"
        );
        assert!(!without.contains("class=\"neige\""));
        assert!(!without.contains("<details"), "no day past the week");
    }

    // One block down leaves the other one as it is.
    #[test]
    fn station_page_keeps_each_block_when_the_other_service_fails() {
        let without_forecast =
            page_station(Lang::Fr, "gourette", "", None, Some(&summary())).expect("known station");
        let without_summary =
            page_station(Lang::Fr, "gourette", "", Some(&gourette_bulletin()), None)
                .expect("known station");
        let without_forecast = without_icons(&without_forecast);
        let without_summary = without_icons(&without_summary);

        for text in [
            "<p>Prévisions indisponibles</p>",
            "<div><span>Neige au sol</span><b>– cm</b></div>",
            "<div><span>Rafale maximale</span><b>– km/h</b></div>",
            "<p>Prévisions indisponibles pour le moment.</p>",
            "Source : Wikipédia, « Gourette » (CC BY-SA)",
            "data-lat=\"42.958\"",
        ] {
            assert!(without_forecast.contains(text), "without forecast: {text}");
        }
        for text in [
            "<p>Description indisponible.</p>\n<p class=\"note\"></p>",
            "<div><span>Neige fraîche du jour</span><b>+0 cm</b></div>",
            "<th scope=\"row\" role=\"rowheader\">mar. 15</th>",
        ] {
            assert!(without_summary.contains(text), "without summary: {text}");
        }
        assert!(!without_summary.contains("role=\"alert\""));
        assert!(!without_summary.contains("wikipedia.org"));
        assert_finished(&without_forecast);
        assert_finished(&without_summary);
    }

    const HOSTILE: &str = "Roc <b>\"d'Or\" & Cie</b><script>alert(1)</script>";
    const HOSTILE_ESCAPED: &str = "Roc &#60;b&#62;&#34;d&#39;Or&#34; &#38; Cie&#60;/b&#62;\
                                   &#60;script&#62;alert(1)&#60;/script&#62;";

    fn hostile_station() -> Station {
        Station {
            slug: "roc\"><script>".to_owned(),
            nom: HOSTILE.to_owned(),
            pays: "F\"<".to_owned(),
            lat: 42.0,
            lon: 0.0,
            alt: 1500,
            ski_area: None,
            other_sources: Vec::new(),
            region: Some(HOSTILE.to_owned()),
            km: BTreeMap::new(),
            bottom_m: None,
            top_m: None,
            lifts: None,
            dump_built_at: None,
        }
    }

    /// Checks that nothing of the hostile texts reached `page` as markup or as an attribute.
    fn assert_harmless(page: &str) {
        for raw in [
            "<script>",
            "alert(1)</script>",
            "<b>\"",
            "\"d'Or\"",
            "F\"<",
            "<img src=x",
            "' on",
        ] {
            assert!(!page.contains(raw), "the page holds {raw} raw");
        }
        assert_finished(page);
    }

    #[test]
    fn station_name_with_html_characters_is_escaped() {
        let station = hostile_station();
        let escaped = HOSTILE_ESCAPED;

        let page = station_html(
            Lang::Fr,
            &station,
            "https://ubac.example",
            None,
            None,
            None,
            None,
        )
        .expect("should write the page");

        assert_harmless(&page);
        // The name is too long for any sentence: the title is the name and the brand.
        assert!(page.contains(&format!("<title>{escaped} · Ubac</title>")));
        assert!(page.contains(&format!("<h1 class=\"mot\">{escaped}</h1>")));
        assert_eq!(
            head_content(&page, "property=\"og:title\""),
            format!("{escaped} · Ubac")
        );
        for marker in ["name=\"description\"", "property=\"og:description\""] {
            assert!(
                head_content(&page, marker).starts_with(&format!("{escaped} (F&#34;&#60;)")),
                "{marker} does not carry the escaped name"
            );
        }
        assert!(page.contains("data-slug=\"roc&#34;&#62;&#60;script&#62;\""));
        assert!(page.contains("href=\"/fr/country/f&#34;&#60;\""));
    }

    #[test]
    fn wikipedia_text_with_html_characters_is_escaped() {
        let summary = Summary {
            title: "T » </a><script>alert(1)</script>".to_owned(),
            extract: "<img src=x onerror=alert(1)> & \"quoted\" ' onload='x".to_owned(),
            url: "https://fr.wikipedia.org/wiki/A\"><script>alert(1)</script>".to_owned(),
            lang: Lang::Fr,
            photo: None,
        };

        let page =
            page_station(Lang::Fr, "gourette", "", None, Some(&summary)).expect("known station");

        assert_harmless(&page);
        assert!(page.contains(
            "<p lang=\"fr\">&#60;img src=x onerror=alert(1)&#62; &#38; &#34;quoted&#34; &#39; onload=&#39;x</p>"
        ));
        assert!(page.contains(
            "<a href=\"https://fr.wikipedia.org/wiki/A&#34;&#62;&#60;script&#62;alert(1)\
             &#60;/script&#62;\" hreflang=\"fr\">Source : Wikipédia, « T » &#60;/a&#62;&#60;script&#62;"
        ));
    }

    /// A photo of the summary of Gourette under `licence`, by `author`, with the deed `deed`.
    fn photo(licence: &str, author: Option<&str>, deed: Option<&str>) -> Photo {
        Photo {
            src: "https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/A.jpg/500px-A.jpg"
                .to_owned(),
            width: 500,
            height: 375,
            page: "https://commons.wikimedia.org/wiki/File:A.jpg".to_owned(),
            author: author.map(str::to_owned),
            licence: licence.to_owned(),
            licence_url: deed.map(str::to_owned),
        }
    }

    // Issue #128: the author comes from Commons as HTML, which the server reduces to plain
    // text; the page escapes that text as every value, whatever it holds.
    #[test]
    fn author_of_a_photo_is_escaped() {
        let mut with_photo = summary();
        with_photo.photo = Some(photo(
            "cc-by-4.0",
            Some("<script>alert(1)</script> & \"Ann\""),
            Some("https://creativecommons.org/licenses/by/4.0"),
        ));

        let page =
            page_station(Lang::Fr, "gourette", "", None, Some(&with_photo)).expect("known station");

        assert_harmless(&page);
        assert!(page.contains(
            "Photo : &#60;script&#62;alert(1)&#60;/script&#62; &#38; &#34;Ann&#34;, \
             <a href=\"https://creativecommons.org/licenses/by/4.0\">CC BY 4.0</a>"
        ));
    }

    // A photo in the public domain has no deed and may have no author: the credit names the
    // licence in the language of the page, without a link, and the page of the file.
    #[test]
    fn photo_in_the_public_domain_is_credited_without_an_author_or_a_deed() {
        let mut with_photo = summary();
        with_photo.photo = Some(photo("pd", None, None));

        for (lang, credit) in [
            (Lang::Fr, "Photo : domaine public, "),
            (Lang::En, "Photo: public domain, "),
            (Lang::Es, "Foto: dominio público, "),
        ] {
            let page =
                page_station(lang, "gourette", "", None, Some(&with_photo)).expect("known station");
            let page = without_icons(&page);

            assert!(
                page.contains(&format!(
                    "<figcaption class=\"note\">{credit}\
                     <a href=\"https://commons.wikimedia.org/wiki/File:A.jpg\">Wikimedia Commons</a>\
                     </figcaption>"
                )),
                "{lang}"
            );
            assert!(page.contains("width=\"500\" height=\"375\" loading=\"lazy\""));
        }
    }

    #[test]
    fn station_and_country_names_are_escaped_in_the_home_and_country_pages() {
        let stations = [hostile_station()];
        let listed: Vec<&Station> = stations.iter().collect();
        // The bulletins borrow the stations of the test, as the real ones borrow the file.
        let bulletins = Reponse {
            dates: vec!["2026-12-17".to_owned()],
            stations: listed
                .iter()
                .map(|station| Bulletin {
                    station,
                    jours: vec![day(Some(84.6), Some(12.4), Some(73))],
                })
                .collect(),
        };

        let home = HomePage::new(Lang::Fr, "", &stations, Some(&bulletins))
            .render()
            .expect("should write the page");
        let country = CountryPage::new(
            Lang::Fr,
            &stations,
            "f\"<",
            "http://a\"><script>&",
            Choice::default(),
            Some(&bulletins),
        )
        .expect("should find the country")
        .render()
        .expect("should write the page");

        for page in [&home, &country] {
            assert_harmless(page);
            assert!(
                page.contains(HOSTILE_ESCAPED),
                "the name is not in the page"
            );
        }
        assert!(home.contains(&format!(
            "<p id=\"detail\">Neige fraîche attendue à {HOSTILE_ESCAPED} (F&#34;&#60;), vers"
        )));
        assert!(home.contains("<a href=\"/fr/resort/roc&#34;&#62;&#60;script&#62;\">"));
        assert!(country.contains(&format!("<h4>{HOSTILE_ESCAPED}</h4>")));
        assert!(
            country.contains(&format!(
                "</svg>{HOSTILE_ESCAPED}<span>1 station</span></h3>"
            )),
            "the code of an unknown region is its name, escaped"
        );
        assert!(country.contains(
            "<link rel=\"canonical\" href=\"http://a&#34;&#62;&#60;script&#62;&#38;/fr/country/f&#34;&#60;\">"
        ));
        assert!(
            country
                .contains("<title>F&#34;&#60; : bulletin neige des stations de ski · Ubac</title>")
        );
    }

    #[test]
    fn page_url_is_escaped() {
        let page = page_station(Lang::Fr, "gourette", "http://a\"><script>&", None, None)
            .expect("known station");

        assert!(!page.contains("<script>&"), "the origin is written raw");
        assert_eq!(
            head_content(&page, "property=\"og:url\""),
            "http://a&#34;&#62;&#60;script&#62;&#38;/fr/resort/gourette"
        );
    }

    #[test]
    fn origin_comes_from_an_absolute_uri_or_from_the_host_header() {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("127.0.0.1:3000"));
        let absolute = Uri::from_static("https://ubac.example/fr/resort/gourette");
        let path = Uri::from_static("/fr/resort/gourette");

        assert_eq!(
            origin(&absolute, &headers).as_deref(),
            Some("https://ubac.example"),
            "the absolute URI wins over the Host header"
        );
        assert_eq!(
            origin(&path, &headers).as_deref(),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(origin(&path, &HeaderMap::new()), None, "no Host header");
    }

    #[test]
    fn origin_refuses_an_unsound_host() {
        let path = Uri::from_static("/");
        for host in [
            "",
            "a b",
            "a/b",
            "user@host",
            "a\"><script>",
            "a?b",
            "é.example",
        ] {
            let mut headers = HeaderMap::new();
            if let Ok(value) = HeaderValue::from_str(host) {
                headers.insert(header::HOST, value);
            }

            assert_eq!(origin(&path, &headers), None, "host {host:?}");
            assert!(!host_is_sound(host), "host {host:?}");
        }
        for host in ["ubac.example", "localhost:3000", "[::1]:3000"] {
            assert!(host_is_sound(host), "host {host:?}");
        }
    }

    #[test]
    fn milliers_separe_par_une_espace_fine() {
        assert_eq!(milliers(Lang::Fr, 950), "950");
        assert_eq!(milliers(Lang::Fr, 2000), "2\u{202f}000");
        assert_eq!(milliers(Lang::Fr, 1850), "1\u{202f}850");
    }
}
