# Crates

The repository is a Cargo workspace of five crates, under `crates/`. They share one version, set in the root
`Cargo.toml`.

| Crate              | Kind                                         | Targets                                    | Depends on                                                      |
| ------------------ | -------------------------------------------- | ------------------------------------------ | --------------------------------------------------------------- |
| `ubac-core`        | library                                      | native and wasm32                          | none of the others                                              |
| `ubac-forecast`    | library and binary                           | library: native and wasm32; binary: native | `ubac-core`                                                     |
| `ubac-avalanche`   | library and binary                           | library: native and wasm32; binary: native | `ubac-core`, `ubac-forecast`                                    |
| `ubac-measures`    | library and binary                           | library: native and wasm32; binary: native | `ubac-core`                                                     |
| `ubac-openskidata` | library and binary                           | native only                                | `ubac-core`                                                     |
| `ubac-web`         | library (`cdylib`, `rlib`) and binary `ubac` | native and wasm32                          | `ubac-core`, `ubac-forecast`, `ubac-avalanche`, `ubac-measures` |

## `ubac-core`

The types every part of the project shares. It opens no socket and no file and reads no clock. The data files it
holds are embedded at compile time.

| Module     | Holds                                                                                                 |
| ---------- | ----------------------------------------------------------------------------------------------------- |
| `lang`     | `Lang`: the languages of the site, their codes, Open Graph locales, plural rules and number grouping  |
| `stations` | `Station`, `FIRST_STATIONS`, `STATIONS`, the country names, `station_par_slug`, `stations_in_country` |
| `domain`   | `SkiDomain`, `DomainWay`, `WayCategory`, `KeyFigures`, `SkimapId`, `DumpTime`: a domain file          |
| `status`   | `Timestamp`, and the report and the trait of a provider of the state of lifts and pistes              |

`USER_AGENT` is the `User-Agent` of every request of the project.

## `ubac-forecast`

The forecast pass: the Open-Meteo requests and answers, the stored format, and the pass that fetches the forecasts
of every station. Its library opens no socket and no file: the caller gives it the services it needs.

| Item                 | Role                                                                                           |
| -------------------- | ---------------------------------------------------------------------------------------------- |
| `open_meteo`         | the query, `forecast_url`, `parse_forecasts`, `Forecast`                                       |
| `Altitudes`, `Level` | the altitudes a station is asked at: its reference, or the bottom and the top of its pistes    |
| `Asked`              | the stations a pass asks: every one, or every one but the small resorts (`is_small_resort`)    |
| `Bulletins`          | the stored bulletins of every station, `bulletins.json`, read from the answers of the stations |
| `StationWeather`     | the stored forecast of a station, `stations/{slug}.json`: the answer of `/api/forecast/{slug}` |
| `pass::Services`     | what a pass needs from its caller: `fetch`, `store`, `load`, `pause`, `now`                    |
| `pass::targets`      | the stations of a pass, each marked asked or not                                               |
| `pass::run`          | one pass over the stations given; returns a `PassReport` with what failed                      |

The binary `ubac-forecast` runs a pass over every station and writes `.cache/forecasts/`: `make forecasts`. The
Worker runs the same pass from its `scheduled` entry point, over the stations the Cron Trigger that fired asks.

## `ubac-avalanche`

The avalanche danger level of the day: the area of each station, and the pass that fetches the bulletins. Its library
opens no socket and no file: a pass takes the `Services` of `ubac-forecast`.

| Item                                 | Role                                                                                       |
| ------------------------------------ | ------------------------------------------------------------------------------------------ |
| `Level`                              | the five levels of the European scale; a region not rated has none                         |
| `Source`                             | the services read, the SLF and Lauegi: URL, regions, key, credit, page of the bulletin     |
| `Ratings`, `RegionRating`            | the stored ratings of a source, `avalanche/{source}.json`, and the reading of a region now |
| `pass::run`                          | one pass over the sources given; returns a `PassReport` with what failed                   |
| `areas::AREAS`, `areas::area_of`     | the micro-region of each station and its names, from `data/avalanche-areas.json`           |
| `shapes::read_shapes`, `build_areas` | the shapes of the micro-regions and the area of each station read from them                |

The binary `ubac-avalanche` takes one command:

| Arguments | Effect                                                                                       |
| --------- | -------------------------------------------------------------------------------------------- |
| `areas`   | writes `data/avalanche-areas.json`: `make avalanche-areas`                                   |
| `ratings` | runs the avalanche pass and writes `.cache/forecasts/avalanche/`: `make avalanche`           |

The Worker runs the same pass from its `scheduled` entry point, before the forecast pass.

## `ubac-measures`

