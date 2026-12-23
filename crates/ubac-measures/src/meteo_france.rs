// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The nivo-meteorological network of Météo-France: the list of its posts, and the yearly file
//! of their observations, "Archive réseau nivo-météorologique" on data.gouv.fr, under the
//! Licence Ouverte 2.0.
//!
//! The file of a year is one gzip-compressed CSV file, `;`-separated, rewritten every day at
//! about 06:30 UTC with the observations up to the day before. Three columns are read:
//! `geo_id_wmo`, the WMO number of the post without its leading zero; `validity_time`, the time
//! of the measure in UTC; and `ht_neige`, the "hauteur totale de la couche de neige, glace,
//! autre, au sol" in **metres** (`descriptif_technique_données_nivo.pdf`, read on 2026-12-23).
use crate::ReadError;
use crate::sensor::{Measure, Network, Reading, Sensor, rounded};
use crate::time::{parse_utc, utc_year};
use std::io::Read as _;
use ubac_core::status::Timestamp;

/// The list of the posts, `liste_postes_nivo.csv` of the documentation of Météo-France: the
/// address data.gouv.fr gives the resource, which redirects to the file of the day.
pub const POSTS_URL: &str =
    "https://www.data.gouv.fr/api/1/datasets/r/256cd468-1c46-4523-a5eb-c765c37fb721";

/// The header of the list of the posts, column for column.
const POSTS_HEADER: &str = "Latitude,Longitude,ID,Altitude,Nom";

/// The address of the observations of `year`. The file of a year that has not started, or
/// whose first file is not written yet, answers `404`.
#[must_use]
pub fn yearly_url(year: i64) -> String {
    format!("https://meteofrance.s3.sbg.io.cloud.ovh.net/data/OBS/NIVOSE/nivo_{year}.csv.gz")
}

/// The years whose file a pass at `now` reads: the one of `now`, and the one before during the
/// first days of January, while a measure of the last days of December is still shown
/// ([`Network::max_age_ms`]).
#[must_use]
pub fn years_to_read(now: Timestamp) -> Vec<i64> {
    let oldest_shown = Timestamp(now.0.saturating_sub(Network::MeteoFrance.max_age_ms()));
    let (first, last) = (utc_year(oldest_shown), utc_year(now));
    (first..=last).collect()
}

/// The code of a post in [`SensorId`]: the five digits of the list, `07393`, which the yearly
/// file writes as a number, `7393`.
fn post_code(number: &str) -> Option<String> {
    number
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|number| *number <= 99_999)
        .map(|number| format!("{number:05}"))
}

/// The posts of the network, read from the text of `liste_postes_nivo.csv`: `Latitude`,
/// `Longitude`, `ID`, `Altitude` and `Nom`, comma-separated, in the order of the file.
///
/// # Errors
///
/// [`ReadError::Header`] when the first line is not the header of the list, and
/// [`ReadError::Row`] for a line that is not a post: the list is small and read by hand
/// (`make snow-sensors`), so a line it does not understand stops it.
pub fn read_posts(text: &str) -> Result<Vec<Sensor>, ReadError> {
    let mut lines = text.lines();
    let header = lines
        .next()
        .unwrap_or_default()
        .trim_start_matches('\u{feff}');
    if header.trim_end() != POSTS_HEADER {
        return Err(ReadError::Header(header.to_owned()));
    }
    lines
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            // The name is last: it keeps a comma it may hold.
            let fields: Vec<&str> = line.splitn(5, ',').collect();
            let post = match fields.as_slice() {
                [lat, lon, id, alt, name] => (|| {
                    Some(Sensor {
                        network: Network::MeteoFrance,
                        code: post_code(id)?,
                        name: name.trim().to_owned(),
                        lat: lat.trim().parse().ok()?,
                        lon: lon.trim().parse().ok()?,
                        alt: alt.trim().parse().ok()?,
                    })
                })(),
                _ => None,
            };
            post.ok_or_else(|| ReadError::Row {
                line: index + 2,
                text: line.to_owned(),
            })
        })
        .collect()
}

