# Getting started with ubac

In this tutorial we run ubac on our own machine, read the snow bulletin of a resort in two languages, and ask the
site for the ski domain of that resort as JSON. At the end the test suite runs, and we know where each piece of the
site lives.

It takes about fifteen minutes, most of it the first compilation.

## What we need

- `git` and `make`.
- [rustup](https://rustup.rs/). The repository pins its own Rust toolchain in `rust-toolchain.toml`: rustup installs
  it by itself on the first build.
- A connection to the Internet: the forecasts come from Open-Meteo.

We need no Cloudflare account and no key.

## Step 1: get the code

```sh
git clone https://github.com/nlamirault/ubac.git
cd ubac
```

## Step 2: fetch the forecasts and start the site

```sh
make forecasts
```

The command asks Open-Meteo for the forecasts of every resort and writes them to `.cache/forecasts/`. It spaces
its requests and takes about two minutes. When it is done, the terminal shows a line that starts with
`forecast pass:` and ends with `0 failures`.

```sh
make run
```

The first build compiles the site. When it is done, the terminal shows:

```text
Ouvrez http://127.0.0.1:3000
CARTO_KEY is missing or empty: the Carto style is requested without a key
MAPTILER_KEY is missing or empty: the map has no satellite imagery
```

The two last lines are expected: both keys are optional and we have none. Leave this terminal open: the server
runs in it.

## Step 3: open the home page

Open <http://127.0.0.1:3000/> in a browser.

The address bar now shows `http://127.0.0.1:3000/fr/`, `/en/` or `/es/`: the site sent us to the home page in the
language our browser asks for. We see the bulletin of the day, with one figure of fresh snow per resort.

The local server never asks Open-Meteo: it reads the forecasts `make forecasts` wrote. If a page says "Forecast
unavailable for the moment.", that command did not run: stop the server, run it, and start the server again.

## Step 4: read the bulletin of a resort

Open <http://127.0.0.1:3000/en/resort/gourette>.

This is the page of Gourette, in the Pyrenees. We see the current conditions, the forecast of the week at the bottom
and at the top of the pistes, the map with its pistes and lifts, and an introduction that comes from Wikipedia.

Now replace `/en/` by `/fr/` in the address: <http://127.0.0.1:3000/fr/resort/gourette>. The same page is in French.
Only the first segment of the address changed.

## Step 5: change the measure and the day

Open <http://127.0.0.1:3000/en/country/fr>. The page lists the resorts of France, sorted by the fresh snow of today.

Now open the map of every resort: <http://127.0.0.1:3000/en/map>. Click "Snow depth", then a day of the week. After
each click, look at the path of the address:

```text
/en/map
/en/map/ground
/en/map/ground/2
```

Each view of the map has its own address.

## Step 6: ask the site for JSON

In a second terminal, ask for the headers of the ski domain of Gourette:

```sh
curl -sI http://127.0.0.1:3000/api/domain/gourette
```

The answer starts with:

```text
HTTP/1.1 200 OK
content-type: application/json
cache-control: public, max-age=86400
```

Now read the start of the body:

```sh
curl -s http://127.0.0.1:3000/api/domain/gourette | head -c 180
```

```json
{"km":{"novice":4.499,"easy":9.921,"intermediate":12.817,"advanced":2.292,"autre":0.013,"remontee":8.276},"skimap":"863","bottom_m":1353,"top_m":2455,"lifts":12,
```

These are the figures the header of the resort page showed in step 4: pistes from 1 353 m to 2 455 m, and 12 lifts.
The page and the API read the same file, `data/domains/gourette.json`.

## Step 7: run the tests

Stop the server with `Ctrl+C`, then run:

```sh
make test
```

The run ends with `test result: ok` for each crate. The tests call no other service: they read answers recorded in
`crates/ubac-web/tests/fixtures/`.

## What we did

We ran the site, followed a redirect by language, read a resort page in two languages, walked through the views of
a country, read a domain file through the API and ran the tests.

## Where to go next

- To run the site with the avalanche danger, the measured snow and every ski domain, or in the Workers runtime:
  [Run the site locally](../how-to/run-the-site-locally.md).
- To put the site online: [Deploy the Worker](../how-to/deploy-the-worker.md).
- To see every address the site answers: [Routes](../reference/routes.md).
- To understand how the pieces fit: [Architecture](../explanation/architecture.md).