The snow measured near each station (issue #123): the readers of the answers of the three networks, the sensors of each
station, the stored format of the measures, and the pass that fetches them. Its library opens no socket and no file:
the caller gives it the services it needs.

| Item             | Role                                                                                                  |
| ---------------- | ----------------------------------------------------------------------------------------------------- |
| `meteo_france`   | the posts and the yearly file of the nivo-meteorological network of Météo-France, gzip-compressed CSV |
| `slf`            | the IMIS stations of type `SNOW_FLAT` and their measures of the last 24 hours, from the API of SLF    |
| `arpa_lombardia` | the snow sensors of ARPA Lombardia and the query of their measures of the last day, from its SODA API |
| `links`          | `SensorLinks`, the sensors of each station, and `SENSOR_LINKS`, the embedded `data/snow-sensors.json` |
| `sensor`         | `Network` with the age after which its measures are not shown, `Sensor`, `SensorId`, `Reading`        |
| `stored`         | `StoredDepths`, the stored measures, `snow-depths.json`                                               |
| `pass::Services` | what a pass needs from its caller: `fetch` of bytes, `store`, `load`, `now`                           |
| `pass::run`      | one pass over the networks; returns a `PassReport` with what failed                                   |

The binary `ubac-measures` runs a pass and writes `.cache/forecasts/snow-depths.json`: `make snow-depths`. With
`sensors` it downloads the lists of the sensors and writes `data/snow-sensors.json`: `make snow-sensors`; with `links`
it writes the file again from the sensors it lists. The Worker runs the same pass from its `scheduled` entry point,
after the forecast pass.

## `ubac-openskidata`

The generator of the data files, from the OpenSkiData dump. The site does not depend on it, and it is not compiled
into the Worker.

| Item                                 | Role                                                                                      |
| ------------------------------------ | ----------------------------------------------------------------------------------------- |
| `Generator::for_repository`          | the generator of this repository: cache in `.cache/openskidata`, output in `data/domains` |
| `Generator::run`                     | writes `data/domains/`: `make domains`                                                    |
| `Generator::write_catalogue_domains` | writes `.cache/domains/`: `make domains-catalogue`                                        |
| `Generator::write_stations`          | writes `data/stations/` and `data/slugs.json`: `make stations`                            |
| `catalogue::EUROPE`                  | the country codes `make stations` covers without `COUNTRIES`                              |

The binary `ubac-openskidata` takes one optional command:

| Arguments           | Effect                                                                          |
| ------------------- | ------------------------------------------------------------------------------- |
| none                | `Generator::run`                                                                |
| `catalogue-domains` | `Generator::write_catalogue_domains`                                            |
| `stations [CODES]`  | `Generator::write_stations`, for the codes separated by commas, or for `EUROPE` |

## `ubac-web`

The site. Its public items are `routeur`, `router_with_files`, `Keys`, `DomainFiles` and `ForecastFiles`.

| Module      | Holds                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------- |
| `lib.rs`    | the router: every route of the site                                                                     |
| `main.rs`   | the local server, binary `ubac`                                                                         |
| `worker`    | the `fetch` and `scheduled` entry points of the Cloudflare Worker; compiled for wasm32 only             |
| `triggers`  | the Cron Triggers of `wrangler.jsonc` and the stations each one asks; compiled for wasm32 and the tests |
| `pages`     | the HTML pages: `home`, `country`, `station`, `full_map`, `search`, `about`, `frame`; the `sitemap`     |
| `forecast`  | `ForecastFiles`, the stored forecasts as the pages show them, and their routes                          |
| `avalanche` | the avalanche danger of the day of a station page, read from the stored ratings                         |
| `domain`    | the embedded domain files, `DomainFiles` and `/api/domain/{slug}`                                       |
| `summary`   | the Wikipedia summary and its routes                                                                    |
| `map`       | the relay of the Carto style and the relay of the OpenSnowMap piste tiles                               |
| `assets`    | the embedded files: style sheet, scripts, MapLibre, logos, preview image, fonts                         |
| `cache`     | the `Cache-Control` constants and the cache of the Worker                                               |
| `security`  | the security headers and the Content-Security-Policy                                                    |
| `i18n`      | `Messages` and the catalogues `fr`, `en`, `es`                                                          |
| `format`    | numbers, dates, plurals and rounding of each language                                                   |
| `legacy`    | the addresses of before the languages, which redirect                                                   |
| `upstream`  | the state of the router: addresses of the other services, keys, stored files, HTTP client               |

`pages::measured` writes the snow measured near a station on its page, and `measure_pass`, compiled for wasm32
only, runs the measure pass of the `scheduled` entry point after the forecast pass.

### `DomainFiles`

Where the domain file of a station without an embedded file is read from.

| Variant     | Target | Source                                                      |
| ----------- | ------ | ----------------------------------------------------------- |
| `Embedded`  | both   | nowhere: only the embedded files exist                      |
| `Directory` | native | a directory, `{slug}.json`: `.cache/domains` for `make run` |
| `Bucket`    | wasm32 | the R2 bucket bound as `ubac_domains`, object `{slug}.json` |

### `ForecastFiles`

Where the forecasts a pass stored are read from, by key: `bulletins.json` and `stations/{slug}.json`, and the
ratings of the avalanche pass, `avalanche/{source}.json`.

| Variant     | Target | Source                                                    |
| ----------- | ------ | --------------------------------------------------------- |
| `Nowhere`   | both   | nowhere: the site has no forecast                         |
| `Directory` | native | a directory: `.cache/forecasts` for `make run`            |
| `Bucket`    | wasm32 | the R2 bucket bound as `ubac_forecasts`                   |

### Outside `crates/`

| Path               | Holds                                                           |
| ------------------ | --------------------------------------------------------------- |
| `web/`             | the Askama templates (`*.html`, `*.xml`), scripts, `style.css`  |
| `assets/`          | fonts, logos, the preview image and MapLibre GL JS 5.24.2       |
| `data/`            | the data files: see [Data files](data-files.md)                 |
| `hack/`            | `worker-build.sh`, `preview-image.sh`, the header `header.txt`  |

## Related

- [Architecture](../explanation/architecture.md): why the workspace is cut this way.
