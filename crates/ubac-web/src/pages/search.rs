// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The search page: the stations whose name holds the words of a query. The form of the
//! navigation of every page sends its `q` here, so the search needs no script. Nothing in the
//! page comes from another service: the names are those of the embedded station files.
use super::frame::{Frame, localized};
use super::milliers;
use crate::forecast::bulletin_altitude;
use crate::i18n::{Lang, Messages, fill, messages, plural};
use askama::Template;
use ubac_core::stations::{Station, country_name};

/// Path of the search page after the language, the one the search forms send their query to.
pub(super) const SEARCH_PATH: &str = "/search";

/// The most stations a search lists: a query as short as one letter matches most of them.
const MAX_RESULTS: usize = 60;

/// The most characters of a query that are read, the `maxlength` of the search fields.
const MAX_QUERY_CHARS: usize = 64;

/// The value of a hexadecimal digit.
const fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The text a form wrote as `value` in a query string: `+` is a space and `%XX` a byte. A `%`
/// that no two hexadecimal digits follow is kept as it is, and bytes that are not UTF-8 are
/// replaced: the value comes from the visitor and is never refused.
fn decoded(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut text = Vec::with_capacity(bytes.len());
    let mut position = 0;
    while let Some(&byte) = bytes.get(position) {
        let escaped = (byte == b'%')
            .then(|| {
                let high = hex(*bytes.get(position + 1)?)?;
                let low = hex(*bytes.get(position + 2)?)?;
                Some(high * 16 + low)
            })
            .flatten();
        match escaped {
            Some(escaped) => {
                text.push(escaped);
                position += 3;
            }
            None => {
                text.push(if byte == b'+' { b' ' } else { byte });
                position += 1;
            }
        }
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// `text` as a value of a query string: everything but ASCII letters, digits, `-`, `_` and `.`
/// is written `%XX`.
fn encoded(text: &str) -> String {
    let mut value = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.') {
            value.push(char::from(byte));
        } else {
            value.push_str(&format!("%{byte:02X}"));
        }
    }
    value
}

/// The query of a search, read from the query string of its address: the first `q`, without
/// the spaces around it and cut at [`MAX_QUERY_CHARS`]. Empty when there is none.
pub(crate) fn query_of(query_string: Option<&str>) -> String {
    query_string
        .unwrap_or_default()
        .split('&')
        .find_map(|pair| pair.strip_prefix("q="))
        .map(decoded)
        .unwrap_or_default()
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_QUERY_CHARS)
        .collect()
}

/// The unaccented letters of `character` in lowercase, for the Latin letters the names of the
/// stations hold; `None` for what is neither a letter nor a digit.
fn plain(character: char) -> Option<&'static str> {
    Some(match character {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
        'ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ý' | 'ÿ' => "y",
        'æ' => "ae",
        'œ' => "oe",
        'ß' => "ss",
        _ => return None,
    })
}

/// The words of `text` as a search compares them: in lowercase, without accents, and with one
/// space in place of everything that is neither a letter nor a digit. `Saint-Lary` and
/// `saint lary` are the same words, as are `Méribel` and `meribel`. A country page sorts the
/// names of its regions by these words too.
pub(super) fn folded(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    for character in text.chars().flat_map(char::to_lowercase) {
        if let Some(letters) = plain(character) {
            words.push_str(letters);
        } else if character.is_alphanumeric() {
            words.push(character);
        } else if !words.is_empty() && !words.ends_with(' ') {
            words.push(' ');
        }
    }
    words.truncate(words.trim_end().len());
    words
}

/// The stations of `stations` whose name holds every word of `query`, whatever the case and
/// the accents. A name that starts with the query comes first, then a name one of whose words
/// starts with it, then the others; in each group, by name. None for a query without a letter
/// or a digit.
pub(super) fn find<'a>(stations: &'a [Station], query: &str) -> Vec<&'a Station> {
    let query = folded(query);
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, String, &Station)> = stations
        .iter()
        .filter_map(|station| {
            let name = folded(&station.nom);
            if !query.split(' ').all(|word| name.contains(word)) {
                return None;
            }
            let rank = if name.starts_with(&query) {
                0
            } else if name.split(' ').any(|word| word.starts_with(&query)) {
                1
            } else {
                2
            };
            Some((rank, name, station))
        })
        .collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    found.into_iter().map(|(_, _, station)| station).collect()
}

