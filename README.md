# ubac

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://github.com/nlamirault/ubac/blob/main/LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/nlamirault/ubac/badge)](https://scorecard.dev/viewer/?uri=github.com/nlamirault/ubac)

## Features

## Run locally

```sh
make run          # native server, http://127.0.0.1:3000
make worker-dev   # Cloudflare Worker, http://localhost:8787
```

## Deploy

The site runs as a Cloudflare Worker: the axum router of `src/lib.rs`, compiled to WebAssembly by
`worker-build`. The Rust toolchain is pinned in `rust-toolchain.toml`: its version, the
`wasm32-unknown-unknown` target, rustfmt and clippy. The build command is `hack/worker-build.sh`: it installs
rustup when `cargo` is missing, as on Cloudflare Workers Builds, then the pinned toolchain with
`rustup toolchain install` (rustup 1.28 or later). Deploying also needs `npx`.

```sh
make worker-check   # build only
make deploy         # build and deploy
```

### Cache

Every answer carries a `Cache-Control` header.

| Route                                                              | `Cache-Control`                       | Worker cache |
| ------------------------------------------------------------------ | ------------------------------------- | ------------ |
| `/api/stations`, `/api/stations/{code}`, `/api/meteo/{slug}`       | `public, max-age=1800`                | yes          |
| `/api/pistes/{slug}`, `/api/resume/{slug}`                         | `public, max-age=604800`              | yes          |
| `/pistes/{z}/{x}/{y}`, `/map/style.json`                           | `public, max-age=86400`               | yes          |
| `/logo.svg`, `/favicon.svg`, the redirect of `/station/{n}`        | `public, max-age=86400`               | no           |
| `/fonts/{file}`, the three `/maplibre-gl-*` files                  | `public, max-age=31536000, immutable` | no           |
| `/`, `/pays/{code}`, `/station/{slug}`, `/style.css`, the scripts  | `public, max-age=300`                 | no           |
| errors, unknown addresses                                          | `no-store`                            | no           |

The scripts are `/commun.js`, shared by the pages, and one per page: `/home.js`, `/country.js` and `/station.js`.

