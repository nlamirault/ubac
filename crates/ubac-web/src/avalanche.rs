// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The avalanche danger level of the day on the page of a station (issue #124).
//!
//! The area of the station is read from `data/avalanche-areas.json`, embedded at compile time;
//! its level from the ratings the avalanche pass stored next to the forecasts, one read. A page
//! fetches no bulletin and computes no area. A rating is shown only while its bulletin is valid:
//! the page is written with the time it is served at.
use crate::forecast::{ForecastFileError, ForecastFiles};
use crate::format::date_time;
use crate::i18n::{Lang, fill, messages};
use ubac_avalanche::areas::{Area, area_of};
use ubac_avalanche::{Level, Ratings, RegionRating, Source};
use ubac_core::stations::Station;
use ubac_core::status::Timestamp;

/// The avalanche danger of the day at a station: the rating of its area, valid now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Danger {
    /// The service that rates the area.
    pub(crate) source: Source,
    /// The EAWS micro-region of the station.
    pub(crate) area: Area,
    /// Its rating in the bulletin valid now; a `level` of `None` is "not rated".
    pub(crate) rating: RegionRating,
}

/// How long a complete page may be kept, in milliseconds: the `max-age` of
/// [`crate::cache::CACHE_SITE`].
const PAGE_KEPT_MS: u64 = 300_000;

impl Danger {
    /// Whether the rating stays valid as long as a page written at `now` may be kept. The page
    /// of a bulletin that ends sooner is not kept, so that no cache shows it past its validity.
    pub(crate) const fn outlasts_the_cache(&self, now: Timestamp) -> bool {
        now.0.saturating_add(PAGE_KEPT_MS) <= self.rating.valid_until.0
    }
}

/// The time it is, read once per page: in a Worker, `Date.now()`, the time of the last I/O.
#[cfg(target_arch = "wasm32")]
pub(crate) fn now() -> Timestamp {
    Timestamp(worker::Date::now().as_millis())
}

/// The time it is, read once per page.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn now() -> Timestamp {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Timestamp(u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX))
}

/// The source that rates the area of `station`, and the area: `None` for a station that lies
/// in no area a source of the site rates. Read from the embedded areas, without I/O.
fn rated_area(station: &Station) -> Option<(Source, Area)> {
    let area = area_of(&station.slug)?;
    Some((Source::of_region(area.region)?, area))
}

/// Why the stored ratings of a source could not be read.
#[derive(Debug)]
pub(crate) enum RatingsError {
    /// The place they are kept in did not answer.
    Files(ForecastFileError),
    /// What is stored under this key is not ratings this version of the site reads, as after a
    /// deployment that changes the stored format and before the next pass.
    Unreadable(String),
}

impl core::fmt::Display for RatingsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Files(error) => write!(f, "{error}"),
            Self::Unreadable(key) => write!(f, "{key}: not ratings this version reads"),
        }
    }
}

/// The danger at `station` at `now`, read from the ratings stored in `files`: one read, only for
/// a station whose area a source rates. `None` when no source rates its area, when nothing is
/// stored yet, or when nothing stored is valid now: the page shows no level.
///
/// # Errors
///
/// [`RatingsError`] when the store does not answer or holds what this version cannot read: the
/// page shows no level and is not kept, as a page that lacks its forecast.
pub(crate) async fn page_danger(
    files: &ForecastFiles,
    station: &Station,
    now: Timestamp,
) -> Result<Option<Danger>, RatingsError> {
    let Some((source, area)) = rated_area(station) else {
        return Ok(None);
    };
    let key = source.key();
    let Some(text) = files.read(&key).await.map_err(RatingsError::Files)? else {
        return Ok(None);
    };
    let ratings = Ratings::read(&text).ok_or(RatingsError::Unreadable(key))?;
    Ok(ratings.reading(area.region, now).map(|rating| Danger {
        source,
        area,
        rating,
    }))
}

/// What the avalanche block of a station page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct AvalancheView {
    /// The level of the day, `None` when no valid rating is stored for the area.
    pub(crate) danger: Option<DangerView>,
    /// The page of the full bulletin of the service that rates the area, whether a level is
    /// shown or not. `None` for a station no source of the site rates: the page then sends the
    /// reader to the bulletins of Météo-France.
    pub(crate) bulletin: Option<&'static str>,
}

