# Configuration

What configures the site: the Worker file, the two optional keys, the toolchain and the limits written in the code.

## `wrangler.jsonc`

At the root of the repository, where `npx wrangler` runs. Its paths are relative to it.

| Key                         | Value                            | Meaning                                                                    |
| --------------------------- | -------------------------------- | -------------------------------------------------------------------------- |
| `name`                      | `ubac`                           | name of the Worker                                                         |
| `main`                      | `crates/ubac-web/build/index.js` | the JavaScript shim `worker-build` writes, next to the Wasm module         |
| `compatibility_date`        | `2026-12-01`                     | Workers runtime compatibility date                                         |
| `build.command`             | `./hack/worker-build.sh`         | builds the Worker                                                          |
| `build.watch_dir`           | `crates/ubac-web/src`            | `wrangler dev` builds again when a file there changes                      |
| `observability.enabled`     | `true`                           | Workers observability                                                      |
| `previews`                  | `{}`                             | required by `npx wrangler preview`; a Preview takes the top-level settings |
| `r2_buckets[0].bucket_name` | `ubac-domains`                   | R2 bucket of the domain files of the catalogue                             |
| `r2_buckets[0].binding`     | `ubac_domains`                   | name the Worker reads the bucket under (`BUCKET_BINDING`)                  |
| `r2_buckets[1].bucket_name` | `ubac-forecasts`                 | R2 bucket of the forecasts a pass stores                                   |
| `r2_buckets[1].binding`     | `ubac_forecasts`                 | name the Worker reads and writes that bucket under                         |
| `triggers.crons[0]`         | `0 3 * * *`                      | the forecast pass of every station, in UTC: 04:00 in Paris in winter       |
| `triggers.crons[1]`         | `0 11,17 * * *`                  | the passes without the small resorts: 12:00 and 18:00 in Paris in winter   |

The file holds no `vars` entry.

## Keys

Both are optional. An absent or empty key is logged once: stderr locally, the Worker console on Cloudflare.

| Name           | Used by           | Sent to the browser | Without it                                             |
| -------------- | ----------------- | ------------------- | ------------------------------------------------------ |
| `CARTO_KEY`    | `/map/style.json` | no                  | the Carto style is requested without a key             |
| `MAPTILER_KEY` | `/map/style.json` | yes, in the style   | the style has no `satellite` source                    |

Where each target reads them:

| Target            | Source                                                         |
| ----------------- | -------------------------------------------------------------- |
| Deployed Worker   | Worker secrets: `npx wrangler secret put <NAME>`               |
| `make worker-dev` | `.dev.vars`, which git ignores; template `.dev.vars.example`   |
| `make run`        | environment variables                                          |

## Local server

`make run` runs the binary `ubac` of `crates/ubac-web`.

| Setting      | Value                                                                     |
| ------------ | ------------------------------------------------------------------------- |
| Address      | `127.0.0.1:3000`                                                          |
| Domain files | `.cache/domains/` when the directory exists, the embedded files otherwise |
| Cache        | none                                                                      |

## Toolchain

| File                          | Setting                                                                                                  |
| ----------------------------- | -------------------------------------------------------------------------------------------------------- |
| `rust-toolchain.toml`         | channel `1.100.1`, profile `minimal`, components `clippy` and `rustfmt`, target `wasm32-unknown-unknown` |
| `Cargo.toml`                  | edition `2024`, `rust-version` `1.91`, resolver `3`                                                      |
| `hack/worker-build.sh`        | `worker-build@^0.9`, run as `worker-build --release` in `crates/ubac-web`                                |
| `Makefile`                    | `wrangler@4`, through `npx --yes`                                                                        |
| `crates/ubac-web/askama.toml` | templates directory `../../web`                                                                          |

`hack/worker-build.sh` installs rustup when `cargo` is missing, then runs `rustup toolchain install`, which needs
rustup 1.28 or later.

## Limits written in the code

