// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! What every page holds whatever it shows: its language, its canonical URL, the same page in
//! the other languages, its preview image and the links of the header and of the footer.
use crate::assets::{PREVIEW_IMAGE_HEIGHT, PREVIEW_IMAGE_PATH, PREVIEW_IMAGE_WIDTH};
use crate::i18n::{Lang, messages};

/// `hreflang` of the address for a visitor whose language is none of the site
/// (developers.google.com/search/docs/specialty/international/localized-versions, read on
/// 2026-12-17: "used when no other language/region matches the user's browser setting").
const X_DEFAULT: &str = "x-default";

/// Path of the map of every station after the language, the one the navigation links to.
pub(super) const MAP_PATH: &str = "/map";

/// Most characters of a page title that search results show whole (issue #127): a title names
/// its place first and the brand last, and a longer one loses its end.
pub(super) const TITLE_MOST_CHARS: usize = 65;

/// The first of `titles`, written from the most to the least detailed, that holds at most
/// [`TITLE_MOST_CHARS`] characters; the last one when none does, which is the shortest.
pub(super) fn fitting_title<const N: usize>(titles: [String; N]) -> String {
    let mut shortest = String::new();
    for title in titles {
        if title.chars().count() <= TITLE_MOST_CHARS {
            return title;
        }
        shortest = title;
    }
    shortest
}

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

/// The image a link to the page shows when it is shared, in `og:image` and the tags after it:
/// one image for the whole site, the mark of the logo (`hack/preview-image.sh`).
#[derive(Debug, PartialEq)]
pub(super) struct PreviewImage {
    /// URL of the image, whole when the origin of the request is known, as the canonical URL.
    pub(super) url: String,
    pub(super) width: u32,
    pub(super) height: u32,
    /// What the image shows, in the language of the page, for `og:image:alt`.
    pub(super) alt: &'static str,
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
    pub(super) image: PreviewImage,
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
            image: PreviewImage {
                url: format!("{origin}{PREVIEW_IMAGE_PATH}"),
                width: PREVIEW_IMAGE_WIDTH,
                height: PREVIEW_IMAGE_HEIGHT,
                alt: messages(lang).preview_image_alt,
            },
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
    use super::{Frame, PreviewImage, TITLE_MOST_CHARS, fitting_title, localized};
    use crate::i18n::{Lang, messages};

    #[test]
    fn every_page_names_the_preview_image_with_its_size_and_its_text() {
        for lang in Lang::ALL {
            let frame = Frame::new(lang, "https://ubac.example", "/about", "/about");

            assert_eq!(
                frame.image,
                PreviewImage {
                    url: "https://ubac.example/ubac-preview.png".to_owned(),
                    width: 1200,
                    height: 630,
                    alt: messages(lang).preview_image_alt,
                },
                "{lang}"
            );
        }
        let without_origin = Frame::new(Lang::Fr, "", "/", "/");
        assert_eq!(
            without_origin.image.url, "/ubac-preview.png",
            "without an origin the URL is a path, as the canonical URL"
        );
    }

    #[test]
    fn title_is_the_most_detailed_one_that_fits() {
        let fits = "a".repeat(TITLE_MOST_CHARS);
        let too_long = format!("{fits}b");

        assert_eq!(
            fitting_title([too_long.clone(), fits.clone(), "short".to_owned()]),
            fits,
            "a title of the limit fits"
        );
        assert_eq!(
            fitting_title(["é".repeat(TITLE_MOST_CHARS), "short".to_owned()]),
            "é".repeat(TITLE_MOST_CHARS),
            "the limit counts characters, not bytes"
        );
        assert_eq!(
            fitting_title([format!("{too_long}c"), too_long.clone()]),
            too_long,
            "when none fits, the last one, the shortest of the list"
        );
    }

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