/// A station of the results: its name, its address and where it is.
#[derive(Debug, PartialEq)]
struct Hit<'a> {
    href: String,
    name: &'a str,
    /// Its country and its altitude, as on the card of a country page.
    place: String,
}

/// The search page, placed by `web/search.html`.
#[derive(Debug, Template)]
#[template(path = "search.html")]
pub(super) struct SearchPage<'a> {
    /// The texts of the language of the page.
    t: &'static Messages,
    frame: Frame,
    /// The query, written back in the search field.
    query: &'a str,
    /// What the search found, in a sentence: the heading of the results.
    status: String,
    hits: Vec<Hit<'a>>,
}

impl<'a> SearchPage<'a> {
    /// The page of the search of `query` among `stations`, in `lang`. `origin` starts the
    /// canonical URL, /{lang}/search, the same for every query; empty, the URL is the path
    /// alone. The language switch keeps the query.
    pub(super) fn new(lang: Lang, origin: &str, stations: &'a [Station], query: &'a str) -> Self {
        let t = messages(lang);
        let found = find(stations, query);
        let total = found.len();
        let shown = total.min(MAX_RESULTS);
        let counted = [
            ("count", shown.to_string()),
            ("total", total.to_string()),
            ("query", query.to_owned()),
        ];
        let counted: Vec<(&str, &str)> = counted
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let status = if query.is_empty() {
            t.search_prompt.to_owned()
        } else if total == 0 {
            fill(t.search_none, &counted)
        } else if total > MAX_RESULTS {
            fill(t.search_first, &counted)
        } else {
            let found = plural(lang, total, t.search_found_one, t.search_found_other);
            fill(found, &counted)
        };
        let current = if query.is_empty() {
            SEARCH_PATH.to_owned()
        } else {
            format!("{SEARCH_PATH}?q={}", encoded(query))
        };
        Self {
            t,
            frame: Frame::new(lang, origin, SEARCH_PATH, &current),
            query,
            status,
            hits: found
                .into_iter()
                .take(MAX_RESULTS)
                .map(|station| Hit {
                    href: localized(lang, &format!("/resort/{}", station.slug)),
                    name: &station.nom,
                    place: fill(
                        t.card_overline,
                        &[
                            ("country", country_name(lang, &station.pays)),
                            ("altitude", &milliers(lang, bulletin_altitude(station))),
                        ],
                    ),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_RESULTS, SearchPage, decoded, encoded, find, folded, query_of};
    use crate::i18n::Lang;
    use askama::Template as _;
    use ubac_core::stations::{STATIONS, Station, lire_stations};

    fn stations(names: &[&str]) -> Vec<Station> {
        let listed: Vec<serde_json::Value> = names
            .iter()
            .enumerate()
            .map(|(position, name)| {
                serde_json::json!({
                    "slug": format!("s{position}"), "nom": name, "pays": "FR",
                    "lat": 45.0, "lon": 6.0, "alt": 1800,
                })
            })
            .collect();
        lire_stations(&serde_json::Value::from(listed).to_string())
            .expect("should read the stations")
    }

    fn names<'a>(found: &[&'a Station]) -> Vec<&'a str> {
        found.iter().map(|station| station.nom.as_str()).collect()
    }

    #[test]
    fn query_is_the_first_q_decoded_trimmed_and_cut() {
        assert_eq!(query_of(None), "");
        assert_eq!(query_of(Some("x=1")), "");
        assert_eq!(query_of(Some("q=")), "");
        assert_eq!(
            query_of(Some("x=1&q=+val+d%27is%C3%A8re+&q=b")),
            "val d'isère"
        );
        assert_eq!(
            query_of(Some("q=100%&z")),
            "100%",
            "a % that escapes nothing"
        );
        assert_eq!(query_of(Some("q=a%0Ab")), "ab", "no control character");
        assert_eq!(
            query_of(Some(&format!("q={}", "é".repeat(80))))
                .chars()
                .count(),
            64
        );
    }

