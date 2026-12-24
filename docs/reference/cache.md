# Cache

The `Cache-Control` header of every answer, and what the Worker stores. The values are constants of
`crates/ubac-web/src/cache.rs`.

## `Cache-Control` by route

| Route                                                         | `Cache-Control`                       | Constant          | Worker cache |
| ------------------------------------------------------------- | ------------------------------------- | ----------------- | ------------ |
| `/api/stations`, `/api/stations/{code}`                       | `public, max-age=3600`                | `CACHE_BULLETINS` | no           |
| `/api/forecast/{slug}`                                        | `public, max-age=1800`                | `CACHE_FORECAST`  | no           |
| `/api/summary/{slug}`, `/api/summary/{slug}/{lang}`           | `public, max-age=604800`              | `CACHE_WEEK`      | yes          |
| `/pistes/{z}/{x}/{y}`, `/map/style.json`                      | `public, max-age=86400`               | `CACHE_DAY`       | yes          |
| `/api/domain/{slug}`                                          | `public, max-age=86400`               | `CACHE_DAY`       | no           |
| `/logo.svg`, `/favicon.svg`, every permanent redirect (`308`) | `public, max-age=86400`               | `CACHE_DAY`       | no           |
| `/ubac-preview.png`, `/sitemap.xml`                           | `public, max-age=86400`               | `CACHE_DAY`       | no           |
| `/fonts/{file}`, the three `/maplibre-gl-*` files             | `public, max-age=31536000, immutable` | `CACHE_YEAR`      | no           |
| the pages, `/style.css`, the scripts                          | `public, max-age=300`                 | `CACHE_SITE`      | no           |
| a summary whose photo Commons did not give                    | `no-store`                            | `CACHE_NONE`      | no           |
| a page that lacks its forecast, its summary or its photo      | `no-store`                            | `CACHE_NONE`      | no           |
| a resort page whose avalanche bulletin ends within 5 minutes  | `no-store`                            | `CACHE_NONE`      | no           |
| `/`, the redirect by `Accept-Language`                        | `no-store`, `Vary: Accept-Language`   | `CACHE_NONE`      | no           |
| errors, unknown addresses                                     | `no-store`                            | `CACHE_NONE`      | no           |

An answer that sets no `Cache-Control` receives `no-store` (`no_store_by_default`).

## Worker cache

On Cloudflare, the Worker keeps the answers of the routes marked "yes" in the
[Cache API](https://developers.cloudflare.com/workers/runtime-apis/cache/) (`caches.default`).

| Property        | Value                                                                              |
| --------------- | ---------------------------------------------------------------------------------- |
| Stored routes   | `/api/` routes that call another service, `/pistes/`, `/map/style.json`            |
| Method          | `GET` only                                                                         |
| Key             | scheme, host and path of the address, without its query string                     |
| Stored statuses | `200` only                                                                         |
| Lifetime        | the `max-age` of the `Cache-Control` of the answer                                 |
| Scope           | local to each Cloudflare data center                                               |
| Failure         | logged; the request goes on to the router                                          |

`/api/domain/{slug}`, the forecast routes (`/api/stations`, `/api/stations/{code}`, `/api/forecast/{slug}`), which
are read from R2, and the redirects `/api/meteo/`, `/api/pistes/` and `/api/resume/` are not stored.

### `x-ubac-cache`

The answers of the stored routes carry the header `x-ubac-cache`:

| Value  | Meaning                                    |
| ------ | ------------------------------------------ |
| `hit`  | the answer comes from the Worker cache     |
| `miss` | the Worker asked the router                |

The header is absent from the other routes and from the local server.

```sh
curl -sI https://<host>/api/summary/gourette | grep -i x-ubac-cache
```

An answer taken from the cache receives the security headers of the running Worker when it leaves.

### Entries the pages read

A page is not stored. A resort page reads and fills the stored answer of `/api/summary/{slug}/{lang}`.

## Stored forecasts

The forecasts are not in the Worker cache. A forecast pass stores them, and the pages and the routes read them:

| Object                    | Read by                                                                                       |
| ------------------------- | --------------------------------------------------------------------------------------------- |
| `bulletins.json`          | `/{lang}/`, `/{lang}/country/{code}`, `/{lang}/map` and its views, `/api/stations[/{code}]`   |
| `stations/{slug}.json`    | `/{lang}/resort/{slug}`, `/api/forecast/{slug}`                                               |
| `avalanche/{source}.json` | `/{lang}/resort/{slug}`, for a resort whose area the source rates                             |

| Where        | Written by                                                | Kept in                                                   |
| ------------ | --------------------------------------------------------- | --------------------------------------------------------- |
| Cloudflare   | the Cron Triggers, `0 3 * * *` and `0 11,17 * * *` UTC    | the R2 bucket `ubac-forecasts`, bound as `ubac_forecasts` |
| Local server | `make forecasts`, `make avalanche`                        | `.cache/forecasts/`                                       |

A stored forecast of another `version` is not read: the page says that the forecast is unavailable and the route
answers `503`, until the next pass.

### Where the cache stores nothing

- The local server (`make run`) has no Cache API: it sends the same `Cache-Control` headers and calls Wikipedia,
  OpenSnowMap and Carto on every request. It never calls Open-Meteo: it reads `.cache/forecasts/`.
- On a `*.workers.dev` address, in the dashboard editor and in a Preview, the operations of the Cache API may have
  no effect: every request is a `miss`.

## Waits

| Call                                          | Wait       | Constant                 |
| --------------------------------------------- | ---------- | ------------------------ |
| A page, for Wikipedia                         | 3 seconds  | `PAGE_WIKIPEDIA_TIMEOUT` |
| `/api/summary/`, for Wikipedia                | 10 seconds | `WIKIPEDIA_TIMEOUT`      |
| Any other request of the local server         | 15 seconds | the HTTP client          |
| A forecast pass, for one answer of Open-Meteo | 60 seconds | `FETCH_TIMEOUT`          |

On Cloudflare the platform bounds the other subrequests.

## Related

- [Caching](../explanation/caching.md): why each lifetime was chosen.
