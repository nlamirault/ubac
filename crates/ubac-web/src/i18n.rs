// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The texts of the site, one catalogue per language.
//!
//! A catalogue is a [`Messages`] value: one field per text, written in `i18n/<code>.rs`. The
//! catalogues are Rust constants, so they are part of the binary and of the Worker module, and
//! nothing is read or parsed when a page is written. A text that is missing in one language does
//! not compile, and the tests below refuse an empty text and a placeholder that one language
//! lacks.
//!
//! A text may hold placeholders, written `{name}`: [`fill`] puts the values in. Each language
//! places them where its grammar wants them.
//!
//! To add a language: add its variant to `ubac_core::lang::Lang` (the compiler then asks for
//! its code, its plural rule and its thousands), its file of country names to `data/`, and its
//! catalogue here.
mod en;
mod es;
mod fr;

pub(crate) use ubac_core::lang::Lang;

/// Declares [`Messages`] with one `&'static str` field per key, and the list of its entries.
macro_rules! catalogue {
    ($($key:ident),* $(,)?) => {
        /// The texts of the site in one language. The keys are named after what the text is
        /// for, and grouped by page in the catalogues.
        #[derive(Debug)]
        pub(crate) struct Messages {
            $(pub(crate) $key: &'static str,)*
        }

        impl Messages {
            /// Every text with the name of its key, in the order of the declaration.
            #[cfg(test)]
            pub(crate) fn entries(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($key), self.$key),)*]
            }
        }
    };
}