impl AvalancheView {
    /// The block of the page of `station` in `lang`, with `danger` when there is one. The times
    /// are written on the clock of the station when `utc_offset_seconds` is known, the offset of
    /// its forecast; in UTC otherwise, and said so.
    pub(crate) fn new(
        lang: Lang,
        station: &Station,
        danger: Option<&Danger>,
        utc_offset_seconds: Option<i32>,
    ) -> Self {
        Self {
            danger: danger.map(|danger| DangerView::new(lang, danger, utc_offset_seconds)),
            bulletin: rated_area(station).map(|(source, _)| source.bulletin_page(lang)),
        }
    }
}

/// The danger as the page writes it, in its language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DangerView {
    /// The class of the swatch of the level, `danger-1` to `danger-5`, or `danger-none`.
    pub(crate) class: &'static str,
    /// The number of the level, from 1 to 5; `None` when the area is not rated.
    pub(crate) figure: Option<u8>,
    /// The word of the level on the scale, or "not rated".
    pub(crate) word: &'static str,
    /// The name of the area.
    pub(crate) area: &'static str,
    /// When the bulletin was published and until when it is valid. `None` when a time cannot be
    /// written.
    pub(crate) validity: Option<String>,
    /// The credit its licence asks: the name of the service, and its link.
    pub(crate) publisher: &'static str,
    pub(crate) home: &'static str,
}

impl DangerView {
    /// The view of `danger` in `lang`, its times written with `utc_offset_seconds`, or in UTC.
    fn new(lang: Lang, danger: &Danger, utc_offset_seconds: Option<i32>) -> Self {
        let t = messages(lang);
        let level = danger.rating.level;
        Self {
            class: level.map_or("danger-none", swatch),
            figure: level.map(Level::number),
            word: level.map_or(t.danger_not_rated, |level| word(lang, level)),
            area: danger.area.names.get(lang),
            validity: validity(lang, &danger.rating, utc_offset_seconds),
            publisher: danger.source.publisher(),
            home: danger.source.home(),
        }
    }
}

/// The class of the swatch of `level`.
const fn swatch(level: Level) -> &'static str {
    match level {
        Level::Low => "danger-1",
        Level::Moderate => "danger-2",
        Level::Considerable => "danger-3",
        Level::High => "danger-4",
        Level::VeryHigh => "danger-5",
    }
}

/// The word of `level` on the scale, in `lang`.
const fn word(lang: Lang, level: Level) -> &'static str {
    let t = messages(lang);
    match level {
        Level::Low => t.danger_low,
        Level::Moderate => t.danger_moderate,
        Level::Considerable => t.danger_considerable,
        Level::High => t.danger_high,
        Level::VeryHigh => t.danger_very_high,
    }
}

/// The sentence that dates the bulletin of `rating`, in `lang`.
fn validity(lang: Lang, rating: &RegionRating, utc_offset_seconds: Option<i32>) -> Option<String> {
    let t = messages(lang);
    let (sentence, offset) = match utc_offset_seconds {
        Some(offset) => (t.avalanche_validity, offset),
        None => (t.avalanche_validity_utc, 0),
    };
    let published = date_time(lang, rating.published, offset)?;
    let until = date_time(lang, rating.valid_until, offset)?;
    Some(fill(
        sentence,
        &[("published", &published), ("until", &until)],
    ))
}

#[cfg(test)]
mod tests {
    use super::{AvalancheView, Danger, DangerView, PAGE_KEPT_MS, RatingsError, page_danger};
    use crate::cache::CACHE_SITE;
    use crate::forecast::ForecastFiles;
    use crate::i18n::Lang;
    use std::collections::{BTreeMap, HashMap};
    use std::sync::Arc;
    use ubac_avalanche::areas::area_of;
    use ubac_avalanche::{Level, RATINGS_VERSION, Ratings, RegionRating, Source};
    use ubac_core::stations::station_par_slug;
    use ubac_core::status::Timestamp;

    /// 2026-12-23T07:00:00Z, 12:00:00Z and 16:00:00Z.
    const MORNING: Timestamp = Timestamp(1_798_009_200_000);
    const NOON: Timestamp = Timestamp(1_798_027_200_000);
    const AFTERNOON: Timestamp = Timestamp(1_798_041_600_000);

