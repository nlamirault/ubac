# Routes

Every address the site answers. The router is `router_with` in `crates/ubac-web/src/lib.rs`; the local server and
the Worker serve the same routes. Every route answers `GET`.

- `{lang}` is `fr`, `en` or `es`, in lowercase. Another first segment, such as `/de/`, is a `404`.
- `{code}` is a two-letter country code, whatever its case.
- `{slug}` is the slug of a station: lowercase ASCII letters, digits and hyphens.
- No route reads a query string, except `/{lang}/search`.

## Pages

| Address                                  | Page                                                    |
| ---------------------------------------- | ------------------------------------------------------- |
| `/`                                      | `307` to `/fr/`, `/en/` or `/es/`, by `Accept-Language` |
| `/{lang}`                                | `308` to `/{lang}/`                                     |
| `/{lang}/`                               | home page                                               |
| `/{lang}/about`                          | About page                                              |
| `/{lang}/search?q={words}`               | stations whose name holds the words of `q`              |
| `/{lang}/country/{code}`                 | bulletin of a country, today                            |
| `/{lang}/country/{code}/{measure}`       | `308` to `/{lang}/country/{code}`                       |
| `/{lang}/country/{code}/{measure}/{day}` | `308` to `/{lang}/country/{code}`                       |
| `/{lang}/resort/{slug}`                  | page of a resort                                        |
| `/{lang}/map`                            | map of every resort                                     |
| `/{lang}/map/{measure}`                  | view of the map                                         |
| `/{lang}/map/{measure}/{day}`            | view of the map                                         |

`/` takes the language of the site with the highest weight in `Accept-Language`, and French when none matches. Its
answer carries `Vary: Accept-Language`.

`/{lang}/search` reads the first `q` of the query string, up to 64 characters. The comparison ignores case, accents
and punctuation. The page lists at most 60 stations.

### Views of the map

`{measure}` is `fresh` (fresh snow) or `ground` (snow on the ground). `{day}` is a number from `1` to `6`, the days
after today.

| Address                       | View                                        |
| ----------------------------- | ------------------------------------------- |
| `/{lang}/map`                 | fresh snow, today                           |
| `/{lang}/map/ground`          | snow on the ground, today                   |
| `/{lang}/map/{measure}/{day}` | `fresh` or `ground`, day 1 to 6 after today |

- Each view has one address: `/{lang}/map/fresh` and `/{lang}/map/ground/0` answer a `308` to the short form.
- Another measure or day is a `404`.
- The canonical URL of every view is `/{lang}/map`.
- The map keeps the place shown after the `#` of the address, as `#map=zoom/lat/lon`.

### The country page shows today

A country page answers at `/{lang}/country/{code}`, whatever the case of the code, and its canonical URL writes the
code in lowercase. It shows the fresh snow of today: the figures of the band, the ribbon, the resorts grouped by
region and sorted by their fresh snow, and the map.

- `/{lang}/country/{code}/{measure}` and `/{lang}/country/{code}/{measure}/{day}` answer a `308` to
  `/{lang}/country/{code}`, in the same language and with the code in lowercase, whatever the measure and the day.
- An unknown language or a country without a station is a `404`.

### What every page declares

| Element                             | Value                                                                            |
| ----------------------------------- | -------------------------------------------------------------------------------- |
| `<html lang>`                       | the language of the page                                                         |
| `<title>`                           | station and country pages: the place first, `· Ubac` last, 65 characters at most |
| `<link rel="canonical">`            | the whole URL of the page                                                        |
| `<link rel="alternate" hreflang>`   | the same page in the three languages, with whole URLs                            |
| `hreflang="x-default"`              | `/` for the home page, the French page for the others                            |
| `og:locale`                         | `fr_FR`, `en_GB` or `es_ES`, the two others as `og:locale:alternate`             |
| `og:image`                          | the whole URL of `/ubac-preview.png`                                             |
| `og:image:width`, `og:image:height` | `1200` and `630`                                                                 |
| `og:image:alt`                      | the text of the image, in the language of the page                               |
| `twitter:card`                      | `summary_large_image`                                                            |

