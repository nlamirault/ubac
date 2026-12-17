// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What every page holds whatever it shows: its language, its canonical URL, the same page in
//! the other languages and the links of the header and of the footer.
use crate::i18n::{Lang, messages};

/// `hreflang` of the address for a visitor whose language is none of the site
/// (developers.google.com/search/docs/specialty/international/localized-versions, read on
/// 2026-12-17: "used when no other language/region matches the user's browser setting").
const X_DEFAULT: &str = "x-default";

/// Path of the map of every station after the language, the one the navigation links to.
pub(super) const MAP_PATH: &str = "/map";

/// Path of a page in `lang`: `suffix` is the path after the language, `/` for the home page.
pub(crate) fn localized(lang: Lang, suffix: &str) -> String {
    format!("/{lang}{suffix}")
}

/// The same page in another language, for search engines: a `<link rel="alternate">`.
#[derive(Debug, PartialEq)]
pub(super) struct Alternate {
    pub(super) hreflang: &'static str,
    pub(super) href: String,
}

/// A link of the language switch.
#[derive(Debug, PartialEq)]
pub(super) struct SwitchLink {
    pub(super) href: String,
    /// Code of the language, for the `lang` and `hreflang` attributes of the link.
    pub(super) code: &'static str,
    /// Name of the language in that language: `Français`, `English`, `Español`.
    pub(super) label: &'static str,
    pub(super) current: bool,
}

/// The frame of a page, placed by `web/head.html` and `web/footer.html`.
#[derive(Debug, PartialEq)]
pub(super) struct Frame {
    /// Code of the language, for `<html lang>`.
    pub(super) lang: &'static str,
    pub(super) og_locale: &'static str,
    /// Open Graph locales of the other languages.
    pub(super) og_alternates: Vec<&'static str>,
    /// Canonical URL of the page, in its language.
    pub(super) url: String,
    /// The canonical URL in every language, then `x-default`. Google only reads fully-qualified
    /// URLs here: without an origin (no sound `Host`), these are paths, as the canonical URL is.
    pub(super) alternates: Vec<Alternate>,
    pub(super) switch: Vec<SwitchLink>,
    /// Address of the home page in the language.
    pub(super) home: String,
    /// Address of the About page in the language.
    pub(super) about: String,
    /// Address of the map of every station in the language.
    pub(super) map: String,
    /// Address of the search page in the language, where the search form of the navigation
    /// sends its `q`.
    pub(super) search: String,
}

impl Frame {
    /// The frame of a page in `lang` on the site at `origin` (empty: the URLs are paths).
    /// `canonical` and `current` are paths after the language, such as `/country/fr` and
    /// `/country/fr/ground/2`: search engines are sent to the first, and the language switch
    /// keeps the visitor on the second. They differ on the views of a country page only.
    ///
    /// `x-default` is the address of a visitor whose language the site does not speak: `/`,
    /// which redirects by `Accept-Language`, for the home page, and the page in
    /// [`Lang::DEFAULT`] for the others, which is where `/` would have led them.
    pub(super) fn new(lang: Lang, origin: &str, canonical: &str, current: &str) -> Self {
        let mut alternates: Vec<Alternate> = Lang::ALL
            .into_iter()
            .map(|other| Alternate {
                hreflang: other.code(),
                href: format!("{origin}{}", localized(other, canonical)),
            })
            .collect();
        alternates.push(Alternate {
            hreflang: X_DEFAULT,
            href: if canonical == "/" {
                format!("{origin}/")
            } else {
                format!("{origin}{}", localized(Lang::DEFAULT, canonical))
            },
        });
        Self {
            lang: lang.code(),
            og_locale: lang.og_locale(),
            og_alternates: Lang::ALL
                .into_iter()
                .filter(|other| *other != lang)
                .map(Lang::og_locale)
                .collect(),
            url: format!("{origin}{}", localized(lang, canonical)),
            alternates,
            switch: Lang::ALL
                .into_iter()
                .map(|other| SwitchLink {
                    href: localized(other, current),
                    code: other.code(),
                    label: messages(other).language_name,
                    current: other == lang,
                })
                .collect(),
            home: localized(lang, "/"),
            about: localized(lang, "/about"),
            map: localized(lang, MAP_PATH),
            search: localized(lang, super::search::SEARCH_PATH),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Frame, localized};
    use crate::i18n::Lang;

    fn alternates(frame: &Frame) -> Vec<(&str, &str)> {
        frame
            .alternates
            .iter()
            .map(|alternate| (alternate.hreflang, alternate.href.as_str()))
            .collect()
    }

    #[test]
    fn page_path_starts_with_its_language() {
        assert_eq!(localized(Lang::Fr, "/"), "/fr/");
        assert_eq!(localized(Lang::En, "/about"), "/en/about");
        assert_eq!(
            localized(Lang::Es, "/resort/gourette"),
            "/es/resort/gourette"
        );
    }

    #[test]
    fn every_language_lists_itself_the_others_and_the_default() {
        for lang in Lang::ALL {
            let frame = Frame::new(lang, "https://ubac.example", "/about", "/about");

            assert_eq!(
                alternates(&frame),
                [
                    ("fr", "https://ubac.example/fr/about"),
                    ("en", "https://ubac.example/en/about"),
                    ("es", "https://ubac.example/es/about"),
                    ("x-default", "https://ubac.example/fr/about"),
                ],
                "{lang}: the alternates are the same on every version, or they are ignored"
            );
            assert_eq!(frame.url, format!("https://ubac.example/{lang}/about"));
            assert_eq!(frame.lang, lang.code());
            assert_eq!(frame.og_locale, lang.og_locale());
            assert_eq!(frame.og_alternates.len(), 2);
            assert!(!frame.og_alternates.contains(&lang.og_locale()));
        }
    }

    #[test]
    fn home_page_gives_the_redirecting_root_to_the_other_languages() {
        let frame = Frame::new(Lang::Es, "https://ubac.example", "/", "/");

        assert_eq!(
            alternates(&frame)[3],
            ("x-default", "https://ubac.example/")
        );
        assert_eq!(frame.url, "https://ubac.example/es/");
        assert_eq!(
            (frame.home.as_str(), frame.about.as_str()),
            ("/es/", "/es/about")
        );
    }

    #[test]
    fn language_switch_keeps_the_view_and_the_alternates_keep_the_canonical_page() {
        let frame = Frame::new(Lang::En, "", "/country/fr", "/country/fr/ground/2");

        let switch: Vec<(&str, &str, &str, bool)> = frame
            .switch
            .iter()
            .map(|link| (link.code, link.label, link.href.as_str(), link.current))
            .collect();
        assert_eq!(
            switch,
            [
                ("fr", "Français", "/fr/country/fr/ground/2", false),
                ("en", "English", "/en/country/fr/ground/2", true),
                ("es", "Español", "/es/country/fr/ground/2", false),
            ]
        );
        assert_eq!(frame.url, "/en/country/fr");
        assert_eq!(alternates(&frame)[2], ("es", "/es/country/fr"));
    }
}
