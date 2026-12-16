// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The About page: the data sources of the site. Its texts are
//! the ones of `web/a-propos.html`: nothing in it comes from another service.
use askama::Template;

/// Path of the About page, the one the footer of every page links to.
pub(super) const ABOUT_PATH: &str = "/a-propos";

/// The About page, placed by `web/a-propos.html`.
#[derive(Debug, Template)]
#[template(path = "a-propos.html")]
pub(super) struct AboutPage {
    /// Canonical URL of the page.
    url: String,
}

impl AboutPage {
    /// The About page of the site at `origin`, which starts its canonical URL; empty, the URL
    /// is the path alone.
    pub(super) fn new(origin: &str) -> Self {
        Self {
            url: format!("{origin}{ABOUT_PATH}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AboutPage;

    #[test]
    fn canonical_url_starts_with_the_origin_when_there_is_one() {
        assert_eq!(
            AboutPage::new("https://ubac.example").url,
            "https://ubac.example/a-propos"
        );
        assert_eq!(AboutPage::new("").url, "/a-propos");
    }
}