| Constant                    | Value | File                                     | Meaning                                                          |
| --------------------------- | ----- | ---------------------------------------- | ---------------------------------------------------------------- |
| `FORECAST_DAYS`             | 7     | `crates/ubac-forecast/src/open_meteo.rs` | days of a bulletin, today included                               |
| `STATION_FORECAST_DAYS`     | 14    | `crates/ubac-forecast/src/open_meteo.rs` | days of the forecast of a resort page                            |
| `MAX_LOCATIONS_PER_REQUEST` | 100   | `crates/ubac-forecast/src/open_meteo.rs` | locations in one request to Open-Meteo                           |
| `MIN_ALTITUDE_SPAN_M`       | 400   | `crates/ubac-forecast/src/altitudes.rs`  | span above which a resort is asked at its bottom and top         |
| `SMALL_RESORT_KM`           | 5 km  | `crates/ubac-forecast/src/asked.rs`      | pistes under which a resort is asked by the pass of 03:00 only   |
| `STRONG_GUST_KMH`           | 60    | `crates/ubac-web/src/forecast.rs`        | gusts above which a day is marked as strong wind                 |
| `SNOWY_DAY_CM`              | 0.5   | `crates/ubac-web/src/forecast.rs`        | new snow from which a day is set apart and named as coming snow  |
| `CLEAR_SKY_CODE`            | 0     | `crates/ubac-web/src/format.rs`          | weather code of a day the sentence of the week calls clear       |
| `STATION_WEATHER_VERSION`   | 4     | `crates/ubac-forecast/src/station.rs`    | version of the answer of `/api/forecast/{slug}`                  |
| `ZOOM_MAX`                  | 18    | `crates/ubac-web/src/map.rs`             | finest zoom of the piste tiles                                   |
| `SATELLITE_MAX_ZOOM`        | 22    | `crates/ubac-web/src/map.rs`             | finest zoom of the satellite tiles                               |
| `MAX_RESULTS`               | 60    | `crates/ubac-web/src/pages/search.rs`    | stations a search lists                                          |
| `MAX_QUERY_CHARS`           | 64    | `crates/ubac-web/src/pages/search.rs`    | characters of a search query                                     |
| `DOWNLOAD_INTERVAL`         | 24 h  | `crates/ubac-openskidata/src/lib.rs`     | shortest time between two requests of the dump                   |
| `NETWORK_PATIENCE`          | 60 s  | `crates/ubac-openskidata/src/lib.rs`     | wait for a connection to OpenSkiData and for each part of a file |
| `RADIUS_M`                  | 15 km | `crates/ubac-measures/src/links.rs`      | distance within which a sensor belongs to a resort               |
| `ALTITUDE_MARGIN_M`         | 200   | `crates/ubac-measures/src/links.rs`      | metres a sensor may stand below the pistes or above them         |
| `ALTITUDE_SPREAD_M`         | 500   | `crates/ubac-measures/src/links.rs`      | metres around the altitude of a resort without its piste ends    |
| `Network::max_age_ms`       | 72 h  | `crates/ubac-measures/src/sensor.rs`     | age after which a measure of Météo-France is not shown           |
| `Network::max_age_ms`       | 24 h  | `crates/ubac-measures/src/sensor.rs`     | age after which a measure of SLF or ARPA Lombardia is not shown  |
| `stored::VERSION`           | 1     | `crates/ubac-measures/src/stored.rs`     | version of `snow-depths.json`                                    |

The lifetimes of the answers and the waits are in [Cache](cache.md).

## Browser storage

| Key            | Storage       | Written                                      | Content                       |
| -------------- | ------------- | -------------------------------------------- | ----------------------------- |
| `ubac-basemap` | local storage | after a click on the basemap button of a map | the basemap the visitor chose |

## Related

- [Deploy the Worker](../how-to/deploy-the-worker.md)
- [Configure the map keys](../how-to/configure-map-keys.md)
