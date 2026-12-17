# Crates

The repository is a Cargo workspace of three crates, under `crates/`. They share one version, set in the root
`Cargo.toml`.

| Crate              | Kind                                         | Targets           | Depends on             |
| ------------------ | -------------------------------------------- | ----------------- | ---------------------- |
| `ubac-core`        | library                                      | native and wasm32 | none of the two others |
| `ubac-openskidata` | library and binary                           | native only       | `ubac-core`            |
| `ubac-web`         | library (`cdylib`, `rlib`) and binary `ubac` | native and wasm32 | `ubac-core`            |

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

The site. Its public items are `routeur`, `router_with_domains`, `Keys` and `DomainFiles`.

| Module     | Holds                                                                                                   |
| ---------- | ------------------------------------------------------------------------------------------------------- |
| `lib.rs`   | the router: every route of the site                                                                     |
| `main.rs`  | the local server, binary `ubac`                                                                         |
| `worker`   | the `fetch` entry point of the Cloudflare Worker; compiled for wasm32 only                              |
| `pages`    | the HTML pages: `home`, `country`, `station`, `full_map`, `search`, `about`, and the `frame` they share |
| `forecast` | the Open-Meteo requests, the bulletins and their routes                                                 |
| `domain`   | the embedded domain files, `DomainFiles` and `/api/domain/{slug}`                                       |
| `summary`  | the Wikipedia summary and its routes                                                                    |
| `map`      | the relay of the Carto style and the relay of the OpenSnowMap piste tiles                               |
| `assets`   | the embedded files: style sheet, scripts, MapLibre, logos, fonts                                        |
| `cache`    | the `Cache-Control` constants and the cache of the Worker                                               |
| `security` | the security headers and the Content-Security-Policy                                                    |
| `i18n`     | `Messages` and the catalogues `fr`, `en`, `es`                                                          |
| `format`   | numbers, dates, plurals and rounding of each language                                                   |
| `legacy`   | the addresses of before the languages, which redirect                                                   |
| `upstream` | the state of the router: addresses of the other services, keys, clock, HTTP client                      |

### `DomainFiles`

Where the domain file of a station without an embedded file is read from.

| Variant     | Target | Source                                                      |
| ----------- | ------ | ----------------------------------------------------------- |
| `Embedded`  | both   | nowhere: only the embedded files exist                      |
| `Directory` | native | a directory, `{slug}.json`: `.cache/domains` for `make run` |
| `Bucket`    | wasm32 | the R2 bucket bound as `ubac_domains`, object `{slug}.json` |

### Outside `crates/`

| Path               | Holds                                                           |
| ------------------ | --------------------------------------------------------------- |
| `web/`             | the Askama templates (`*.html`), the scripts and `style.css`    |
| `assets/`          | the fonts, the logos and MapLibre GL JS 5.24.2                  |
| `data/`            | the data files: see [Data files](data-files.md)                 |
| `hack/`            | `worker-build.sh` and the license header `header.txt`           |

## Related

- [Architecture](../explanation/architecture.md): why the workspace is cut this way.
