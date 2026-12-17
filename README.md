# ubac

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://github.com/nlamirault/ubac/blob/main/LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/nlamirault/ubac/badge)](https://scorecard.dev/viewer/?uri=github.com/nlamirault/ubac)

## Features

## Run locally

```sh
make run          # native server, http://127.0.0.1:3000
make worker-dev   # Cloudflare Worker, http://localhost:8787
```

## Ski domains

The pistes and the lifts of a station come from [OpenSkiData](https://openskidata.org/), the data behind
[OpenSkiMap.org](https://openskimap.org/): a daily dump of the ski areas, the runs and the lifts of OpenStreetMap,
where each run and each lift names the ski area it belongs to. The site does not ask OpenSkiData when it answers.
A generator reads the dump on a developer machine and writes one file per station, `data/domains/{slug}.json`. The
files are committed and compiled into the binary, like `data/stations.json`, so a deployment never depends on
OpenSkiData being up.

```sh
make domains   # download the dump if needed, then write data/domains
```

To refresh the domains: run `make domains`, read the `git diff` of `data/domains`, run `make test`, then commit the
files and deploy. A station page shows the new domain within a day, the time a browser keeps the old answer.

- **Once a day.** OpenSkiData rebuilds its data daily and allows an automated download "at most once per day". The
  generator keeps the dump in `.cache/openskidata/`, which git ignores, and reads it from there while its last
  request is less than 24 hours old. A download that fails still counts as the request of the day: the generator
  does not ask again, keeps the dump of the day before when it has one, and otherwise says how long to wait.
- **One ski area per station.** Each station of `data/stations.json` names its ski area in `ski_area`, by a source
  of the ski area in OpenSkiData: `openstreetmap:relation/4631854` (the `site=piste` relation of Gourette) or
  `skimap.org:863`. The identifier OpenSkiData gives a ski area is a hash that changes with every build, so it is
  not stored. To add a station, find its ski area on OpenSkiMap.org, copy its OpenStreetMap or Skimap.org source,
  run `make domains` and add the slug to `DOMAINS` in `crates/ubac-web/src/domain.rs`.
- **What a domain holds.** The runs of the ski area with the `downhill` use, drawn as lines, and its lifts in
  operation: the kilometres of each kind, and each way with its name, its kind and its line. Nordic and ski touring
  runs, runs drawn as areas and closed lifts are left out.
- **The key figures.** A domain file also holds the three figures the header of the station page shows next to the
  kilometres of pistes: `"bottom_m": 1353`, `"top_m": 2455` and `"lifts": 12` for Gourette. A figure the dump does
  not give is left out of the file, and the page then leaves it out too.
  - `bottom_m` and `top_m` are the lowest and the highest elevation of the points of the pistes, in metres. The dump
    gives an elevation for every point (7.3 million points of runs on 2026-12-17, none without); it stays in the
    generator, and a line of a domain file keeps two values per point. The lifts take no part in the altitudes: the
    cable car that leaves the village of Saint-Lary at 819 m, or the one that reaches the Pic du Midi at 2 856 m,
    would say that one skis there.
  - `lifts` counts the lifts in operation, whatever their type: magic carpets and rope tows count, as in the count a
    resort gives of its own lifts. OpenSkiData has one feature per OpenStreetMap way, so a lift drawn as several
    ways would count several times: ways that have the same name, the same type and a point in common are one lift
    ("Isards" at Saint-Lary, "Ours" at Ax 3 Domaines). Lifts without a name are never joined.
  - These are the figures of the map, not of the brochure. On 2026-12-17 Wikipedia gives Gourette 1 350 m to 2 450 m
    and 12 lifts (here 1 353 m, 2 455 m, 12), Baqueira Beret 1 500 m to 2 610 m and 36 lifts (1 504 m, 2 600 m, 36),
    and Piau-Engaly 1 400 m to 2 528 m and 11 lifts (1 498 m, 2 530 m, 8).
- **The official piste map.** A domain file also keeps the Skimap.org identifier of the ski area, `"skimap": "863"`,
  when the ski area has exactly one `skimap.org` source in the dump; a ski area with none, or with several, has no
  `skimap` member. The station page then links "Plan des pistes officiel" to
  `https://skimap.org/skiareas/view/<identifier>`. It is a link only: the piste maps belong to their publishers, and
  the site fetches, stores and relays none of them. On 2026-12-16, eight of the eleven stations have the link; Ax 3
  Domaines, Les Angles and Saint-Lary do not.
- **The date of the dump.** A domain file holds the time OpenSkiData finished building the dump it was written
  from, `"dump_built_at": "2026-12-16T23:43:57.227Z"`, and the station page writes its day after the sources of the
  domain: "Export OpenSkiData du 16 décembre 2026 (UTC)." The time is the `run.finishedAt` of
  `https://tiles.openskimap.org/metadata.json`, which OpenSkiData publishes for automated downloads; it is never the
  day the generator ran. The generator reads that small file before and after the three files of the dump and keeps
  the time in `.cache/openskidata/built` only when both readings agree. A dump rebuilt during the download, a
  `metadata.json` that cannot be read and a cache filled before the date existed give domain files without
  `dump_built_at`, and the page then names its sources without a date. The generator says which case it is in.
- **When it fails.** A station without `ski_area`, or whose ski area is not in the dump or has no piste or no lift
  in it, stops the generation with the name of the station, and no file is written. So does a dump the generator cannot read: OpenSkiData says its
  formats are not stable, and `crates/ubac-openskidata/src/lib.rs` follows
  [openskidata-format](https://github.com/russellporter/openskidata-format) 16.0.0.
- **Size.** The eleven files weigh 490 kB. With them the Worker is 2 961 KiB (950 KiB gzipped) instead of 2 535 KiB
  (824 KiB), far from the 64 MiB a Worker may weigh.

The domain files are a part of the OpenSkiData dump, under the
[Open Database License](https://opendatacommons.org/licenses/odbl/) like the OpenStreetMap data it comes from, and so
are the station files of `data/stations` and `data/slugs.json`, written from the same dump (© OpenStreetMap
contributors, OpenSkiMap.org, Skimap.org). The country names of `data/pays.json` and `data/countries-*.json` come
from the Unicode CLDR, under the [Unicode License v3](https://www.unicode.org/license.txt) (© Unicode, Inc.). The
rest of the repository is under the Apache License 2.0. The station page credits OpenSkiData, OpenSkiMap.org, the OpenStreetMap contributors
and Skimap.org. The generator needs nothing but the Rust toolchain: it is the binary of its own crate
(`crates/ubac-openskidata`), which the site does not depend on and which is not compiled into the Worker.

## Deploy

The site runs as a Cloudflare Worker: the axum router of `crates/ubac-web/src/lib.rs`, compiled to WebAssembly by
`worker-build`. The Rust toolchain is pinned in `rust-toolchain.toml`: its version, the
`wasm32-unknown-unknown` target, rustfmt and clippy. The build command is `hack/worker-build.sh`: it installs
rustup when `cargo` is missing, as on Cloudflare Workers Builds, then the pinned toolchain with
`rustup toolchain install` (rustup 1.28 or later). Deploying also needs `npx`.

```sh
make worker-check   # build only
make deploy         # build and deploy
```

The repository is a Cargo workspace of three crates:

- `crates/ubac-core` holds the types every part of the project shares, and does no I/O: a station and the embedded
  `data/stations.json`, the ski domain of a domain file, and the status of the lifts and pistes with the trait a
  provider adapter implements. It builds for the native target and for wasm32 without any `cfg`.
- `crates/ubac-openskidata` is the generator of the domain files, the binary `make domains` runs. It downloads the
  OpenSkiData dump and writes `data/domains`. It is a native crate, never built for wasm32.
- `crates/ubac-web` is the site: the routes, the cache, the HTTP calls and the embedded files of `data/domains`.
  It does not depend on the generator.

`wrangler.jsonc` stays at the root of the repository, where `npx wrangler` runs: the build command moves to the crate
of the site, and `worker-build` writes the Worker to `crates/ubac-web/build`.

### Cache

Every answer carries a `Cache-Control` header.

| Route                                                              | `Cache-Control`                       | Worker cache |
| ------------------------------------------------------------------ | ------------------------------------- | ------------ |
| `/api/stations`, `/api/stations/{code}`, `/api/forecast/{slug}`    | `public, max-age=1800`                | yes          |
| `/api/summary/{slug}`, `/api/summary/{slug}/{lang}`                | `public, max-age=604800`              | yes          |
| `/api/domain/{slug}`                                               | `public, max-age=86400`               | no           |
| `/pistes/{z}/{x}/{y}`, `/map/style.json`                           | `public, max-age=86400`               | yes          |
| `/logo.svg`, `/favicon.svg`, every permanent redirect              | `public, max-age=86400`               | no           |
| `/`, the redirect by `Accept-Language`                             | `no-store`, `Vary: Accept-Language`   | no           |
| `/fonts/{file}`, the three `/maplibre-gl-*` files                  | `public, max-age=31536000, immutable` | no           |
| the pages, `/style.css`, the scripts                               | `public, max-age=300`                 | no           |
| a page that lacks its forecast or its summary                      | `no-store`                            | no           |
| errors, unknown addresses                                          | `no-store`                            | no           |

The pages are `/{lang}/`, `/{lang}/about`, `/{lang}/country/{code}` and its views, `/{lang}/resort/{slug}`, and
`/{lang}/map` and its views: see [Languages and addresses](#languages-and-addresses). The scripts are `/common.js`,
shared by the three pages that show a map, `/country.js`, `/station.js` and `/map.js`. The home page and the About
page have no script.

The Worker stores no page, so it never serves a page of one language to a visitor of another. A browser or a proxy
keeps a page under its whole address, which starts with the language. The summary of a station is the one stored
answer written in a language, and the language is the last segment of its path.

### Languages and addresses

The site is in French, English and Spanish. The language is the first segment of the path of a page, `/fr/`, `/en/`
or `/es/`, and the rest of the path is in English, the same in every language. Resort slugs and resort names are not
translated.

| Address                                  | Page                                                    |
| ---------------------------------------- | ------------------------------------------------------- |
| `/`                                      | `307` to `/fr/`, `/en/` or `/es/`, by `Accept-Language` |
| `/{lang}/`                               | home page                                               |
| `/{lang}/about`                          | About page                                              |
| `/{lang}/country/{code}`                 | bulletin of a country, and [its views](#pages)          |
| `/{lang}/resort/{slug}`                  | page of a resort                                        |
| `/{lang}/map`                            | map of every resort, and [its views](#full-map)         |

- **`/`** reads `Accept-Language`, takes the language of the site with the highest weight, and French when none
  matches. It is the only answer that depends on that header, so the only one with `Vary: Accept-Language`, and it is
  never stored. `/fr` without its slash answers a `308` to `/fr/`. Another first segment, such as `/de/`, is a `404`.
- **Every page** names its language (`<html lang>`), its canonical URL, the same page in the three languages
  (`<link rel="alternate" hreflang>`, with whole URLs, and `x-default`: `/` for the home page, the French page for
  the others) and its Open Graph locale (`og:locale`: `fr_FR`, `en_GB`, `es_ES`, the two others as
  `og:locale:alternate`). The language switch of the footer leads to the same page, the same view of a country
  included.
- **The API and the files have no language**: `/api/stations`, `/api/forecast/{slug}`, `/api/domain/{slug}`,
  `/style.css`, `/common.js`. `/api/summary/{slug}/{lang}` is the exception; `/api/summary/{slug}` is the French one.
  The field names of the JSON answers did not change, and some are French words: `nom`, `pays`, `jours`, `neige_cm`,
  `fraiche_cm`, `vent_kmh`, `meteo`, and the `autre` and `remontee` kinds of `/api/domain/{slug}`.

The addresses of before the languages answer a `308` to their address of today, in French for a page
(`crates/ubac-web/src/legacy.rs`, and a test that lists them all). One that named nothing is still a `404`.

| Old address                            | Address of today                                                    |
| -------------------------------------- | ------------------------------------------------------------------- |
| `/a-propos`                            | `/fr/about`                                                         |
| `/pays/{code}`                         | `/fr/country/{code}`                                                |
| `/pays/{code}/sol`                     | `/fr/country/{code}/ground`                                         |
| `/pays/{code}/fraiche/{day}`           | `/fr/country/{code}/fresh/{day}`                                    |
| `/pays/{code}/sol/{day}`               | `/fr/country/{code}/ground/{day}`                                   |
| `/station/{slug}`, `/station/{n}`      | `/fr/resort/{slug}`                                                 |
| `/api/meteo/{slug}`                    | `/api/forecast/{slug}`                                              |
| `/api/pistes/{slug}`                   | `/api/domain/{slug}`                                                |
| `/api/resume/{slug}`                   | `/api/summary/{slug}`                                               |
| `/commun.js`                           | `/common.js`                                                        |

The anchors of the pages are English too (`#countries`, `#features`, `#resorts`, `#map`, `#piste-map`,
`#week`): a link to an old anchor, such as `/#pays`, reaches the page without its section.

#### Texts

The texts are in `crates/ubac-web/src/i18n/`: one file per language, `fr.rs`, `en.rs` and `es.rs`, each a constant
of the type `Messages`, whose fields are the keys. The files are compiled into the binary: the Worker reads no file
and parses nothing at run time, and the mechanism adds no dependency. A key that a language lacks does not compile.
The tests check what the compiler cannot: no empty text, the same `{placeholders}` in the three languages, no markup,
and no text left in a template or a script of `web/`. A template writes `{{ t.key }}`; a script reads the few texts
it writes from the `data-messages` attribute of `<main>`. `crates/ubac-web/src/format.rs` writes the numbers, the
dates and the plurals of each language.

To add a text, add its key to `Messages` in `i18n.rs` and its text to the three files. To add a language, add it to
`Lang` in `crates/ubac-core/src/lang.rs` (code, Open Graph locale, plural rule, number grouping), add its catalogue
and its `data/countries-{lang}.json` (CLDR), and follow the compiler.

A resort page shows the introduction of the Wikipedia article of its language. When that Wikipedia has no article,
it shows the one of the language of the country of the resort, then of the others, sets the `lang` of the text and
says so: "Text in French: Wikipedia has no article in English." A Wikipedia that fails is not a missing article: the
page then says that the description is unavailable, in its own language.

### Pages

The server writes the pages: the HTML that leaves it already holds the figures, the dates, the sentences and the
lists. The templates are the files of `web/`, compiled into the binary by [Askama](https://askama.rs) (`crates/ubac-web/askama.toml`
names the folder), which escapes every value it writes. `crates/ubac-web/src/format.rs` holds the rules of the texts (rounding,
signs, numbers and dates of each language, sky), and `crates/ubac-web/src/pages/` builds what each page shows.

A script does only what needs a browser: the map and its markers on a country page, with the search field; the map,
its 3D view and the pistes (`/api/domain/{slug}`) on a station page. Without JavaScript every page still shows its
forecast, and the measures and the days of a country are links:

| Address                                  | View                                        |
| ---------------------------------------- | ------------------------------------------- |
| `/{lang}/country/{code}`                 | fresh snow, today                           |
| `/{lang}/country/{code}/ground`          | snow on the ground, today                   |
| `/{lang}/country/{code}/{measure}/{day}` | `fresh` or `ground`, day 1 to 6 after today |

Each view has one address: `/fr/country/fr/fresh` and `/fr/country/fr/ground/0` answer a `308` to the short form,
another measure or day a `404`. Every view names `/{lang}/country/{code}` as its canonical URL. A query string
changes nothing. The names of the measures are the same in every language.

A page asks Open-Meteo, and Wikipedia for a station, as the `/api/` routes do, and on Cloudflare it reads and fills
the same Worker cache entries: `/en/country/fr` uses the stored answer of `/api/stations/fr`, `/en/resort/gourette`
those of `/api/forecast/gourette` and `/api/summary/gourette/en`. The page itself is not stored. It waits 4 seconds for Open-Meteo
and 3 seconds for Wikipedia. When a service fails, the page still answers `200` with its frame, "Prévisions
indisponibles" or "Description indisponible." in place of the block that failed, the other block as usual, and
`no-store`, so that no cache keeps it. A station without an article is not a failure.

A station page asks Open-Meteo once, with its own query: the series of the bulletins, plus the current conditions
(`current=temperature_2m,weather_code,wind_speed_10m,wind_gusts_10m,freezing_level_height`), the gusts of each day
(`wind_gusts_10m_max`) and the altitude of the 0 °C level (`freezing_level_height`, hourly, read at noon), over 14
days. The days whose gusts go above 60 km/h are marked "Vent fort" (`STRONG_GUST_KMH`).

That one request holds two locations when the domain file of the station gives the bottom and the top of its pistes
(`bottom_m` and `top_m`) more than 200 m apart (`MIN_ALTITUDE_SPAN_M`): the same point twice, at the two elevations
(`latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455` for Gourette). The page shows the forecast of
the top with the one of the bottom beside it; the new snow of the week and the "Vent fort" mark are those of the
top. A station without both altitudes, or whose ends are 200 m apart or less, is asked at one location, its
reference altitude (`alt` in `data/stations.json`), which stays for that. On 2026-12-17 the eleven stations all have
both ends, from 624 m apart (La Pierre Saint-Martin) to 1 102 m (Gourette).

The Open-Meteo documentation does not say which variables `elevation` adjusts: it is "used for statistical
downscaling", and it "effects which grid-cell is selected" (open-meteo.com/en/docs, read on 2026-12-17). The answer
recorded that day for Gourette (`crates/ubac-web/tests/fixtures/open-meteo-station-bottom-top.json`) holds two grid
cells, and every measure the page shows differs between them: temperatures, weather code, snowfall, snow depth,
wind, gusts and, on the first eight days, the 0 °C level. The page therefore decides from each answer: a measure
that reads the same at both ends on every day of a table is shown once, and a note names it.

`/api/forecast/{slug}` answers these forecasts under `levels`, one entry per altitude asked, each with its `level`
(`bottom` and `top`, or `reference` alone), its `altitude` and its forecast (`meteo`), next to the reference `alt`
of the station. Its `version` changes with its shape (4 since `fetched_at`; version 3 brought `levels`, and
version 2 held one forecast under `meteo`): a stored answer of another version, or of other altitudes than the ones
the station is asked at, is asked again.

The answer also holds `fetched_at`, the time the forecasts were received from Open-Meteo, in milliseconds since the
Unix epoch, and each forecast keeps the `utc_offset_seconds` of the Open-Meteo answer: the requests send
`timezone=auto`, so it is the offset of the time zone of the station (3 600 for Gourette on 2026-12-17, with
`"timezone":"Europe/Paris"`). The station page writes the time of the fetch with that offset, "Prévision récupérée
le 17 décembre à 10 h 05 (heure de la station).", and the Worker bundle holds no time zone database. The Worker
stores the time with the forecast, so a page written from the stored answer shows the time of the fetch, not the
time it is served at. A forecast is stored for 30 minutes and a page is kept 5 minutes by a browser: a page shows a
fetch time that is at most 35 minutes old. A forecast without `fetched_at` or without an offset is shown with its
source alone. The clock is a value of the state of the router (`Upstream::clock`), which the tests replace.
The home page, the country pages, the map of every station and `/api/stations` keep their query, the single
reference altitude, their seven days and their JSON.

`/{lang}/about`, the About page, lists the data sources of the maps, the pistes and the forecasts: what each one gives,
its license and the credit it asks for. It asks no other service, so it is always complete. A new data source goes
into `web/about.html`, with its texts in the three catalogues, and into the test of `crates/ubac-web/src/pages.rs` that reads the list.

#### Full map

`/{lang}/map` shows every station of `data/stations.json` on one map, whatever its country. The measure and the day
are in the path, in the form of the country pages, for the same reasons: a view is a real address that works without
a script, can be shared, and is reached by a link, so the back button of the browser returns to the view before; and
no route reads a query string, so a cache that drops it cannot mix two views.

| Address                       | View                                        |
| ----------------------------- | ------------------------------------------- |
| `/{lang}/map`                 | fresh snow, today                           |
| `/{lang}/map/ground`          | snow on the ground, today                   |
| `/{lang}/map/{measure}/{day}` | `fresh` or `ground`, day 1 to 6 after today |

`/fr/map/fresh` and `/fr/map/ground/0` answer a `308` to the short form, another measure or day a `404`, and every
view names `/{lang}/map` as its canonical URL. The issue that asked for the page called it `/carte`: that address
was never served.

- **The list is the data.** The server writes every station as a card of a list, sorted by the measure, with its
  figures, its coordinates and the text of its marker (`web/map.html`, `crates/ubac-web/src/pages/full_map.rs`).
  `web/map.js` builds the map from that list and asks the site for nothing: without JavaScript or WebGL the page is
  the list. Without a forecast the list still holds every station, with dashes, and the page is `no-store`.
- **Cost.** The page reads the bulletins of `/api/stations`, as the home page does: one request to Open-Meteo for
  every hundred stations (one today), with the 4-second wait of a page, and none while the Worker holds the answer
  of `/api/stations` (30 minutes). It is kept 5 minutes like the other pages, and makes no request per station.
- **Groups.** Clustering in MapLibre GL JS 5.24.2 applies to a GeoJSON source, not to DOM markers. The stations are
  a GeoJSON source with `cluster: true` (and `clusterProperties` for the highest value of a group), drawn by a layer
  nobody sees; the script reads the points and the groups of the source (`querySourceFeatures`) and gives each one
  a DOM marker, so that the value stays written as text, in the fonts of the site, on a button the keyboard
  reaches. No library was added.
- **The place shown** is kept after the `#` of the address (`#map=zoom/lat/lon`), and the links to another measure,
  day or language carry it.
- **Near me.** The position is asked on a click on the button, never on load. The answer of the map page is the
  only one whose `Permissions-Policy` holds `geolocation=(self)`; every other answer keeps `geolocation=()`. The
  Content-Security-Policy is the same as before.
- **3D view.** The same toggle as on a station page: the Mapterhorn terrain, loaded on the first click only, and a
  camera tilted to 60°.

The colours of the markers are in `DESIGN.md`, "Full map".

The `/api/` routes are all kept. The pages call `/api/domain/{slug}` only; the others stay as a JSON form of the
same data.

On Cloudflare, the Worker keeps the answers of the routes that call another service (Open-Meteo,
Wikipedia, OpenSnowMap, Carto) in the [Cache API](https://developers.cloudflare.com/workers/runtime-apis/cache/) (`caches.default`), for the
lifetime of their `Cache-Control`. Only a `200` is stored. The key is the address without its query string. Those
answers carry `x-ubac-cache: hit` when they come from the cache and `x-ubac-cache: miss` when the Worker asked
upstream:

```sh
curl -sI https://<host>/api/forecast/gourette | grep -i x-ubac-cache
```

`/api/domain/{slug}` and `/api/summary/{slug}/{lang}` answer the pistes and the summary of a station, so the browser calls
the site only:

- `/api/domain/{slug}` answers the kilometres of each kind of way, the key figures of the domain (`bottom_m`,
  `top_m`, `lifts`) and the ways themselves (name, kind, line). The script reads the kilometres and the ways; the
  server writes the key figures in the header of the page itself. The
  answer is the domain file of the station, which is in the binary: see [Ski domains](#ski-domains). The server asks
  no other service for it, and a browser keeps it a day.
- `/api/summary/{slug}/{lang}` answers the title, the introduction, the address and the language (`lang`) of the
  article the Wikipedia of that language finds, at `https://{lang}.wikipedia.org/w/api.php`, or of the next language
  that has one (text under CC BY-SA, credited on the page with a link to the article). The server refuses an article
  whose address is not on the Wikipedia it asked. It is kept a week, in the browser and in the Worker cache. A failure is a `502`, a station
  without an article a `404`; neither is stored, and the page then shows "Description indisponible." The route waits
  10 seconds for Wikipedia.
- Every request to another service carries `User-Agent: ubac/<version> (https://github.com/nlamirault/ubac)`.

The cache is local to each Cloudflare data center. Cloudflare documents it as working for a Worker on a custom
domain or a route; on a `*.workers.dev` address its operations may have no effect, and every request is then a
`miss`. The local server (`make run`) has no Cache API: it sends the same headers and calls upstream on every request.

### Security headers

Every answer carries the same security headers: pages, files, API answers, errors and unknown addresses. One layer
of the router sets them (`security_headers`, in `crates/ubac-web/src/security.rs`), so the local server and the Worker send the same ones.
An answer that the Worker takes from its cache receives them again when it leaves.

| Header                      | Value                                                 | Why                                                                             |
| --------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------- |
| `Content-Security-Policy`   | see below                                             | The browser only loads and calls what the site names.                           |
| `X-Content-Type-Options`    | `nosniff`                                             | The browser keeps to the `Content-Type` of an answer.                           |
| `Referrer-Policy`           | `strict-origin-when-cross-origin`                     | Another site learns the origin of a page, never its path.                       |
| `Strict-Transport-Security` | `max-age=31536000`                                    | A browser that came over HTTPS keeps to HTTPS for a year.                       |
| `Permissions-Policy`        | camera, microphone, geolocation, sensors… all refused | The pages use none of these features, but the map page: `geolocation=(self)`.   |
| `X-Frame-Options`           | `DENY`                                                | Same rule as `frame-ancestors 'none'`, for the browsers that do not read it.    |

`Strict-Transport-Security` has no `includeSubDomains` and no `preload`: both commit the whole domain the Worker is
attached to. Browsers ignore the header over plain HTTP, so `make run` sends it without effect.

The policy, built by `content_security_policy` in `crates/ubac-web/src/security.rs`:

| Directive                                              | Sources                                           | Why                                                              |
| ------------------------------------------------------ | ------------------------------------------------- | ---------------------------------------------------------------- |
| `default-src`, `script-src`, `style-src`, `font-src`   | `'self'`                                          | No inline script or style, no `eval`, no third-party origin.     |
| `worker-src`                                           | `'self'`                                          | The worker of MapLibre is a file of the site.                    |
| `img-src`                                              | `'self' data: blob:`, the map sources             | Icons of MapLibre (`data:`), tiles loaded as images.             |
| `connect-src`                                          | `'self'`, the map sources                         | Forecasts, pistes, summary, tiles and map style: from the site.  |
| `object-src`, `base-uri`, `form-action`                | `'none'`                                          | The pages have no plugin, no `<base>` and no form.               |
| `frame-ancestors`                                      | `'none'`                                          | No other site shows the pages in a frame.                        |

The map sources are `https://tiles.basemaps.cartocdn.com`, the one host the Carto style names for its tiles, sprite
and glyphs, and `https://tiles.mapterhorn.com`, the [Mapterhorn](https://mapterhorn.com/) terrain tiles of the 3D
view, plus the MapTiler satellite tiles when the server has a [MapTiler key](#maptiler-key) and the hosts of the
[Winter basemap](#basemap-choice). The browser calls no other service: the server asks Open-Meteo and the three Wikipedias, so the policy names none of them and did not
change with the languages.

To keep `script-src` and `style-src` at `'self'`:

- MapLibre GL JS is served by the site, not by a CDN: see [assets/maplibre/README.md](assets/maplibre/README.md).
- The script of a page is a file. A page holds no `<script>` block, no `style` attribute and no `on…` attribute:
  the server gives a script its data in `data-` attributes, a color is a class of `style.css`, and the scripts set
  handlers through the DOM.
- A script that calls a new host needs that host in the policy: a test of `crates/ubac-web/src/security.rs` reads the addresses the scripts
  name and fails before a browser does.

A policy is only proven in a browser. After a change to the policy, to the map or to MapLibre, run `make run`, load
`/fr/`, `/en/country/fr`, `/es/country/fr/ground/2`, `/fr/map` and `/en/resort/gourette`, switch the station map to the 3D view and to the
satellite view, switch each map to the Winter basemap and back, and check that the console shows no
`Content-Security-Policy` message.

### Carto key

`CARTO_KEY` is optional. Without it, the server writes one log line and asks Carto for the map style with no key.

The key stays on the server. The browser loads the map style from `/map/style.json`, and the server fetches it
from Carto with the key. The key is never sent to the browser.

- **Deployed Worker**: store it as a secret with `npx wrangler secret put CARTO_KEY`. Do not put it in
  `wrangler.jsonc`.
- **Rotation**: create a new key at Carto, run `npx wrangler secret put CARTO_KEY` again with the new value, then
  revoke the old key at Carto. The new secret is live as soon as the command returns.
- **`make worker-dev`**: copy `.dev.vars.example` to `.dev.vars` and set the value there. Git ignores `.dev.vars`.
- **`make run`**: set the `CARTO_KEY` environment variable, for example `CARTO_KEY=<key> make run`.

### MapTiler key

`MAPTILER_KEY` is optional. With it, the station map has a "Vue satellite" button, which drapes the
[MapTiler satellite imagery](https://docs.maptiler.com/schema-raster/satellite/) over the map and its 3D terrain.
Without it, the server writes one log line, the map style has no satellite source and the button stays hidden.

Unlike the Carto key, this key is sent to the browser: the server writes it into the map style of
`/map/style.json`, because the browser loads the satellite tiles from MapTiler itself. What protects it is the
restriction of the key at MapTiler, not secrecy. The imagery is off on every page load and a hidden layer loads no
tile, which keeps the site within the small quota of the free MapTiler plan.

- **Origin restriction**: in the [MapTiler account](https://cloud.maptiler.com/account/keys/), give the key the
  domain of the site as its only **Allowed HTTP origin**, without protocol or port. A key with no restriction works
  from any site, on your quota. A Preview of the Worker has another domain: the imagery fails there unless that
  domain is allowed too.
- **Deployed Worker**: store it with `npx wrangler secret put MAPTILER_KEY`. Do not put it in `wrangler.jsonc` or
  in any tracked file: a secret keeps it out of the repository and lets you change it without a deployment.
- **Development**: create a second key whose allowed origins are `localhost` (the origin of `make worker-dev`) and
  `127.0.0.1` (the origin of `make run`), and never use the production key locally. MapTiler warns that such a
  rule matches any machine, so that key must not be the one of the site. For `make worker-dev`, set it in
  `.dev.vars`; for `make run`, `MAPTILER_KEY=<key> make run`.
- **Rotation**: create a new key at MapTiler with the same origin restriction, run
  `npx wrangler secret put MAPTILER_KEY` again, then delete the old key at MapTiler **two days later**. The Worker
  and the browsers each keep the map style for a day, and a stored style still holds the old key.
- **Attribution**: MapTiler requires its text credit on the map, and its logo for a free account. The map shows both
  while the imagery is visible. With a paid plan the logo is no longer required.

### Basemap choice

Every map has a button that switches from the default basemap, Carto Voyager, to the
[Winter style](https://docs.maptoolkit.org/map-styles/) of Maptoolkit, and back. It needs no key and no account.
The code is in `web/common.js` (`carteStation`).

- **Terms**: the Winter style is used under the [Community License](https://www.maptoolkit.org/tos) of
  Maptoolkit (read on 2026-12-17), which is free for "a project distributed under an Open Source
  Initiative-approved license, provided that the project itself is not operated as a commercial service". It asks
  whoever runs the site to use it in a professional or organizational capacity, not as a consumer, and forbids
  mirroring its tiles, fonts and sprites. Read the terms before deploying a copy of the site.

- **No relay**: the browser reads the style at `https://styles.maptoolkit.org/winter-<language>.json` and loads its
  tiles, glyphs and sprites from Maptoolkit. The server fetches, stores and relays nothing of Maptoolkit. The style
  exists in the three languages of the site.

- **Attribution**: with the Winter basemap the map shows the credit "© Maptoolkit © Openstreetmap", which never
  folds, and the Maptoolkit logo, 24 px high, as the
  [attribution rules](https://docs.maptoolkit.org/attribution/) ask. The logo is loaded from Maptoolkit, at the
  address of its documentation, once the Winter basemap shows.

- **Content-Security-Policy**: the hosts the Winter style names, each a constant of
  `crates/ubac-web/src/security.rs`.

  | Host                                                           | Directive                | What the style loads there                             |
  | -------------------------------------------------------------- | ------------------------ | ------------------------------------------------------ |
  | `https://styles.maptoolkit.org`                                | `connect-src`            | The style, `winter.json` and its language versions.    |
  | `https://tiles.maptoolkit.org`                                 | `connect-src`, `img-src` | The TileJSON of its sources, vector and raster tiles.  |
  | `https://fonts.maptoolkit.org`                                 | `connect-src`            | Its glyphs.                                            |
  | `https://icons.maptoolkit.org`                                 | `connect-src`, `img-src` | Its two sprites.                                       |
  | `https://www.maptoolkit.org/assets/maptoolkit-attribution.png` | `img-src`                | The logo, this one address.                            |

  The relief of the style comes from `https://tiles.mapterhorn.com`, which the 3D view already uses.

- **Relief**: the `relief` source of the site drives the 3D view on both basemaps. The Winter style shades its
  relief from the same Mapterhorn tiles.

- **Pistes**: the Winter style draws pistes and lifts itself, in other colours (no green). The OpenSnowMap piste
  tiles are drawn over them, so the legend of a station page holds.

- **Choice of the visitor**: kept in the local storage of the browser, under `ubac-basemap`, only after a click on
  the button. It is a display preference the visitor asked for: it holds no identifier, no script sends it anywhere
  and the server never sees it, so the site asks for no consent and has no banner. The About page says it is kept.

- **Failure**: when the Winter style or one of its sources cannot be read, the map shows the default basemap, a
  sentence says so and the choice is forgotten.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.
See [CONTRIBUTING](CONTRIBUTING.md)

## License

See [LICENSE](LICENSE)