A resort page also holds two blocks of structured data, `<script type="application/ld+json">`, in the vocabulary of
[schema.org](https://schema.org/):

| `@type`          | Properties                                                                                         |
| ---------------- | -------------------------------------------------------------------------------------------------- |
| `SkiResort`      | `name`, `url`, `description`, `geo` (latitude, longitude, elevation in metres), `address`          |
| `BreadcrumbList` | the country page, then the resort page, each with its whole URL                                    |

`address` holds the country code (`addressCountry`) and, when the catalogue knows it, the name of the region
(`addressRegion`). Every `<` of a block is written `\u003c`, so that no text of the catalogue can close the element.

The anchors of the pages are `#countries`, `#features`, `#resorts`, `#map`, `#piste-map` and `#week`.

## Files

| Address                             | File                                                    |
| ----------------------------------- | ------------------------------------------------------- |
| `/style.css`                        | `web/style.css`                                         |
| `/common.js`                        | `web/common.js`, shared by the pages that show a map    |
| `/country.js`                       | `web/country.js`                                        |
| `/station.js`                       | `web/station.js`                                        |
| `/map.js`                           | `web/map.js`                                            |
| `/maplibre-gl-csp-5.24.2.js`        | `assets/maplibre/maplibre-gl-csp-5.24.2.js`             |
| `/maplibre-gl-csp-worker-5.24.2.js` | `assets/maplibre/maplibre-gl-csp-worker-5.24.2.js`      |
| `/maplibre-contour-0.2.0.js`        | `assets/maplibre-contour/maplibre-contour-0.2.0.js`     |
| `/maplibre-gl-5.24.2.css`           | `assets/maplibre/maplibre-gl-5.24.2.css`                |
| `/logo.svg`, `/favicon.svg`         | files of `assets/logo/`                                 |
| `/ubac-preview.png`                 | `assets/logo/ubac-preview.png`, 1200 × 630              |
| `/fonts/{file}`                     | one of the four `.woff2` files of `assets/fonts/`       |

The files are compiled into the binary. A font the site does not hold is a `404`.

## For search engines

| Address        | Answer                                                                                 |
| -------------- | -------------------------------------------------------------------------------------- |
| `/sitemap.xml` | every page a search engine may index, in the three languages, with their alternates    |
| `/robots.txt`  | `404` from the site: Cloudflare answers it                                             |

`/sitemap.xml` lists the home page, the About page, the map, the page of each country and the page of each resort of
the catalogue, each in French, English and Spanish: the pages that answer `200` whatever forecast is stored. Each
entry gives the alternates of the head of its page, `x-default` included. The URLs are whole, built from the
address the sitemap was asked from; a request without a sound host is a `400`. The search page (`noindex`), the
views of the map, whose canonical URL is the map, and the addresses of a country that redirect to its page are not
listed.

The site serves no `/robots.txt`. On the Free plan, Cloudflare answers a domain that has none with its Content
Signals Policy; a `robots.txt` of the site would take its place, and Cloudflare adds its signals to an existing file
only with its managed `robots.txt`, a setting of the zone
([Managed robots.txt](https://developers.cloudflare.com/bots/additional-configurations/managed-robots-txt/)).
Without a `Sitemap:` line to read, a search engine learns the address of the sitemap when it is submitted in its own
console.

## API and relays

| Address                      | Answer                                                              | Asks                       |
| ---------------------------- | ------------------------------------------------------------------- | -------------------------- |
| `/api/stations`              | bulletin of every station, 7 days                                   | the stored forecasts       |
| `/api/stations/{code}`       | bulletin of the stations of a country                               | the stored forecasts       |
| `/api/forecast/{slug}`       | forecast of a station, 14 days                                      | the stored forecasts       |
| `/api/domain/{slug}`         | pistes and lifts of a station                                       | nothing, or the R2 bucket  |
| `/api/summary/{slug}`        | Wikipedia introduction and photo of a station, in French            | Wikipedia, Commons         |
| `/api/summary/{slug}/{lang}` | Wikipedia introduction and photo of a station, in `{lang}`          | Wikipedia, Commons         |
| `/pistes/{z}/{x}/{y}`        | piste tile, PNG, zoom 0 to 18                                       | OpenSnowMap                |
| `/map/style.json`            | map style                                                           | Carto                      |

The shape of each JSON answer is in [API answers](api.md).

| Case                                                      | Status |
| --------------------------------------------------------- | ------ |
| Unknown slug, country without a station, unknown language | `404`  |
| Station for which no Wikipedia finds an article           | `404`  |
| Tile that does not exist at its zoom                      | `404`  |
| The other service, or the R2 bucket, failed               | `502`  |
| No forecast is stored yet, or not one the site reads      | `503`  |

## Addresses that redirect

The addresses of before the languages answer a `308` to their address of today, in French for a page
(`crates/ubac-web/src/legacy.rs`). One that named nothing is a `404`, an old measure or day of a country included. An
old view of a country leads at once to the page of the country, which shows today only.

| Old address                         | Address of today                                  |
| ----------------------------------- | ------------------------------------------------- |
| `/a-propos`                         | `/fr/about`                                       |
| `/pays/{code}`                      | `/fr/country/{code}`                              |
| `/pays/{code}/fraiche`              | `/fr/country/{code}`                              |
| `/pays/{code}/sol`                  | `/fr/country/{code}`                              |
| `/pays/{code}/fraiche/{day}`        | `/fr/country/{code}`                              |
| `/pays/{code}/sol/{day}`            | `/fr/country/{code}`                              |
| `/station/{slug}`, `/station/{n}`   | `/fr/resort/{slug}`                               |
| `/api/meteo/{slug}`                 | `/api/forecast/{slug}`                            |
| `/api/pistes/{slug}`                | `/api/domain/{slug}`                              |
| `/api/resume/{slug}`                | `/api/summary/{slug}`                             |
| `/commun.js`                        | `/common.js`                                      |

`/station/{n}` is a number from `0` to `10`, the position of a station in the first list of the site.

## Related

- [Cache](cache.md): the `Cache-Control` of each route.
- [Languages and addresses](../explanation/languages-and-addresses.md): why the addresses have this form.
