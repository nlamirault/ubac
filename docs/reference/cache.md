# Cache

The `Cache-Control` header of every answer, and what the Worker stores. The values are constants of
`crates/ubac-web/src/cache.rs`.

## `Cache-Control` by route

| Route                                                         | `Cache-Control`                       | Constant          | Worker cache |
| ------------------------------------------------------------- | ------------------------------------- | ----------------- | ------------ |
| `/api/stations`, `/api/stations/{code}`                       | `public, max-age=3600`                | `CACHE_BULLETINS` | yes          |
| `/api/forecast/{slug}`                                        | `public, max-age=1800`                | `CACHE_FORECAST`  | yes          |
| `/api/summary/{slug}`, `/api/summary/{slug}/{lang}`           | `public, max-age=604800`              | `CACHE_WEEK`      | yes          |
| `/pistes/{z}/{x}/{y}`, `/map/style.json`                      | `public, max-age=86400`               | `CACHE_DAY`       | yes          |
| `/api/domain/{slug}`                                          | `public, max-age=86400`               | `CACHE_DAY`       | no           |
| `/logo.svg`, `/favicon.svg`, every permanent redirect (`308`) | `public, max-age=86400`               | `CACHE_DAY`       | no           |
| `/fonts/{file}`, the three `/maplibre-gl-*` files             | `public, max-age=31536000, immutable` | `CACHE_YEAR`      | no           |
| the pages, `/style.css`, the scripts                          | `public, max-age=300`                 | `CACHE_SITE`      | no           |
| a page that lacks its forecast or its summary                 | `no-store`                            | `CACHE_NONE`      | no           |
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

`/api/domain/{slug}` and the redirects `/api/meteo/`, `/api/pistes/` and `/api/resume/` are not stored.

### `x-ubac-cache`

The answers of the stored routes carry the header `x-ubac-cache`:

| Value  | Meaning                                    |
| ------ | ------------------------------------------ |
| `hit`  | the answer comes from the Worker cache     |
| `miss` | the Worker asked the router                |

The header is absent from the other routes and from the local server.

```sh
curl -sI https://<host>/api/forecast/gourette | grep -i x-ubac-cache
```

An answer taken from the cache receives the security headers of the running Worker when it leaves.

### Entries the pages read

A page is not stored. It reads and fills the stored answer of the `/api/` route that holds its data:

| Page                                                                | Entry                                                   |
| ------------------------------------------------------------------- | ------------------------------------------------------- |
| `/{lang}/`, `/{lang}/country/{code}`, `/{lang}/map` and their views | `/api/stations`                                         |
| `/{lang}/resort/{slug}`                                             | `/api/forecast/{slug}` and `/api/summary/{slug}/{lang}` |

A stored forecast of another `version`, or of other altitudes than the ones the station is asked at, is asked again.

### Where the cache stores nothing

- The local server (`make run`) has no Cache API: it sends the same `Cache-Control` headers and calls the other
  services on every request. Several pages loaded within a few seconds were answered `429 Too Many Requests` by
  Open-Meteo on 2026-12-17; the pages then say that the forecast is unavailable.
- On a `*.workers.dev` address, in the dashboard editor and in a Preview, the operations of the Cache API may have
  no effect: every request is a `miss`.

## Waits

| Call                                        | Wait        | Constant                 |
| ------------------------------------------- | ----------- | ------------------------ |
| A page, for Open-Meteo                      | 4 seconds   | `PAGE_FORECAST_TIMEOUT`  |
| A page, for Wikipedia                       | 3 seconds   | `PAGE_WIKIPEDIA_TIMEOUT` |
| `/api/summary/`, for Wikipedia              | 10 seconds  | `WIKIPEDIA_TIMEOUT`      |
| Any other request of the local server       | 15 seconds  | the HTTP client          |

On Cloudflare the platform bounds the other subrequests.

## Related

- [Caching](../explanation/caching.md): why each lifetime was chosen.