    fn rating(level: Option<Level>) -> RegionRating {
        RegionRating {
            level,
            published: MORNING,
            valid_from: MORNING,
            valid_until: AFTERNOON,
        }
    }

    /// Files that hold the ratings of the SLF given.
    fn slf_files(regions: &[(&str, RegionRating)]) -> ForecastFiles {
        let ratings = Ratings {
            version: RATINGS_VERSION,
            fetched_at: MORNING,
            regions: regions
                .iter()
                .map(|(region, rating)| ((*region).to_owned(), *rating))
                .collect::<BTreeMap<_, _>>(),
        };
        let text = ratings.to_json().expect("should write the ratings");
        ForecastFiles::Memory(Arc::new(HashMap::from([(Source::Slf.key(), text)])))
    }

    fn lenzerheide() -> &'static ubac_core::stations::Station {
        station_par_slug("arosa-lenzerheide").expect("should be a station")
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = core::pin::pin!(future);
        let mut context = core::task::Context::from_waker(core::task::Waker::noop());
        loop {
            if let core::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
                return output;
            }
        }
    }

    #[test]
    fn the_page_reads_the_rating_of_the_area_of_its_station() {
        let files = slf_files(&[("CH-5221", rating(Some(Level::Considerable)))]);

        let danger = block_on(page_danger(&files, lenzerheide(), NOON));

        assert_eq!(
            danger.expect("should read the ratings"),
            Some(Danger {
                source: Source::Slf,
                area: area_of("arosa-lenzerheide").expect("should have an area"),
                rating: rating(Some(Level::Considerable)),
            })
        );
    }

    #[test]
    fn a_bulletin_past_its_validity_is_never_read() {
        let files = slf_files(&[("CH-5221", rating(Some(Level::Considerable)))]);

        let danger = block_on(page_danger(&files, lenzerheide(), AFTERNOON));

        assert_eq!(danger.expect("should read the ratings"), None);
    }

    #[test]
    fn an_area_the_bulletin_leaves_out_is_not_rated() {
        let files = slf_files(&[("CH-4115", rating(Some(Level::Moderate)))]);

        let danger = block_on(page_danger(&files, lenzerheide(), NOON));

        let level = danger
            .expect("should read the ratings")
            .map(|danger| danger.rating.level);
        assert_eq!(level, Some(None));
    }

    #[test]
    fn a_station_without_a_source_or_without_ratings_shows_no_level() {
        let files = slf_files(&[("CH-5221", rating(Some(Level::Low)))]);
        let gourette = station_par_slug("gourette").expect("should be a station");

        let elsewhere = block_on(page_danger(&files, gourette, NOON));
        let nothing_stored = block_on(page_danger(&ForecastFiles::Nowhere, lenzerheide(), NOON));

        assert_eq!(elsewhere.expect("should read nothing"), None);
        assert_eq!(nothing_stored.expect("should read nothing"), None);
    }

    #[test]
    fn ratings_this_version_cannot_read_are_an_error() {
        let unreadable = ForecastFiles::Memory(Arc::new(HashMap::from([(
            Source::Slf.key(),
            "{}".to_owned(),
        )])));

        let danger = block_on(page_danger(&unreadable, lenzerheide(), NOON));

        assert!(matches!(
            danger,
            Err(RatingsError::Unreadable(key)) if key == "avalanche/slf.json"
        ));
    }

    #[test]
    fn the_block_links_to_the_bulletin_of_the_source_of_the_area_with_or_without_a_level() {
        let gourette = station_par_slug("gourette").expect("should be a station");
        let baqueira = station_par_slug("baqueira-beret").expect("should be a station");

        let without_level =
            Lang::ALL.map(|lang| AvalancheView::new(lang, lenzerheide(), None, None));
        let aran = AvalancheView::new(Lang::Fr, baqueira, None, None);
        let elsewhere = AvalancheView::new(Lang::Fr, gourette, None, None);

        let links: Vec<Option<&str>> = without_level.iter().map(|view| view.bulletin).collect();
        assert_eq!(
            links,
            [
                Some("https://www.slf.ch/fr/bulletin-davalanches-et-situation-nivologique/"),
                Some("https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/"),
                Some("https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/"),
            ]
        );
        assert!(without_level.iter().all(|view| view.danger.is_none()));
        assert_eq!(aran.bulletin, Some("https://lauegi.report/"));
        assert_eq!(elsewhere, AvalancheView::default());
    }

    #[test]
    fn a_page_is_not_kept_past_the_end_of_its_bulletin() {
        let danger = Danger {
            source: Source::Slf,
            area: area_of("arosa-lenzerheide").expect("should have an area"),
            rating: rating(Some(Level::Low)),
        };
        let last_kept = Timestamp(AFTERNOON.0 - PAGE_KEPT_MS);

        assert!(danger.outlasts_the_cache(NOON));
        assert!(danger.outlasts_the_cache(last_kept));
        assert!(!danger.outlasts_the_cache(Timestamp(last_kept.0 + 1)));
        assert_eq!(
            CACHE_SITE,
            format!("public, max-age={}", PAGE_KEPT_MS / 1000),
            "the page should be kept no longer than the check allows"
        );
    }

    #[test]
    fn the_view_writes_the_number_the_word_and_the_area_in_each_language() {
        let danger = Danger {
            source: Source::Slf,
            area: area_of("arosa-lenzerheide").expect("should have an area"),
            rating: rating(Some(Level::Considerable)),
        };

        let views = Lang::ALL.map(|lang| DangerView::new(lang, &danger, Some(3600)));

        let words: Vec<&str> = views.iter().map(|view| view.word).collect();
        assert_eq!(words, ["Marqué", "Considerable", "Notable"]);
        for view in &views {
            assert_eq!(view.class, "danger-3");
            assert_eq!(view.figure, Some(3));
            assert_eq!(view.area, "Domleschg - Lenzerheide");
            assert_eq!(
                view.publisher,
                "WSL Institute for Snow and Avalanche Research SLF"
            );
            assert_eq!(view.home, "https://www.slf.ch/");
        }
        assert_eq!(
            views[0].validity.as_deref(),
            Some(
                "Bulletin du 23 décembre à 8 h 00, valable jusqu’au 23 décembre à 17 h 00 (heure de la station)."
            )
        );
        assert_eq!(
            views[1].validity.as_deref(),
            Some(
                "Bulletin of 23 December at 08:00, valid until 23 December at 17:00 (resort time)."
            )
        );
    }

    #[test]
    fn a_view_without_the_offset_of_the_station_writes_utc() {
        let danger = Danger {
            source: Source::Lauegi,
            area: area_of("baqueira-beret").expect("should have an area"),
            rating: rating(Some(Level::High)),
        };

        let view = DangerView::new(Lang::Es, &danger, None);

        assert_eq!(view.area, "Norte y centro de Aran");
        assert_eq!(view.word, "Fuerte");
        assert_eq!(view.publisher, "Centre de Lauegi d'Aran");
        assert_eq!(
            view.validity.as_deref(),
            Some(
                "Boletín del 23 de diciembre, 7:00, válido hasta el 23 de diciembre, 16:00 (UTC)."
            )
        );
    }

    #[test]
    fn an_area_not_rated_has_no_figure_and_is_never_level_one() {
        let danger = Danger {
            source: Source::Slf,
            area: area_of("arosa-lenzerheide").expect("should have an area"),
            rating: rating(None),
        };

        let views = Lang::ALL.map(|lang| DangerView::new(lang, &danger, Some(3600)));

        let words: Vec<&str> = views.iter().map(|view| view.word).collect();
        assert_eq!(words, ["Non évalué", "Not rated", "Sin evaluar"]);
        for view in &views {
            assert_eq!(view.figure, None);
            assert_eq!(view.class, "danger-none");
        }
    }

    #[test]
    fn each_level_has_its_own_swatch_and_word() {
        let views: Vec<DangerView> = Level::ALL
            .iter()
            .map(|level| {
                let danger = Danger {
                    source: Source::Slf,
                    area: area_of("arosa-lenzerheide").expect("should have an area"),
                    rating: rating(Some(*level)),
                };
                DangerView::new(Lang::Fr, &danger, Some(3600))
            })
            .collect();

        let classes: Vec<&str> = views.iter().map(|view| view.class).collect();
        let words: Vec<&str> = views.iter().map(|view| view.word).collect();
        assert_eq!(
            classes,
            ["danger-1", "danger-2", "danger-3", "danger-4", "danger-5"]
        );
        assert_eq!(words, ["Faible", "Limité", "Marqué", "Fort", "Très fort"]);
    }
}