/// The measures of a yearly file, `gzip` its bytes as Météo-France serves them.
///
/// # Errors
///
/// [`ReadError::Gzip`] for bytes that are not a gzip-compressed text, and
/// [`ReadError::MissingColumn`] for a header without one of the three columns read.
pub fn read_measures(gzip: &[u8]) -> Result<MeasuresRead, ReadError> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(gzip)
        .read_to_string(&mut text)
        .map_err(|error| ReadError::Gzip(error.to_string()))?;
    read_measures_text(&text)
}

/// The measures of the text of a yearly file, once decompressed.
///
/// # Errors
///
/// [`ReadError::MissingColumn`] for a header without one of the three columns read.
pub fn read_measures_text(text: &str) -> Result<MeasuresRead, ReadError> {
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(';').collect();
    let column = |name: &'static str| {
        header
            .iter()
            .position(|column| *column == name)
            .ok_or(ReadError::MissingColumn(name))
    };
    let (post, time, depth) = (
        column("geo_id_wmo")?,
        column("validity_time")?,
        column("ht_neige")?,
    );
    let mut read = MeasuresRead::default();
    for line in lines.filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split(';').collect();
        let field = |index: usize| fields.get(index).copied().unwrap_or_default();
        // A post that measured no depth at this observation leaves the column empty.
        if field(depth).is_empty() {
            continue;
        }
        let measure = (|| {
            let metres: f64 = field(depth).parse().ok()?;
            Some(Measure {
                code: post_code(field(post))?,
                reading: Reading {
                    depth_cm: rounded(metres * 100.0)?,
                    measured_at: parse_utc(field(time)).ok()?,
                },
            })
        })();
        match measure {
            Some(measure) => read.measures.push(measure),
            None => read.skipped += 1,
        }
    }
    Ok(read)
}

/// The measures read from an answer of a network.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MeasuresRead {
    /// The measures, in the order of the answer.
    pub measures: Vec<Measure>,
    /// Rows with a depth that could not be read: a post, a time or a depth that is not one.
    pub skipped: usize,
}

#[cfg(test)]
mod tests {
    use super::{
        MeasuresRead, post_code, read_measures, read_measures_text, read_posts, yearly_url,
        years_to_read,
    };
    use crate::ReadError;
    use crate::sensor::{Network, Reading};
    use crate::time::parse_utc;
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write as _;
    use ubac_core::status::Timestamp;

    /// The list of the posts of 2026-12-23, trimmed to a few posts of the Pyrenees and of the
    /// Alps.
    const POSTS: &str = include_str!("../tests/fixtures/meteo-france-posts.csv");

    /// The file of 2026 as of 2026-12-23, decompressed and trimmed to the rows of a few posts.
    const NIVO_2026: &str = include_str!("../tests/fixtures/meteo-france-nivo-2026.csv");