catalogue! {
    // Shared by the pages.
    language_name, language_switch_label, lang_fr, lang_en, lang_es,
    nav_label, nav_countries, nav_features, nav_about, nav_resorts, nav_map,
    nav_piste_map, nav_week, nav_sources, choose_country, open_map, footer_tagline,
    error_title, error_text, retry, bulletin_today, temperatures, forecast_note,
    stat_highest_ground, stat_resorts, stat_countries, stat_highest_fresh,
    fresh_snow, snow_on_ground,
    sky_sun, sky_clouds, sky_fog, sky_rain, sky_snow, sky_storm,
    monday, tuesday, wednesday, thursday, friday, saturday, sunday,
    monday_short, tuesday_short, wednesday_short, thursday_short, friday_short, saturday_short,
    sunday_short,
    january, february, march, april, may, june, july, august, september, october, november,
    december, first_day_of_month, date_day_month, date_at_time, date_with_year,
    avalanche_before, avalanche_link, avalanche_after,
    avalanche_heading, avalanche_full_link, avalanche_validity, avalanche_validity_utc,
    avalanche_source, danger_low, danger_moderate, danger_considerable, danger_high,
    danger_very_high, danger_not_rated,
    catalogue_overline, map_overline, map_loading,
    map_fullscreen, map_fullscreen_exit, map_two_fingers, map_ctrl_scroll, map_cmd_scroll,
    preview_image_alt,
    // Home page.
    home_title, home_description, home_badge, home_headline, home_headline_em, home_lead,
    see_resort, home_countries_heading, home_countries_text, see_bulletin, coming_title,
    coming_text, features_heading, feature_bulletin_title, feature_bulletin_text,
    feature_map_title, feature_map_text, feature_resort_title, feature_resort_text,
    home_place, home_fresh_expected, home_no_forecast_today, home_deepest,
    country_without_forecast, card_resorts_one, card_resorts_other, card_with_depth,
    // Country page.
    country_title, country_description, country_headline, country_headline_em, country_lead,
    search_label, search_placeholder, see_resorts, measure_label, day_label, resorts_heading,
    temperatures_short, wind, see_resort_and_runs, map_heading, map_click_note, map_unavailable,
    country_place, country_weather, detail_unavailable, detail_no_fresh, detail_fresh,
    detail_no_ground, detail_ground, unit_expected, unit_on_ground, ground_short, fresh_short,
    card_overline, count_one, count_other, sorted_by, no_match, map_note, map_unsupported,
    region_other, region_count_one, region_count_other,
    // Resort page.
    resort_title, resort_title_both, resort_title_short, resort_title_name, resort_description,
    resort_description_both, back_to_country, forecast_around,
    forecast_at_both, at_altitude, same_at_both, fresh_today, max_gust,
    pistes_bottom, pistes_top, pistes_length, lift_count_one, lift_count_other,
    now_overline, piste_map_heading, satellite_view, map_view, view_3d, view_flat,
    basemap_winter, basemap_default, basemap_failed,
    runs_green, runs_blue, runs_red, runs_black, runs_other, lifts,
    runs_shares, runs_share,
    area_heading, official_map, on_skimap, area_note_lead, osm_contributors,
    area_dump_date,
    resort_heading, summary_source, summary_other_language, summary_unavailable,
    // Where the resort is, its photo and the resorts near it (issue #128).
    photo_alt, photo_credit, public_domain, nearby_heading, nearby_note, nearby_left_out,
    week_overline, week_heading, later_note, week_note, week_note_both, forecast_fetched,
    forecast_unavailable,
    day_header, sky, sky_today, max, min, gusts, freezing_level, temperature,
    caption_range, caption_day, caption_none, later_one, later_other,
    strong_wind, strong_wind_notice, days_one, days_other, no_snowfall, snowfall_peak, snowfall,
    week_strong_wind, week_strong_wind_span, week_clear, week_clear_span, week_coming_snow,
    weekdays_two, weekdays_three,
    no_runs, map3d_unsupported, terrain_credit, wikipedia_search,
    // About page.
    about_title, about_description, back_home, about_lead, sources_overline, sources_heading,
    sources_text, licence, tiles_licence, credit, credit_asked, quote_open, quote_close,
    about_open_meteo, about_openskidata_before, about_openskidata_after, about_openstreetmap,
    about_skimap, about_skimap_credit, about_wikipedia, about_wikipedia_credit, about_opensnowmap, about_carto, about_mapterhorn,
    about_mapterhorn_link_before, about_mapterhorn_link, about_maptiler, about_maptiler_logo,
    about_maptoolkit, about_maptoolkit_logo, about_slf_bulletin, about_lauegi, about_eaws_regions,
    // Full map.
    nav_all_map, open_full_map, full_map_title, full_map_description, full_map_heading,
    full_map_note, full_map_lead, near_me, near_me_failed, your_position, close,
    map_marker_label, map_cluster_label, scale_label, scale_zero, scale_range, scale_from,
    // Search page.
    search_button, search_title, search_description, search_heading, search_prompt,
    search_none, search_found_one, search_found_other, search_first, search_results,
    // Snow measured near a station (issue #123): its block on a station page, and its two
    // sources on the About page.
    measured_overline, measured_snow, measured_where, measured_when, measured_source,
    measured_post_note, measured_flat_field_note, measured_field_sensor_note, about_meteo_france,
    about_meteo_france_credit, about_slf, about_slf_credit, about_arpa_lombardia,
}

/// The catalogue of `lang`.
pub(crate) const fn messages(lang: Lang) -> &'static Messages {
    match lang {
        Lang::Fr => &fr::MESSAGES,
        Lang::En => &en::MESSAGES,
        Lang::Es => &es::MESSAGES,
    }
}

/// `template` with each `{name}` replaced by the value `values` gives for that name. A
/// placeholder without a value is left as it is, which the tests of the pages catch: a finished
/// page holds no brace.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut text = String::with_capacity(template.len() + 16);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let (before, tail) = rest.split_at(start);
        text.push_str(before);
        let Some(end) = tail.find('}') else {
            rest = tail;
            break;
        };
        let name = &tail[1..end];
        match values.iter().find(|(key, _)| *key == name) {
            Some((_, value)) => text.push_str(value),
            None => text.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    text.push_str(rest);
    text
}

