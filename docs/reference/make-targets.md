# Make targets

The targets of the `Makefile`. `make` alone, or `make help`, lists them.

## Development

| Target          | Command                                                    | Effect                                         |
| --------------- | ---------------------------------------------------------- | ---------------------------------------------- |
| `check`         | `cargo check --all-features --all-targets`                 | checks that the workspace compiles             |
| `build`         | `cargo build`                                              | builds the workspace                           |
| `build-release` | `cargo build --release`                                    | builds the workspace in release mode           |
| `run`           | `cargo run --package ubac-web`                             | runs the local server, <http://127.0.0.1:3000> |
| `watch`         | `cargo watch -x check -x test -x 'run --package ubac-web'` | checks, tests and runs again on every change   |

## Data

| Target              | Command                                                                   | Writes                                                    |
| ------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------- |
| `domains`           | `cargo run --release --package ubac-openskidata`                          | `data/domains/`, for the stations of `data/stations.json` |
| `domains-catalogue` | `cargo run --release --package ubac-openskidata -- catalogue-domains`     | `.cache/domains/`, for every station of `data/stations/`  |
| `forecasts`         | `cargo run --release --package ubac-forecast`                             | `.cache/forecasts/`, the forecasts of every station       |
| `avalanche-areas`   | `cargo run --release --package ubac-avalanche -- areas`                   | `data/avalanche-areas.json`, the area of every station    |
| `avalanche`         | `cargo run --release --package ubac-avalanche -- ratings`                 | `.cache/forecasts/avalanche/`, the levels of the day      |
| `domains-publish`   | `cf r2 buckets objects upload`, once per file                             | the objects of the R2 bucket `ubac-domains`               |
| `stations`          | `cargo run --release --package ubac-openskidata -- stations $(COUNTRIES)` | `data/stations/` and `data/slugs.json`                    |
| `snow-sensors`      | `cargo run --release --package ubac-measures -- sensors`                  | `data/snow-sensors.json`, the sensors near each station   |
| `snow-depths`       | `cargo run --release --package ubac-measures`                             | `.cache/forecasts/snow-depths.json`, the measured snow    |

`forecasts` asks Open-Meteo and takes about two minutes. The three generator targets download the OpenSkiData dump to `.cache/openskidata/` at most once a day.
`avalanche-areas` downloads the shapes of the EAWS micro-regions at the pinned tag to `.cache/eaws-regions/` once; `avalanche` asks the SLF and Lauegi, one request each.

`snow-sensors` downloads the lists of the sensors of Météo-France, SLF and ARPA Lombardia, and `snow-depths` their
latest measures: a few seconds each.

| Variable       | Target            | Default                                     | Meaning                                                  |
| -------------- | ----------------- | ------------------------------------------- | -------------------------------------------------------- |
| `COUNTRIES`    | `stations`        | every country of Europe the generator lists | two-letter codes, separated by commas: `COUNTRIES=fr,es` |
| `PUBLISH_JOBS` | `domains-publish` | `3`                                         | uploads sent at once                                     |

`domains-publish` needs the Cloudflare CLI `cf`, logged in with `cf auth login` or with `CLOUDFLARE_API_TOKEN`.

## Cloudflare

| Target         | Command                                 | Effect                                           |
| -------------- | --------------------------------------- | ------------------------------------------------ |
| `worker-dev`   | `npx --yes wrangler@4 dev`              | runs the Worker locally, <http://localhost:8787> |
| `worker-check` | `npx --yes wrangler@4 deploy --dry-run` | builds the Worker without deploying it           |
| `deploy`       | `npx --yes wrangler@4 deploy`           | builds and deploys the Worker                    |

## Testing

| Target          | Command                                                           | Effect                                  |
| --------------- | ----------------------------------------------------------------- | --------------------------------------- |
| `test`          | `cargo test --all-features`                                       | runs the tests                          |
| `test-verbose`  | `cargo test --all-features -- --nocapture`                        | runs the tests and shows their output   |
| `test-coverage` | `cargo tarpaulin --all-features --out Html --output-dir coverage` | writes a coverage report in `coverage/` |

## Quality

| Target       | Command                                                    | Effect                                                     |
| ------------ | ---------------------------------------------------------- | ---------------------------------------------------------- |
| `fmt`        | `cargo fmt --all`                                          | formats the code                                           |
| `fmt-check`  | `cargo fmt --all -- --check`                               | checks the formatting                                      |
| `clippy`     | `cargo clippy --all-features --all-targets -- -D warnings` | runs the linter; a warning is an error                     |
| `audit`      | `cargo audit`                                              | looks for known vulnerabilities                            |
| `outdated`   | `cargo outdated`                                           | lists outdated dependencies                                |
| `lint`       | `prek run -a`                                              | runs every hook of `.pre-commit-config.yaml` on every file |
| `pre-commit` | `lint`, then `test`                                        | runs the hooks and the tests                               |

## Documentation

| Target     | Command                                     | Effect                                |
| ---------- | ------------------------------------------- | ------------------------------------- |
| `doc`      | `cargo doc --no-deps --all-features`        | writes the rustdoc of the four crates |
| `doc-open` | `cargo doc --no-deps --all-features --open` | writes the rustdoc and opens it       |

## Maintenance

| Target          | Command                                                                                                       | Effect                         |
| --------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------ |
| `clean`         | `cargo clean`                                                                                                 | removes the build artifacts    |
| `update`        | `cargo update`                                                                                                | updates `Cargo.lock`           |
| `install-tools` | `rustup component add rustfmt clippy`, `cargo install cargo-audit cargo-outdated cargo-watch cargo-tarpaulin` | installs the development tools |

## Continuous integration

| Workflow                                | Runs                                                                                              |
| --------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `.github/workflows/build-rust.yml`      | formatting, clippy, build, tests, `cargo audit`, and a check of the Worker for wasm32             |
| `.github/workflows/prek.yml`            | the hooks of `.pre-commit-config.yaml`                                                            |
| `.github/workflows/publish-domains.yml` | `make domains-catalogue` then `make domains-publish`, on Mondays at 04:17 UTC and on a manual run |
