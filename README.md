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
| `/pistes/{z}/{x}/{y}`, `/map/style.json`                           | `public, max-age=86400`               | yes          |
| `/logo.svg`, `/favicon.svg`, the redirect of `/station/{n}`        | `public, max-age=86400`               | no           |
| `/fonts/{file}`                                                    | `public, max-age=31536000, immutable` | no           |
| `/`, `/pays/{code}`, `/station/{slug}`, `/style.css`, `/commun.js` | `public, max-age=300`                 | no           |
| errors, unknown addresses                                          | `no-store`                            | no           |

On Cloudflare, the Worker keeps the answers of the routes that call another service (Open-Meteo, OpenSnowMap,
Carto) in the [Cache API](https://developers.cloudflare.com/workers/runtime-apis/cache/) (`caches.default`), for the
lifetime of their `Cache-Control`. Only a `200` is stored. The key is the address without its query string. Those
answers carry `x-ubac-cache: hit` when they come from the cache and `x-ubac-cache: miss` when the Worker asked
upstream:

```sh
curl -sI https://<host>/api/meteo/gourette | grep -i x-ubac-cache
```

The cache is local to each Cloudflare data center. Cloudflare documents it as working for a Worker on a custom
domain or a route; on a `*.workers.dev` address its operations may have no effect, and every request is then a
`miss`. The local server (`make run`) has no Cache API: it sends the same headers and calls upstream on every request.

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