On Cloudflare, the Worker keeps the answers of the routes that call another service (Open-Meteo, Overpass,
Wikipedia, OpenSnowMap, Carto) in the [Cache API](https://developers.cloudflare.com/workers/runtime-apis/cache/) (`caches.default`), for the
lifetime of their `Cache-Control`. Only a `200` is stored. The key is the address without its query string. Those
answers carry `x-ubac-cache: hit` when they come from the cache and `x-ubac-cache: miss` when the Worker asked
upstream:

```sh
curl -sI https://<host>/api/meteo/gourette | grep -i x-ubac-cache
```

`/api/pistes/{slug}` and `/api/resume/{slug}` give the station page its pistes and its summary. The server asks
[Overpass](https://overpass-api.de) (OpenStreetMap data, ODbL) and the
[French Wikipedia](https://fr.wikipedia.org/w/api.php) (text under CC BY-SA, credited on the page with a link to
the article), so the browser calls the site only:

- `/api/pistes/{slug}` answers the kilometres of each kind of way and the ways themselves (name, kind, line), read
  from the Overpass answer. An answer that Overpass marks with a `remark`, a query that ran out of time, is refused.
- `/api/resume/{slug}` answers the title, the introduction and the address of the article Wikipedia finds.
- Both are kept a week, in the browser and in the Worker cache. A failure is a `502`, a station without an article a
  `404`; neither is stored, and the page then shows "Pistes indisponibles pour le moment…" or "Description
  indisponible."
- The server waits 60 seconds for Overpass and 10 seconds for Wikipedia.
- Every request to another service carries `User-Agent: ubac/<version> (https://github.com/nlamirault/ubac)`.

The public Overpass instance says it is "intended for browser-based and human-operated tools" and asks heavy users
to run their own instance. With a week of cache the site sends it a few requests per station and per week; a site
with many more stations should use another Overpass instance (`OVERPASS_ENDPOINT`, in `src/domain.rs`).

The cache is local to each Cloudflare data center. Cloudflare documents it as working for a Worker on a custom
domain or a route; on a `*.workers.dev` address its operations may have no effect, and every request is then a
`miss`. The local server (`make run`) has no Cache API: it sends the same headers and calls upstream on every request.

### Security headers

Every answer carries the same security headers: pages, files, API answers, errors and unknown addresses. One layer
of the router sets them (`security_headers`, in `src/security.rs`), so the local server and the Worker send the same ones.
An answer that the Worker takes from its cache receives them again when it leaves.

| Header                      | Value                                                 | Why                                                                             |
| --------------------------- | ----------------------------------------------------- | ------------------------------------------------------------------------------- |
| `Content-Security-Policy`   | see below                                             | The browser only loads and calls what the site names.                           |
| `X-Content-Type-Options`    | `nosniff`                                             | The browser keeps to the `Content-Type` of an answer.                           |
| `Referrer-Policy`           | `strict-origin-when-cross-origin`                     | Another site learns the origin of a page, never its path.                       |
| `Strict-Transport-Security` | `max-age=31536000`                                    | A browser that came over HTTPS keeps to HTTPS for a year.                       |
| `Permissions-Policy`        | camera, microphone, geolocation, sensors… all refused | The pages use none of these features.                                           |
| `X-Frame-Options`           | `DENY`                                                | Same rule as `frame-ancestors 'none'`, for the browsers that do not read it.    |

`Strict-Transport-Security` has no `includeSubDomains` and no `preload`: both commit the whole domain the Worker is
attached to. Browsers ignore the header over plain HTTP, so `make run` sends it without effect.

The policy, built by `content_security_policy` in `src/security.rs`:

| Directive                                              | Sources                                           | Why                                                              |
| ------------------------------------------------------ | ------------------------------------------------- | ---------------------------------------------------------------- |
| `default-src`, `script-src`, `style-src`, `font-src`   | `'self'`                                          | No inline script or style, no `eval`, no third-party origin.     |
| `worker-src`                                           | `'self'`                                          | The worker of MapLibre is a file of the site.                    |
| `img-src`                                              | `'self' data: blob:`, the map sources             | Icons of MapLibre (`data:`), tiles loaded as images.             |
| `connect-src`                                          | `'self'`, the map sources                         | Forecasts, pistes, summary, tiles and map style: from the site.  |
| `object-src`, `base-uri`, `form-action`                | `'none'`                                          | The pages have no plugin, no `<base>` and no form.               |
| `frame-ancestors`                                      | `'none'`                                          | No other site shows the pages in a frame.                        |

The map sources are `https://tiles.basemaps.cartocdn.com`, the one host the Carto style names for its tiles, sprite
and glyphs, and `https://s3.amazonaws.com/elevation-tiles-prod/`, the terrain tiles. The browser calls no other
service: the server asks Open-Meteo, Overpass and Wikipedia.

To keep `script-src` and `style-src` at `'self'`:

- MapLibre GL JS is served by the site, not by a CDN: see [assets/maplibre/README.md](assets/maplibre/README.md).
- The script of each page is a file. A page holds no `<script>` block, no `style` attribute and no `on…` attribute;
  the scripts set styles and handlers through the DOM.
- A script that calls a new host needs that host in the policy: a test of `src/security.rs` reads the addresses the scripts
  name and fails before a browser does.

A policy is only proven in a browser. After a change to the policy, to the map or to MapLibre, run `make run`, load
`/`, `/pays/fr` and `/station/gourette`, switch the station map to the 3D view, and check that the console shows no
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

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.
See [CONTRIBUTING](CONTRIBUTING.md)

## License

See [LICENSE](LICENSE)