/// One of two texts by the plural rule of `lang`: `one` for a count the language names in the
/// singular, `other` for the rest.
pub(crate) fn plural<'a>(lang: Lang, count: usize, one: &'a str, other: &'a str) -> &'a str {
    if lang.singular(count) { one } else { other }
}

/// Name of `language` written in `messages`, in the middle of a sentence.
pub(crate) const fn language_in(messages: &Messages, language: Lang) -> &'static str {
    match language {
        Lang::Fr => messages.lang_fr,
        Lang::En => messages.lang_en,
        Lang::Es => messages.lang_es,
    }
}

#[cfg(test)]
mod tests {
    use super::{Lang, fill, messages, plural};
    use std::collections::BTreeSet;

    /// Names of the placeholders of `text`.
    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect()
    }

    // A key that a language lacks does not compile; this is what the compiler cannot see.
    #[test]
    fn every_message_has_a_text_in_every_language() {
        for lang in Lang::ALL {
            for (key, text) in messages(lang).entries() {
                assert!(!text.trim().is_empty(), "{lang}: {key} is empty");
                assert!(
                    !text.contains("TODO") && !text.contains("FIXME"),
                    "{lang}: {key} is not written yet"
                );
            }
        }
    }

    #[test]
    fn every_language_has_the_same_keys_and_the_same_placeholders() {
        let french = messages(Lang::Fr).entries();

        for lang in Lang::ALL {
            let entries = messages(lang).entries();

            assert_eq!(entries.len(), french.len(), "{lang}");
            for ((key, text), (french_key, french_text)) in entries.iter().zip(&french) {
                assert_eq!(key, french_key);
                assert_eq!(
                    placeholders(text),
                    placeholders(french_text),
                    "{lang}: the placeholders of {key} differ from the French ones"
                );
            }
        }
    }

    // Askama escapes what it writes: markup in a message would be shown as text.
    #[test]
    fn no_message_holds_markup() {
        for lang in Lang::ALL {
            for (key, text) in messages(lang).entries() {
                assert!(
                    !text.contains('<') && !text.contains('>') && !text.contains("&amp;"),
                    "{lang}: {key} holds markup"
                );
            }
        }
    }

    // The scripts read their texts from a JSON attribute, and the catalogue names its language.
    #[test]
    fn each_language_names_itself_and_the_others() {
        let own: Vec<&str> = Lang::ALL
            .into_iter()
            .map(|lang| messages(lang).language_name)
            .collect();

        assert_eq!(own, ["Français", "English", "Español"]);
    }

    #[test]
    fn fill_replaces_each_placeholder_by_its_value() {
        assert_eq!(
            fill(
                "{name}, vers {altitude} m",
                &[("name", "Gourette"), ("altitude", "1 800")]
            ),
            "Gourette, vers 1 800 m"
        );
        assert_eq!(fill("{a}{a} {b}", &[("a", "x"), ("b", "{a}")]), "xx {a}");
        assert_eq!(fill("no placeholder", &[("a", "x")]), "no placeholder");
        assert_eq!(fill("{unknown} stays", &[]), "{unknown} stays");
        assert_eq!(fill("open { brace", &[("a", "x")]), "open { brace");
        assert_eq!(fill("", &[]), "");
    }

    #[test]
    fn plural_follows_the_rule_of_the_language() {
        assert_eq!(plural(Lang::Fr, 0, "station", "stations"), "station");
        assert_eq!(plural(Lang::En, 0, "resort", "resorts"), "resorts");
        assert_eq!(plural(Lang::Es, 1, "estación", "estaciones"), "estación");
        assert_eq!(plural(Lang::Es, 2, "estación", "estaciones"), "estaciones");
    }

    /// The files of `web/` a visitor reads: the templates and the scripts.
    const TEMPLATES: [(&str, &str); 15] = [
        ("switch.html", include_str!("../../../web/switch.html")),
        ("index.html", include_str!("../../../web/index.html")),
        ("country.html", include_str!("../../../web/country.html")),
        ("resort.html", include_str!("../../../web/resort.html")),
        ("about.html", include_str!("../../../web/about.html")),
        ("map.html", include_str!("../../../web/map.html")),
        ("head.html", include_str!("../../../web/head.html")),
        ("footer.html", include_str!("../../../web/footer.html")),
        ("error.html", include_str!("../../../web/error.html")),
        ("forecast.html", include_str!("../../../web/forecast.html")),
        (
            "avalanche.html",
            include_str!("../../../web/avalanche.html"),
        ),
        ("tile.html", include_str!("../../../web/tile.html")),
        ("measure.html", include_str!("../../../web/measure.html")),
        ("icons.html", include_str!("../../../web/icons.html")),
        ("sitemap.xml", include_str!("../../../web/sitemap.xml")),
    ];
    const SCRIPTS: [(&str, &str); 4] = [
        ("common.js", include_str!("../../../web/common.js")),
        ("country.js", include_str!("../../../web/country.js")),
        ("station.js", include_str!("../../../web/station.js")),
        ("map.js", include_str!("../../../web/map.js")),
    ];

    /// The words a template may hold itself: the name of the site, units, the names of the
    /// sources and of their licences, and the credits their owners ask for word for word.
    const NAMES: [&str; 58] = [
        "ubac",
        "cm",
        "km",
        "h",
        "Skimap",
        "org",
        "com",
        "www",
        "CARTO",
        "CC",
        "BY",
        "SA",
        "ODbL",
        "MapTiler",
        "Maptoolkit",
        "Openstreetmap",
        "Mapterhorn",
        "Open",
        "Meteo",
        "OpenSkiData",
        "OpenSkiMap",
        "OpenSnowMap",
        "opensnowmap",
        "OpenStreetMap",
        "Weather",
        "data",
        "by",
        "contributors",
        "logo",
        "website",
        "viewport",
        "device",
        // The sources of the snow measured near a station, their licences and their credits.
        "Météo",
        "France",
        "Licence",
        "Ouverte",
        "SLF",
        "WSL",
        "Institute",
        "for",
        "Snow",
        "and",
        "Avalanche",
        "Research",
        "ARPA",
        "Regione",
        "Lombardia",
        // The credits of the avalanche sources, and the name of the shapes of their areas.
        "slf",
        "ch",
        "Lauegi",
        "Centre",
        "de",
        "d",
        "Aran",
        "EAWS",
        // The host of the photo of a resort page, which its credit links to, and the source of
        // its text.
        "Wikimedia",
        "Commons",
        "Wikipedia",
    ];

    /// `text` without what stands between each `open` and the next `close`, a space in its
    /// place.
    fn without(text: &str, open: &str, close: &str) -> String {
        let mut kept = String::new();
        let mut rest = text;
        while let Some((before, after)) = rest.split_once(open) {
            kept.push_str(before);
            kept.push(' ');
            rest = after.split_once(close).map_or("", |(_, tail)| tail);
        }
        kept.push_str(rest);
        kept
    }

    /// The values of the attributes a visitor reads or hears, in `template`.
    fn read_attributes(template: &str) -> String {
        let mut values = String::new();
        for name in [
            " alt=\"",
            " aria-label=\"",
            " placeholder=\"",
            " title=\"",
            " content=\"",
        ] {
            for part in template.split(name).skip(1) {
                values.push_str(part.split('"').next().unwrap_or_default());
                values.push(' ');
            }
        }
        values
    }

    /// The words of `text`: its runs of letters.
    fn words(text: &str) -> impl Iterator<Item = &str> {
        text.split(|c: char| !c.is_alphabetic())
            .filter(|word| !word.is_empty())
    }

    // A text written in a template is read in one language by every visitor: each one is in
    // the catalogue, and a template only places it.
    #[test]
    fn no_template_holds_a_text_of_its_own() {
        for (name, template) in TEMPLATES {
            let placed = without(&without(template, "{%", "%}"), "{{", "}}");
            let read = format!(
                "{} {}",
                without(&placed, "<", ">"),
                read_attributes(&placed)
            );

            for word in words(&read) {
                assert!(
                    NAMES.contains(&word) || VIEWPORT.contains(&word) || CARD.contains(&word),
                    "{name} holds a text of its own: {word}"
                );
            }
        }
    }

    /// The words of the value of the `viewport` meta tag.
    const VIEWPORT: [&str; 6] = ["width", "initial", "scale", "fit", "cover", "device"];

    /// The words of the kind of card a link to the page shows on X, `summary_large_image`: a
    /// value of the protocol, not a text.
    const CARD: [&str; 3] = ["summary", "large", "image"];

    /// The string literals of `script`, its comments left out.
    fn literals(script: &str) -> Vec<String> {
        let code: String = without(script, "/*", "*/")
            .lines()
            .map(|line| {
                let comment = line
                    .match_indices("//")
                    .find(|(at, _)| *at == 0 || line[..*at].ends_with(char::is_whitespace));
                comment.map_or(line, |(at, _)| &line[..at])
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut found = Vec::new();
        let mut open: Option<(char, String)> = None;
        for c in code.chars() {
            match &mut open {
                Some((quote, text)) if c == *quote => {
                    found.push(std::mem::take(text));
                    open = None;
                }
                Some((_, text)) => text.push(c),
                None if matches!(c, '\'' | '"' | '`') => open = Some((c, String::new())),
                None => {}
            }
        }
        found
    }

    // A script writes the texts the page gives it (`data-messages`), in the language of the
    // page: a sentence of its own would be read in one language by every visitor. A sentence
    // is two words or more, or a word with an accent.
    #[test]
    fn no_script_holds_a_sentence_of_its_own() {
        for (name, script) in SCRIPTS {
            for literal in literals(script) {
                let text = without(&literal, "<", ">");
                let sentence = text
                    .split_whitespace()
                    .filter(|word| word.len() >= 3 && word.chars().all(char::is_alphabetic))
                    .count()
                    >= 2;
                let accent = text.chars().any(|c| c.is_alphabetic() && !c.is_ascii());

                assert!(
                    !sentence && !accent,
                    "{name} holds a sentence of its own: {literal}"
                );
            }
            assert!(!script.contains("fr-FR"), "{name} names a language");
        }
    }

    // The server writes the table of the domain, by difficulty then the lifts (`area_rows` in
    // `pages/station.rs`, issue #127): the script of a station page lists no kind of way and
    // writes no length, so the order of the object of labels the page gives it matters nowhere.
    #[test]
    fn station_script_leaves_the_table_of_the_domain_to_the_server() {
        let script = include_str!("../../../web/station.js");

        for written in [
            "ORDRE",
            "#domaine",
            "toLocaleString",
            "' km'",
            "Object.keys(",
        ] {
            assert!(!script.contains(written), "station.js holds {written}");
        }
    }

    // What a script asks the page for is in the catalogue of every language: the page writes
    // the object the scripts read as `T`.
    #[test]
    fn scripts_read_only_the_messages_the_pages_give_them() {
        let given = [
            "count_one",
            "count_other",
            "no_match",
            "map_unsupported",
            "terrain_credit",
            "runs",
            "view_3d",
            "view_flat",
            "satellite_view",
            "map_view",
            "basemap_winter",
            "basemap_default",
            "basemap_failed",
            "map_fullscreen",
            "map_fullscreen_exit",
            "map_two_fingers",
            "map_ctrl_scroll",
            "map_cmd_scroll",
            "map3d_unsupported",
            "map_marker_label",
            "map_cluster_label",
            "near_me_failed",
            "your_position",
        ];
        for (name, script) in SCRIPTS {
            for part in script.split("T.").skip(1) {
                let key: String = part
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                assert!(given.contains(&key.as_str()), "{name} reads T.{key}");
            }
        }
    }
}