    #[test]
    fn value_written_in_a_query_string_is_read_back() {
        for text in ["val d'isère", "a&b=c", "100% + 1", "« »"] {
            assert_eq!(decoded(&encoded(text)), text);
        }
        assert_eq!(encoded("a b&c"), "a%20b%26c");
    }

    #[test]
    fn words_are_compared_without_case_accents_or_punctuation() {
        assert_eq!(folded("Saint-Lary"), "saint lary");
        assert_eq!(folded("  MÉRIBEL — Mottaret  "), "meribel mottaret");
        assert_eq!(folded("L'Alpe d'Huez"), "l alpe d huez");
        assert_eq!(folded("Cœur 2000"), "coeur 2000");
        assert_eq!(folded("—"), "");
    }

    #[test]
    fn stations_are_found_by_every_word_and_the_closest_name_comes_first() {
        let listed = stations(&[
            "Les Saisies",
            "Val Thorens",
            "Orcières",
            "Val d'Isère",
            "Méribel",
            "Le Val d'Arly",
        ]);

        assert_eq!(
            names(&find(&listed, "val")),
            ["Val d'Isère", "Val Thorens", "Le Val d'Arly"]
        );
        assert_eq!(names(&find(&listed, "ISERE val")), ["Val d'Isère"]);
        assert_eq!(names(&find(&listed, "meribel")), ["Méribel"]);
        assert_eq!(names(&find(&listed, "si")), ["Les Saisies"]);
        assert_eq!(names(&find(&listed, "ie")), ["Les Saisies", "Orcières"]);
        assert!(find(&listed, "chamonix").is_empty());
        assert!(find(&listed, "").is_empty());
        assert!(find(&listed, " - ").is_empty(), "a query without a letter");
    }

    #[test]
    fn page_says_what_was_found_and_links_to_each_station() {
        let listed = stations(&["Val Thorens", "Val d'Isère", "Méribel"]);

        let two = SearchPage::new(Lang::Fr, "https://ubac.example", &listed, "val");
        let one = SearchPage::new(Lang::En, "", &listed, "meri");
        let none = SearchPage::new(Lang::Es, "", &listed, "<q>");
        let empty = SearchPage::new(Lang::Fr, "", &listed, "");

        assert_eq!(two.status, "2 stations pour « val »");
        assert_eq!(two.frame.url, "https://ubac.example/fr/search");
        assert_eq!(two.frame.switch[1].href, "/en/search?q=val");
        assert_eq!(two.hits[0].href, "/fr/resort/s1");
        assert_eq!(two.hits[0].place, "France · vers 1\u{202f}800 m");
        assert_eq!(one.status, "1 resort for “meri”");
        assert_eq!(none.status, "Ninguna estación coincide con «<q>».");
        assert!(none.hits.is_empty());
        assert_eq!(
            empty.status,
            "Saisissez le nom d’une station, ou une partie de son nom."
        );
        assert_eq!(empty.frame.switch[1].href, "/en/search");
        let html = none.render().expect("should write the page");
        assert!(
            html.contains("value=\"&#60;q&#62;\""),
            "the query is escaped"
        );
        assert!(
            !html.contains("<q>»"),
            "the query is escaped in the sentence"
        );
        assert!(!html.contains("<ul class=\"resultats\">"));
    }

    #[test]
    fn long_list_is_cut_and_says_so() {
        let page = SearchPage::new(Lang::Fr, "", &STATIONS, "a");

        assert_eq!(page.hits.len(), MAX_RESULTS);
        assert!(page.status.ends_with("Précisez le nom pour en voir moins."));
        let gourette = SearchPage::new(Lang::Fr, "", &STATIONS, "gourette");
        assert_eq!(gourette.hits.len(), 1);
        assert_eq!(gourette.hits[0].href, "/fr/resort/gourette");
    }
}