    /// `text` compressed as Météo-France serves its yearly file.
    fn gzip(text: &str) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(text.as_bytes())
            .expect("should compress in memory");
        encoder.finish().expect("should finish the gzip stream")
    }

    fn at(text: &str) -> Timestamp {
        parse_utc(text).expect("should be a time")
    }

    #[test]
    fn recorded_posts_are_read_with_their_five_digit_code() {
        let posts = read_posts(POSTS).expect("should read the recorded list");

        assert_eq!(posts.len(), 8);
        let luz = posts
            .iter()
            .find(|post| post.code == "07953")
            .expect("should hold Luz Ardiden");
        assert_eq!(luz.name, "Luz Ardiden");
        assert_eq!((luz.lat, luz.lon, luz.alt), (42.881, -0.063_833, 1800));
        assert_eq!(luz.network, Network::MeteoFrance);
        assert_eq!(luz.id().as_str(), "meteo-france:07953");
    }

    #[test]
    fn list_without_its_header_or_with_a_broken_line_is_refused() {
        assert_eq!(
            read_posts("Lat,Lon,ID\n"),
            Err(ReadError::Header("Lat,Lon,ID".to_owned()))
        );
        assert_eq!(
            read_posts("Latitude,Longitude,ID,Altitude,Nom\n46.0,6.9,07393,haut,TOUR\n"),
            Err(ReadError::Row {
                line: 2,
                text: "46.0,6.9,07393,haut,TOUR".to_owned()
            })
        );
        assert_eq!(
            read_posts(
                "\u{feff}Latitude,Longitude,ID,Altitude,Nom\r\n46.0,6.9,07393,2196,A, B\r\n"
            )
            .expect("should read a list with a byte order mark and CRLF")[0]
                .name,
            "A, B",
            "the name keeps its comma"
        );
    }

    #[test]
    fn post_code_has_five_digits() {
        assert_eq!(post_code("7393").as_deref(), Some("07393"));
        assert_eq!(post_code("07393").as_deref(), Some("07393"));
        assert_eq!(post_code("99999").as_deref(), Some("99999"));
        assert_eq!(post_code("100000"), None);
        assert_eq!(post_code(""), None);
        assert_eq!(post_code("-1"), None);
    }

    #[test]
    fn recorded_file_gives_the_depth_in_centimetres_at_the_time_of_the_measure() {
        let read = read_measures(&gzip(NIVO_2026)).expect("should read the recorded file");

        assert_eq!(read.skipped, 0);
        let last = read
            .measures
            .iter()
            .filter(|measure| measure.code == "07953")
            .max_by_key(|measure| measure.reading.measured_at)
            .expect("should hold Luz Ardiden");
        // The row of 2026-12-22 of post 7953: `ht_neige` 0.55 m.
        assert_eq!(
            last.reading,
            Reading {
                depth_cm: 55,
                measured_at: at("2026-12-22T09:40:00Z"),
            }
        );
        // Le Tour Balme measured no depth on 2026-12-21: the row is left out, not counted.
        assert_eq!(
            read.measures
                .iter()
                .filter(|measure| measure.code == "07393")
                .count(),
            3
        );
    }

    #[test]
    fn row_without_a_depth_is_left_out_and_an_unreadable_one_counted() {
        let header = "geo_id_wmo;name;validity_time;ht_neige";
        let text = format!(
            "{header}\n7393;A;2026-12-22T08:00:00Z;\n7393;A;2026-12-22T09:00:00Z;0.52\n\
             7393;A;22/12/2026;0.5\n7393;A;2026-12-22T10:00:00Z;-0.01\nX;A;2026-12-22T10:00:00Z;0.1\n"
        );

        let read = read_measures_text(&text).expect("should read the rows");

        assert_eq!(read.measures.len(), 1);
        assert_eq!(read.measures[0].reading.depth_cm, 52);
        assert_eq!(
            read.skipped, 3,
            "a time, a depth and a post that are not one"
        );
    }

    #[test]
    fn file_without_a_column_or_that_is_not_gzip_is_refused() {
        assert_eq!(
            read_measures_text("geo_id_wmo;validity_time\n"),
            Err(ReadError::MissingColumn("ht_neige"))
        );
        assert!(matches!(
            read_measures(b"geo_id_wmo;validity_time;ht_neige\n"),
            Err(ReadError::Gzip(_))
        ));
        assert_eq!(
            read_measures_text("geo_id_wmo;validity_time;ht_neige\n"),
            Ok(MeasuresRead::default()),
            "a file of the first day of a year may hold no row"
        );
    }

    #[test]
    fn first_days_of_january_read_the_file_of_the_year_before_too() {
        assert_eq!(years_to_read(at("2026-12-23T11:00:00Z")), [2026]);
        assert_eq!(years_to_read(at("2027-01-01T03:00:00Z")), [2026, 2027]);
        assert_eq!(years_to_read(at("2027-01-03T23:59:59Z")), [2026, 2027]);
        assert_eq!(years_to_read(at("2027-01-04T00:00:01Z")), [2027]);
        assert_eq!(
            yearly_url(2026),
            "https://meteofrance.s3.sbg.io.cloud.ovh.net/data/OBS/NIVOSE/nivo_2026.csv.gz"
        );
    }
}
