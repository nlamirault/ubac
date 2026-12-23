// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The sitemap of the site, /sitemap.xml (issue #127): every page a search engine may index, in
//! every language, each with the same alternates as the head of the page.
//!
//! The sitemap reads the catalogue the router reads, and nothing else: no stored forecast, no
//! other service. Every page it lists answers whatever the last forecast pass stored, since a
//! page without its forecast keeps its frame and says that the forecast is unavailable.
use super::about::ABOUT_PATH;
use super::country::Choice;
use super::frame::{Alternate, Frame, MAP_PATH};
use super::home::country_codes;
use super::station::station_path;
use crate::i18n::Lang;
use askama::Template;
use ubac_core::stations::Station;

/// Canonical paths after the language of every page a search engine may index, from the
/// catalogue `stations`: the home page, the About page, the map, the page of each country and
/// the page of each station, each the path its own page names as canonical. The search page
/// (`noindex`) and the views of a country or of the map, whose canonical URL is their page, are
/// left out.
fn canonical_paths(stations: &[Station]) -> Vec<String> {
    let mut paths = vec!["/".to_owned(), ABOUT_PATH.to_owned(), MAP_PATH.to_owned()];
    paths.extend(
        country_codes(stations)
            .into_iter()
            .map(|code| Choice::default().suffix(&code.to_ascii_lowercase())),
    );
    paths.extend(stations.iter().map(|station| station_path(&station.slug)));
    paths
}

/// A page of the sitemap, in every language: the alternates its head gives.
#[derive(Debug)]
struct Page {
    /// The alternates of the page, built by [`Frame`] as the head of the page writes them: the
    /// URL of the page in each language, then the `x-default` one.
    alternates: Vec<Alternate>,
}

impl Page {
    /// The URL of the page in each language, each one an entry of the sitemap: the alternates but
    /// `x-default`, which names one of them or the home page that redirects.
    fn urls(&self) -> impl Iterator<Item = &str> {
        self.alternates
            .iter()
            .filter(|alternate| {
                Lang::ALL
                    .iter()
                    .any(|lang| lang.code() == alternate.hreflang)
            })
            .map(|alternate| alternate.href.as_str())
    }
}

/// The sitemap, placed by `web/sitemap.xml`.
#[derive(Debug, Template)]
#[template(path = "sitemap.xml")]
pub(super) struct Sitemap {
    pages: Vec<Page>,
}

impl Sitemap {
    /// The sitemap of the pages of `stations` on the site at `origin`, such as
    /// `https://ubac.example`: a sitemap lists whole URLs only. A page gives the same
    /// alternates in every language, so one frame a page is enough: its URL in a language is the
    /// `<loc>` of an entry, and the alternates are the `xhtml:link` of each.
    pub(super) fn new(origin: &str, stations: &[Station]) -> Self {
        let pages = canonical_paths(stations)
            .iter()
            .map(|path| Page {
                alternates: Frame::new(Lang::DEFAULT, origin, path, path).alternates,
            })
            .collect();
        Self { pages }
    }
}

#[cfg(test)]
mod tests {
    use super::{Sitemap, canonical_paths};
    use crate::i18n::Lang;
    use crate::pages::frame::Frame;
    use askama::Template as _;
    use ubac_core::stations::{Station, lire_stations};

    /// Two stations in two countries, written as the catalogue writes them.
    fn two_stations() -> Vec<Station> {
        lire_stations(
            r#"[
                {"slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.96, "lon": -0.33, "alt": 1400},
                {"slug": "baqueira-beret", "nom": "Baqueira Beret", "pays": "ES", "lat": 42.7, "lon": 0.93, "alt": 1500}
            ]"#,
        )
        .expect("should read the stations")
    }

    #[test]
    fn sitemap_lists_the_home_page_about_map_countries_and_stations() {
        let paths = canonical_paths(&two_stations());

        assert_eq!(
            paths,
            [
                "/",
                "/about",
                "/map",
                "/country/fr",
                "/country/es",
                "/resort/gourette",
                "/resort/baqueira-beret",
            ]
        );
    }

    // The sitemap reads one frame a page: each language of a page has the URL and the
    // alternates its own frame gives it.
    #[test]
    fn every_language_of_a_page_has_the_url_and_the_alternates_of_its_own_head() {
        let origin = "https://ubac.example";
        let sitemap = Sitemap::new(origin, &two_stations());

        for (page, path) in sitemap.pages.iter().zip(canonical_paths(&two_stations())) {
            let urls: Vec<&str> = page.urls().collect();
            assert_eq!(urls.len(), Lang::ALL.len(), "{path}");
            for (lang, url) in Lang::ALL.into_iter().zip(urls) {
                let frame = Frame::new(lang, origin, &path, &path);

                assert_eq!(url, frame.url, "{lang} {path}");
                assert_eq!(page.alternates, frame.alternates, "{lang} {path}");
            }
        }
    }

    #[test]
    fn each_page_is_listed_in_every_language_with_its_alternates() {
        let xml = Sitemap::new("https://ubac.example", &two_stations())
            .render()
            .expect("should write the sitemap");

        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset "));
        assert!(xml.contains(
            "<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" \
             xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">"
        ));
        assert_eq!(
            xml.matches("<url>").count(),
            7 * 3,
            "seven pages, three languages"
        );
        let alternates = "<xhtml:link rel=\"alternate\" hreflang=\"fr\" \
             href=\"https://ubac.example/fr/resort/gourette\"/>\
             <xhtml:link rel=\"alternate\" hreflang=\"en\" \
             href=\"https://ubac.example/en/resort/gourette\"/>\
             <xhtml:link rel=\"alternate\" hreflang=\"es\" \
             href=\"https://ubac.example/es/resort/gourette\"/>\
             <xhtml:link rel=\"alternate\" hreflang=\"x-default\" \
             href=\"https://ubac.example/fr/resort/gourette\"/>";
        for lang in ["fr", "en", "es"] {
            let entry = format!(
                "<url><loc>https://ubac.example/{lang}/resort/gourette</loc>{alternates}</url>"
            );
            assert!(xml.contains(&entry), "{lang}: lacks {entry}");
        }
        assert!(
            xml.contains(
                "<url><loc>https://ubac.example/es/</loc>\
                 <xhtml:link rel=\"alternate\" hreflang=\"fr\" href=\"https://ubac.example/fr/\"/>"
            ),
            "the home page in Spanish"
        );
        assert!(
            xml.contains(
                "<xhtml:link rel=\"alternate\" hreflang=\"x-default\" \
                 href=\"https://ubac.example/\"/></url>"
            ),
            "the home page sends a visitor of another language to the redirecting root"
        );
        assert!(xml.ends_with("</urlset>"));
    }
}
