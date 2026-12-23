# Avalanche danger

A resort page shows the avalanche danger level of the day in the area of the resort (issue #124): its number on the
European scale from 1 to 5, its word, its official colour, the name of the area, when the bulletin was published and
until when it is valid, the service that published it and a link to its full bulletin. The level is one figure per
area and per day: it is fetched on a schedule and stored, like the forecasts, and never on a page view.

## Two sources, and why only two

A source is read only when it needs no account, no key and no agreement, and when its licence explicitly allows reuse
with credit. Two services qualify: the SLF for Switzerland and Lauegi for the Val d'Aran, both under CC BY 4.0. The
bulletins of Météo-France need an account on its API portal; the other services of the Pyrenees publish no licence for
their data, or need a key. [Avalanche sources](../reference/avalanche-sources.md) holds what each service publishes,
its licence and its credit, read on its own pages, and what each one that is not shown needs.

A resort of another area keeps the sentence it had before: read the bulletin of Météo-France before going off-piste.

## The area of a resort, at build time

The services rate the EAWS micro-regions, areas a few kilometres to a few tens of kilometres wide, each with an id
such as `CH-5221`. `make avalanche-areas` places each resort of the catalogue in the shape of a micro-region by its
`lat` and `lon`, and writes the result into `data/avalanche-areas.json`, which the site embeds. A page reads the area
of its resort there and never computes one.

- **The shapes** come from the repository `eaws/eaws-regions` (CC0 1.0), at the tag `v9.7.1` (commit
  `fa11ed45c201`), pinned in `crates/ubac-avalanche/src/shapes.rs`. The files of Andorra, Switzerland, Spain
  (national, Aragon, Catalonia, Val d'Aran) and France are read; a shape with an `end_date` was replaced and is left
  out.
- **The test** is the even-odd rule on longitude and latitude, holes included. When two shapes hold a resort, the one
  of its country wins, then the first id: the choice does not depend on the order of the files. None did on
  2026-12-23.
- **The result**: 490 of the 569 resorts lie in a micro-region, 161 micro-regions in all; Arosa Lenzerheide lies in
  `CH-5221`, "Domleschg - Lenzerheide", and Baqueira-Beret in `ES-CT-L-01`. The 79 others, outside every shape read,
  are written with no area. A resort added to the catalogue fails a test until the file is written again.

The file also holds the name of each micro-region in French, English and Spanish, from the same tag.

## The level a page shows

- **The highest first.** A bulletin may split the day by altitude or into morning and afternoon. The page shows the
  highest of its levels; the split may come later.
- **Not rated is not level 1.** A region a bulletin rates `no_rating` or `no_snow`, or leaves out while the bulletin
  covers others, is shown as "not rated", with an empty swatch. An unknown word is never read as a level.
- **Valid now, or not at all.** A rating is shown from the start of its bulletin to its end, and never after: the page
  compares them with the time it is written at. A page whose bulletin ends in less than the 5 minutes a page may be
  kept ([Caching](caching.md)) is not kept, so that no cache shows the level past its validity. Nor is a page whose
  stored levels could not be read: the next request tries again.
- **The link stays.** The page of a resort whose area a source rates links to the full bulletin of that source, with
  or without a level: before the first pass, in the gap below, and when the levels could not be read.
- **The times** are written on the clock of the resort, with the offset of its forecast; in UTC, and said so, when the
  resort has no forecast.

## When no level is shown

The SLF publishes its bulletin at 17:00 Swiss time, 16:00 UTC in winter, valid until 17:00 Swiss time the next day,
and updates it at 08:00 when the danger reaches level 3 somewhere. Lauegi published at 16:00 UTC on 2026-12-22, for
24 hours. The Cron Triggers run at 03:00, 11:00 and 17:00 UTC: from the end of the stored bulletin the pages show no
level until the pass of 17:00 stores the new one. The avalanche pass runs before the forecast pass, in the first
seconds of the invocation, so the gap is about an hour a day in winter time. From the last Sunday of March, Swiss
summer time, 17:00 in Switzerland is 15:00 UTC and the gap grows to about two hours until the end of the season. The
page still links to the full bulletin of the service in the gap: only the level is left out. A Cron Trigger of its own at 16:15 UTC would close
it; it is not added, since every trigger also runs a forecast pass.

## What it costs

- **A pass**, three times a day: one request to each source and one object written for each, `avalanche/slf.json` and
  `avalanche/lauegi.json` in the R2 bucket `ubac-forecasts`. That is 2 subrequests to other hosts and 2 writes on R2
  more per invocation. With the forecast pass and the measure pass of the same invocation
  ([Measured snow](measured-snow.md)), the invocation of 03:00 sends 14 requests, 15 in early January, and makes 573
  or 574 operations on R2, those of 11:00 and 17:00 send 12 requests, 13 in early January, and make 362 or 363
  operations, under the 50 subrequests to other hosts and the 1 000 to Cloudflare services of the Free plan, and the 10 000 of the Paid plan (developers.cloudflare.com/workers/platform/limits/,
  read on 2026-12-21). A pass reads nothing back.
- **The CPU** of a pass is the reading of the answer of the SLF, about 2.1 MB of JSON for 135 bulletins on
  2026-12-23: 1.7 ms natively on a developer machine in release, a native estimate; WebAssembly is slower. The answer of
  Lauegi is 4.6 KB.
- **The objects** are small: 15 KB for the SLF, 0.4 KB for Lauegi on 2026-12-23.
- **A page** of a resort whose area a source rates, 298 resorts, reads one object more from R2, at the same time as
  its forecast. A page of any other resort reads nothing more.

A source that fails keeps the object of the pass before, shown until its bulletin ends. The answer of a source is kept
only for its own micro-regions: Lauegi speaks for `ES-CT-L-*`, the SLF for `CH-*`.

## The colours

The swatches use the colours of the danger scale that EAWS publishes ("Colors", [avalanches.org](https://www.avalanches.org/downloads/),
read on 2026-12-23): `#CCFF66`, `#FFFF00`, `#FF9900` and `#FF0000` for levels 1 to 4, and for level 5 the red and black
chequer of the scale. The swatch sits next to the number and the word, never behind them: the colour is never the only
signal. [DESIGN.md](../../DESIGN.md) holds the component.

## Related

- [Avalanche sources](../reference/avalanche-sources.md): the services, their licences and their credits.
- [Forecasts](forecasts.md): the pass the avalanche pass runs with, and its quota.
- [Data files](../reference/data-files.md): `data/avalanche-areas.json`.
