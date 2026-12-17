// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The languages of the site: their codes, what a browser asks for, and the rules that are code
//! and not text (plurals, thousands). The texts themselves are the catalogues of the site.
use core::fmt;
use serde::{Deserialize, Serialize};

/// A language the site is written in. The order of [`Lang::ALL`] is the order of the language
/// switch and of the `hreflang` alternates. In JSON a language is its code, such as `"fr"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    /// French, the language of the site when nothing else matches.
    Fr,
    /// English, written as in Europe: metric units, "piste", day before month.
    En,
    /// Spanish, as written in Spain.
    Es,
}

/// How a language sets the thousands of a whole number apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grouping {
    /// What stands between two groups of three digits.
    pub separator: char,
    /// Number of digits from which the groups are set apart: Spanish writes `1850` and `12.345`.
    pub from_digits: usize,
}

impl Lang {
    /// Every language of the site, the default one first.
    pub const ALL: [Self; 3] = [Self::Fr, Self::En, Self::Es];

    /// The language of an address without one, and of a visitor whose browser asks for none of
    /// [`Lang::ALL`].
    pub const DEFAULT: Self = Self::Fr;

    /// Code of the language: the first segment of the path of a page, the `lang` attribute of the
    /// page, its `hreflang` and the subdomain of its Wikipedia.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
            Self::Es => "es",
        }
    }

    /// The language whose code is `code`, written exactly as [`Lang::code`] writes it: `FR` and
    /// `fr-FR` are no path of the site.
    #[must_use]
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|lang| lang.code() == code)
    }

    /// Open Graph locale of the language, `language_TERRITORY` (ogp.me, read on 2026-12-17).
    #[must_use]
    pub const fn og_locale(self) -> &'static str {
        match self {
            Self::Fr => "fr_FR",
            Self::En => "en_GB",
            Self::Es => "es_ES",
        }
    }

    /// Whether `count` things are named in the singular. French counts zero as one thing
    /// (`0 station`), English and Spanish do not (`0 resorts`), as `Intl.PluralRules` answers for
    /// the three languages (Node.js 26, read on 2026-12-17).
    #[must_use]
    pub const fn singular(self, count: usize) -> bool {
        match self {
            Self::Fr => count <= 1,
            Self::En | Self::Es => count == 1,
        }
    }

    /// How the language writes the thousands, as `toLocaleString` does for `fr-FR`, `en-GB` and
    /// `es-ES` (Node.js 26, read on 2026-12-17): `1 850`, `1,850` and `1850` but `12.345`.
    #[must_use]
    pub const fn grouping(self) -> Grouping {
        match self {
            Self::Fr => Grouping {
                separator: '\u{202f}',
                from_digits: 4,
            },
            Self::En => Grouping {
                separator: ',',
                from_digits: 4,
            },
            Self::Es => Grouping {
                separator: '.',
                from_digits: 5,
            },
        }
    }

    /// What stands between the units and the decimals of a number, as `toLocaleString` writes it
    /// for `fr-FR`, `en-GB` and `es-ES` (Node.js 26, read on 2026-12-17): `28,7`, `28.7` and
    /// `28,7`.
    #[must_use]
    pub const fn decimal_separator(self) -> char {
        match self {
            Self::Fr | Self::Es => ',',
            Self::En => '.',
        }
    }

    /// The language a browser asks for with its `Accept-Language` header: the language of
    /// [`Lang::ALL`] with the highest weight, the first named on a tie, and [`Lang::DEFAULT`]
    /// when none is named. Only the primary subtag counts: `es-AR` is Spanish. A range with a
    /// weight of zero is refused, and `*` names no language.
    #[must_use]
    pub fn from_accept_language(header: &str) -> Self {
        let mut best: Option<(Self, f32)> = None;
        for range in header.split(',') {
            let mut parts = range.split(';');
            let tag = parts.next().unwrap_or_default().trim();
            // The name of a parameter has no case (RFC 9110): `Q=0` refuses a range as `q=0`.
            let weight = parts
                .find_map(|parameter| {
                    let (name, value) = parameter.split_once('=')?;
                    name.trim().eq_ignore_ascii_case("q").then_some(value)
                })
                .map_or(Some(1.0), |weight| weight.trim().parse::<f32>().ok());
            let primary = tag.split('-').next().unwrap_or_default();
            let lang = Self::ALL
                .into_iter()
                .find(|lang| lang.code().eq_ignore_ascii_case(primary));
            let (Some(lang), Some(weight)) = (lang, weight) else {
                continue;
            };
            if weight > 0.0 && weight <= 1.0 && best.is_none_or(|(_, leading)| weight > leading) {
                best = Some((lang, weight));
            }
        }
        best.map_or(Self::DEFAULT, |(lang, _)| lang)
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn code_is_read_back_as_its_language_and_nothing_else_is() {
        for lang in Lang::ALL {
            assert_eq!(Lang::parse(lang.code()), Some(lang));
            assert_eq!(lang.to_string(), lang.code());
        }
        for text in ["", "FR", "fr-FR", "de", "fra", " fr", "en_GB"] {
            assert_eq!(Lang::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn language_is_its_code_in_json() {
        for lang in Lang::ALL {
            let json = serde_json::to_string(&lang).expect("should serialize");

            assert_eq!(json, format!("\"{}\"", lang.code()));
            assert_eq!(
                serde_json::from_str::<Lang>(&json).expect("should read the code"),
                lang
            );
        }
        assert!(serde_json::from_str::<Lang>("\"de\"").is_err());
    }

    #[test]
    fn default_language_is_the_first_one() {
        assert_eq!(Lang::ALL[0], Lang::DEFAULT);
        assert_eq!(Lang::DEFAULT, Lang::Fr);
    }

    #[test]
    fn browser_gets_its_preferred_language_among_the_three() {
        for (header, expected) in [
            ("fr-FR,fr;q=0.9,en;q=0.8", Lang::Fr),
            ("en-US,en;q=0.9", Lang::En),
            ("es", Lang::Es),
            ("es-AR, en;q=0.5", Lang::Es),
            ("de-DE, es;q=0.4, en;q=0.7", Lang::En),
            ("EN-gb", Lang::En),
            ("en;q=0.8, es;q=0.8", Lang::En),
            ("fr;q=0.1, es;q=0.2", Lang::Es),
            ("en;Q=0.1, es;q=0.5", Lang::Es),
            ("en;Q=0, es", Lang::Es),
            ("en ; q = 0.2 , es ; q = 0.3", Lang::Es),
            ("ca, es;q=0.9", Lang::Es),
        ] {
            assert_eq!(Lang::from_accept_language(header), expected, "{header}");
        }
    }

    #[test]
    fn browser_that_asks_for_no_known_language_gets_french() {
        for header in [
            "",
            "*",
            "de",
            "de-CH, it;q=0.8",
            "en;q=0",
            "en;q=abc",
            "en;q=7",
            ";;,,",
            "english",
        ] {
            assert_eq!(Lang::from_accept_language(header), Lang::Fr, "{header:?}");
        }
    }

    #[test]
    fn french_counts_zero_in_the_singular_and_the_others_do_not() {
        assert!(Lang::Fr.singular(0) && Lang::Fr.singular(1) && !Lang::Fr.singular(2));
        for lang in [Lang::En, Lang::Es] {
            assert!(!lang.singular(0) && lang.singular(1) && !lang.singular(2));
        }
    }

    #[test]
    fn open_graph_locales_are_a_language_and_a_territory() {
        for lang in Lang::ALL {
            let (language, territory) = lang
                .og_locale()
                .split_once('_')
                .expect("should hold an underscore");
            assert_eq!(language, lang.code());
            assert!(territory.len() == 2 && territory.chars().all(|c| c.is_ascii_uppercase()));
        }
    }
}
