# Run the site locally

This guide runs ubac on your machine with the data the Worker reads in production: the forecasts, the avalanche
danger, the measured snow, the ski domains and the map keys. For a first run, follow the
[tutorial](../tutorials/getting-started.md).

## Before you start

- `make` and [rustup](https://rustup.rs/). The first build installs the toolchain of `rust-toolchain.toml`.
- A connection to the Internet: the data comes from Open-Meteo, the avalanche services and the snow networks.
- For the Worker only: `npx` (Node.js). The commands run `npx --yes wrangler@4`.

You need no Cloudflare account and no key.

## Choose a server

Two local servers run the same router. They share no data: filling one leaves the other empty.

| Server            | Address                 | Runs                                   | Reads the forecasts from          |
| ----------------- | ----------------------- | -------------------------------------- | --------------------------------- |
| `make run`        | <http://127.0.0.1:3000> | a native binary, built from `ubac-web` | `.cache/forecasts/`               |
| `make worker-dev` | <http://localhost:8787> | the Worker, in the Workers runtime     | a local copy of R2, `.wrangler/`  |

Use `make run` to work on the pages. Use the Worker to check what only the Worker does: the WebAssembly build, the R2
bindings and the scheduled handler. Git ignores `.cache/` and `.wrangler/`.

## Run the native server

1. Fetch the forecasts of every resort:

    ```sh
    make forecasts
    ```

    The command runs the forecast pass of the Worker and writes its answers to `.cache/forecasts/`. It spaces its
    requests and takes a few minutes. It ends with a line that starts with `forecast pass:` and ends with
    `0 failures`. Each run counts against the free quota of Open-Meteo for your IP address: see
    [The quota](../explanation/forecasts.md#the-quota).

2. Optional: fetch the other data of the resort pages. Each command takes a few seconds and writes to
   `.cache/forecasts/` too.

    ```sh
    make avalanche     # the avalanche danger of the day, from the SLF and Lauegi
    make snow-depths   # the snow measured near each resort
    ```

3. Optional: write the domain file of every resort of the catalogue to `.cache/domains/`. Without it, only the
   resorts with an embedded file in `data/domains/` show their ski domain. The command downloads the OpenSkiData
   dump first, at most once a day.

    ```sh
    make domains-catalogue
    ```

4. Start the server:

    ```sh
    make run
    ```

    The terminal shows `Ouvrez http://127.0.0.1:3000`. If it also shows a line that starts with `No forecast:`,
    step 1 did not write `.cache/forecasts/`. The lines about `CARTO_KEY` and `MAPTILER_KEY` are expected without
    keys.

5. Open <http://127.0.0.1:3000/en/country/fr>. The page lists the resorts of France and shows their map.

To see the satellite view, set the MapTiler key as an environment variable: `MAPTILER_KEY=<key> make run`. Use a
development key, never the key of the site: see
[Use a MapTiler key in development](configure-map-keys.md#use-a-maptiler-key-in-development).

### Refresh the data

The server reads the files on every request. Run `make forecasts`, `make avalanche` or `make snow-depths` again
while it runs: the next page shows the new data.

The server looks for `.cache/forecasts/` and `.cache/domains/` once, when it starts. Restart it after the first run
of `make forecasts` or `make domains-catalogue`.

### See a change of the code

The templates, the styles and the scripts are compiled into the binary. Stop the server with `Ctrl+C` and run
`make run` again, or run `make watch`, which checks, tests and restarts the server on every change. `make watch`
needs `cargo-watch`, from `make install-tools`.

The pages, the styles and the scripts are sent with `max-age=300`: reload without the browser cache to see a change
at once.

## Run the Worker locally

1. Optional: copy `.dev.vars.example` to `.dev.vars` and set the map keys there. Git ignores `.dev.vars`.

2. Start the Worker with the route that triggers its scheduled handler:

    ```sh
    npx --yes wrangler@4 dev --test-scheduled
    ```

    `make worker-dev` runs the same command without `--test-scheduled`. The first build compiles the Worker to
    WebAssembly. The site answers at <http://localhost:8787>.

3. In a second terminal, trigger the pass of 03:00 UTC, which asks every resort:

    ```sh
    curl 'http://localhost:8787/__scheduled?cron=0+3+*+*+*'
    ```

    One trigger runs the three passes of the Worker in turn: the avalanche danger, the forecasts, then the measured
    snow. They write to the local copy of the bucket `ubac-forecasts`, not to Cloudflare. Follow them in the first
    terminal: the forecast pass logs a line that starts with `forecast pass:`. It takes a few minutes and costs as
    many Open-Meteo calls as `make forecasts`. The expression `0 11,17 * * *` runs the pass that leaves the small
    resorts out.

4. Open <http://localhost:8787/en/country/fr>.

The local copy of the buckets stays in `.wrangler/state/` from one run of `wrangler dev` to the next: trigger the
pass again only to refresh the forecasts. The local bucket `ubac-domains` stays empty, so only the resorts with an
embedded domain file show their ski domain.

### See a change of the code

`wrangler dev` builds the Worker again when a file of `crates/ubac-web/src` changes. It does not watch `web/`: after
a change of a template, a style or a script, touch a file of the crate.

```sh
touch crates/ubac-web/src/assets.rs
```

## Keep your machine away from production

These commands act on the Cloudflare account, not on a local copy. None of them is needed to run the site locally:

- `make deploy` deploys the Worker.
- `make domains-publish` uploads the domain files to the bucket `ubac-domains`.
- `npx wrangler r2 object put --remote` writes to a bucket of the account.
- `npx wrangler dev --remote` runs the Worker on Cloudflare, with access to the production resources: a pass
  triggered there would write to them.

## If a page lists no resort

The country page lists no resort and its map says "Map unavailable.", or a resort page says "Forecast unavailable for
the moment.": the server has no forecast.

- With `make run`, run `make forecasts`, then restart the server if it started before `.cache/forecasts/` existed.
- With the Worker, trigger the scheduled handler (step 3).

## If the forecasts disappear after a pull

A change of the format of the stored forecasts changes their `version`, and a forecast of another `version` is not
read: the pages say that the forecast is unavailable. Run `make forecasts` again, or trigger the scheduled handler.
See [Stored forecasts](../reference/cache.md#stored-forecasts).

## If `make forecasts` ends with failures

Open-Meteo refused a request, most often because of its quota (`429 Too Many Requests`). The command stops with an
error, and what it could not write keeps the forecast of the run before. Wait a few minutes, then run it again.

## If `make run` says `Address already in use`

The native server listens on `127.0.0.1:3000`, an address written in the code. Stop the program that holds the port
(`lsof -i :3000` names it), or run the Worker instead.

## Related

- [Getting started](../tutorials/getting-started.md): the first run, step by step.
- [Make targets](../reference/make-targets.md): every target and what it writes.
- [Cache](../reference/cache.md): where the forecasts are stored, locally and on Cloudflare.
- [Forecasts](../explanation/forecasts.md): why no page view asks Open-Meteo.
- [Configure the map keys](configure-map-keys.md)
