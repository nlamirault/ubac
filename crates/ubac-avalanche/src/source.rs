// SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The avalanche services the site reads, with what each one asks.
//!
//! A service is read here only when it needs no account, no key and no agreement, and when its
//! licence allows reuse with credit: `docs/reference/avalanche-sources.md` holds what each
//! service publishes, its licence and its credit, read on its own pages, and the services that
//! do not qualify.
use ubac_core::lang::Lang;

/// An avalanche service whose bulletin the pass fetches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The WSL Institute for Snow and Avalanche Research SLF, for Switzerland (CC BY 4.0).
    Slf,
    /// The Centre de Lauegi d'Aran, for the Val d'Aran (CC BY 4.0).
    Lauegi,
}

impl Source {
    /// Every source the pass fetches, in its order.
    pub const ALL: [Self; 2] = [Self::Slf, Self::Lauegi];

    /// A short name of the source, used in its key and in the logs.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Slf => "slf",
            Self::Lauegi => "lauegi",
        }
    }

    /// Where its bulletin is fetched, in CAAML v6 JSON. The words of the bulletin are not read,
    /// only its levels, regions and times: one language serves every page.
    ///
    /// - SLF: the API its data service page names, `https://aws.slf.ch/api/bulletin/caaml`, in
    ///   English and JSON.
    /// - Lauegi: the CAAML v6 file of the latest bulletin, in English, in the folder its open data
    ///   page names.
    #[must_use]
    pub const fn url(self) -> &'static str {
        match self {
            Self::Slf => "https://aws.slf.ch/api/bulletin/caaml/en/json",
            Self::Lauegi => {
                "https://static.lauegi.report/albina_files_local/latest/ES-CT-L_en_CAAMLv6.json"
            }
        }
    }

    /// The start of the ids of the EAWS micro-regions it rates. A region of an answer that does
    /// not start so is not kept: a source speaks for its own regions only.
    #[must_use]
    pub const fn region_prefix(self) -> &'static str {
        match self {
            Self::Slf => "CH-",
            Self::Lauegi => "ES-CT-L-",
        }
    }

    /// The source whose regions include `region`, an id of an EAWS micro-region.
    #[must_use]
    pub fn of_region(region: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|source| region.starts_with(source.region_prefix()))
    }

    /// The key its ratings are stored under, next to the forecasts.
    #[must_use]
    pub fn key(self) -> String {
        format!("avalanche/{}.json", self.id())
    }

    /// The name the credit gives: the publisher of the bulletin, as its licence asks.
    #[must_use]
    pub const fn publisher(self) -> &'static str {
        match self {
            Self::Slf => "WSL Institute for Snow and Avalanche Research SLF",
            Self::Lauegi => "Centre de Lauegi d'Aran",
        }
    }

    /// The link of the credit: the SLF asks for `www.slf.ch` in a digital product.
    #[must_use]
    pub const fn home(self) -> &'static str {
        match self {
            Self::Slf => "https://www.slf.ch/",
            Self::Lauegi => "https://lauegi.report/",
        }
    }

    /// The page of its full bulletin in `lang`, or in English when the service has none in it.
    #[must_use]
    pub const fn bulletin_page(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Slf, Lang::Fr) => {
                "https://www.slf.ch/fr/bulletin-davalanches-et-situation-nivologique/"
            }
            (Self::Slf, Lang::En | Lang::Es) => {
                "https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/"
            }
            (Self::Lauegi, _) => "https://lauegi.report/",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Source;

    #[test]
    fn each_region_has_the_source_of_its_prefix() {
        assert_eq!(Source::of_region("CH-5221"), Some(Source::Slf));
        assert_eq!(Source::of_region("ES-CT-L-01"), Some(Source::Lauegi));
        assert_eq!(Source::of_region("ES-CT-VN"), None);
        assert_eq!(Source::of_region("FR-65"), None);
        assert_eq!(Source::of_region("AD-01"), None);
        assert_eq!(Source::of_region("CH"), None);
    }

    #[test]
    fn each_source_has_a_key_of_its_own() {
        let keys: Vec<String> = Source::ALL.iter().map(|source| source.key()).collect();

        assert_eq!(keys, ["avalanche/slf.json", "avalanche/lauegi.json"]);
    }

    #[test]
    fn every_link_of_a_source_is_https() {
        for source in Source::ALL {
            for url in [source.url(), source.home()] {
                assert!(url.starts_with("https://"), "{url}");
            }
        }
    }
}
