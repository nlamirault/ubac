// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The About page: the data sources of the site. Its texts are the ones of the catalogue of its
//! language, placed by `web/about.html`: nothing in it comes from another service.
use super::frame::Frame;
use crate::i18n::{Lang, Messages, messages};
use askama::Template;

/// Path of the About page after the language, the one the footer of every page links to.
pub(super) const ABOUT_PATH: &str = "/about";

/// The About page, placed by `web/about.html`.
#[derive(Debug, Template)]
#[template(path = "about.html")]
pub(super) struct AboutPage {
    /// The texts of the language of the page.
    t: &'static Messages,
    frame: Frame,
}

impl AboutPage {
    /// The About page in `lang` of the site at `origin`, which starts its canonical URL; empty,
    /// the URL is the path alone.
    pub(super) fn new(lang: Lang, origin: &str) -> Self {
        Self {
            t: messages(lang),
            frame: Frame::new(lang, origin, ABOUT_PATH, ABOUT_PATH),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AboutPage;
    use crate::i18n::Lang;

    #[test]
    fn canonical_url_starts_with_the_origin_when_there_is_one() {
        assert_eq!(
            AboutPage::new(Lang::Fr, "https://ubac.example").frame.url,
            "https://ubac.example/fr/about"
        );
        assert_eq!(AboutPage::new(Lang::Es, "").frame.url, "/es/about");
    }
}
