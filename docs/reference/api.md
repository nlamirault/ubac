# API answers

The JSON each `/api/` route answers. The addresses and their status codes are in [Routes](routes.md), their
`Cache-Control` in [Cache](cache.md).

Some member names are French words: `nom`, `pays`, `jours`, `neige_cm`, `fraiche_cm`, `vent_kmh`, `meteo`, and the
`autre` and `remontee` kinds of a way. A measure Open-Meteo did not give is `null`.

## `/api/stations` and `/api/stations/{code}`

The bulletins of the stations over the days they share. `/api/stations/{code}` holds the stations of one country.

| Member     | Type             | Content                                             |
| ---------- | ---------------- | --------------------------------------------------- |
| `dates`    | array of strings | the days of the answer, `YYYY-MM-DD`, today first   |
| `stations` | array of objects | one bulletin per station                            |

A bulletin:

| Member  | Type             | Content                                       |
| ------- | ---------------- | --------------------------------------------- |
| `slug`  | string           | slug of the station                           |
| `nom`   | string           | name of the station                           |
| `pays`  | string           | two-letter country code                       |
| `lat`   | number           | latitude, in degrees                          |
| `lon`   | number           | longitude, in degrees                         |
| `alt`   | number           | reference altitude, in metres                 |
| `jours` | array of objects | one forecast per day, in the order of `dates` |

A day of `jours`:

| Member       | Type           | Content                             |
| ------------ | -------------- | ----------------------------------- |
| `neige_cm`   | number or null | snow on the ground at noon, in cm   |
| `fraiche_cm` | number or null | snowfall of the day, in cm          |
| `vent_kmh`   | number or null | wind, in km/h                       |
| `temp_min`   | number or null | lowest temperature, in °C           |
| `temp_max`   | number or null | highest temperature, in °C          |
| `code`       | number or null | WMO weather code                    |

The forecast covers 7 days. Two stations of distant time zones share 6 days during a part of the day.

`neige_cm` is the snow depth at noon of the model Open-Meteo picks for that hour: past today it can jump where the
model changes, without any snowfall. The resort page shows it for today only: see
[Forecasts](../explanation/forecasts.md#snow-on-the-ground-today-only).

The days of a station are read at the top of its pistes when its bottom and its top are more than 400 m apart, and
at `alt` otherwise: the levels of [`/api/forecast/{slug}`](#apiforecastslug) give both altitudes. A station whose
request failed in the last pass keeps its days of the pass before; a day they did not hold has every measure `null`.

## `/api/forecast/{slug}`

The forecast of one station over 14 days, at one or two altitudes.

| Member       | Type             | Content                                                                           |
| ------------ | ---------------- | --------------------------------------------------------------------------------- |
| `version`    | number           | version of the shape of the answer: `4`                                           |
| `nom`        | string           | name of the station                                                               |
| `pays`       | string           | two-letter country code                                                           |
| `lat`, `lon` | number           | place of the station, in degrees                                                  |
| `alt`        | number           | reference altitude, in metres                                                     |
| `fetched_at` | number           | when the forecasts were received from Open-Meteo, in milliseconds since the epoch |
| `levels`     | array of objects | one forecast per altitude asked                                                   |

A level:

| Member     | Type   | Content                                                     |
| ---------- | ------ | ----------------------------------------------------------- |
| `level`    | string | `bottom`, `top` or `reference`                              |
| `altitude` | number | altitude the forecast was asked for, in metres              |
| `meteo`    | object | the Open-Meteo forecast, kept to the members the site reads |

`levels` holds `bottom` then `top` when the domain file of the station gives `bottom_m` and `top_m` more than 400 m
apart (`MIN_ALTITUDE_SPAN_M`). Otherwise it holds `reference` alone, at the `alt` of the station.

The members of `meteo`, with the names and the units of Open-Meteo:

| Member               | Content                                                                                                                             |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `utc_offset_seconds` | offset of the time zone of the station from UTC, in seconds                                                                         |
| `current`            | `time` (local, on a quarter of an hour), `temperature_2m`, `wind_gusts_10m`                                                         |
| `hourly`             | `time`, `snow_depth` (metres), `freezing_level_height` (metres)                                                                     |
| `daily`              | `time`, `weather_code`, `snowfall_sum` (cm), `wind_speed_10m_max`, `wind_gusts_10m_max`, `temperature_2m_min`, `temperature_2m_max` |

`current` holds the measures of the moment the query asks since issue #120, with their `time`. A forecast stored before
holds three more, `weather_code`, `wind_speed_10m` and `freezing_level_height`, and no `time`: the route sends it as it
is until the next pass replaces it. The resort page reads the sky of the day from `daily` and the 0 °C level from
`hourly`, at the hour of `time`.

Versions of the answer:

| Version | Shape                                                              |
| ------- | ------------------------------------------------------------------ |
| none    | the answers before version 2                                       |
| 2       | one forecast under `meteo`, at the reference altitude              |
| 3       | `levels`, one forecast per altitude                                |
| 4       | `fetched_at`, and `utc_offset_seconds` in each forecast            |

## `/api/domain/{slug}`

The domain file of the station, sent as it is: see [Data files](data-files.md#domain-file).

## `/api/summary/{slug}` and `/api/summary/{slug}/{lang}`

The introduction of the Wikipedia article about a station, and the photo of that article. `/api/summary/{slug}` is
the French one.

| Member    | Type           | Content                                                                |
| --------- | -------------- | ---------------------------------------------------------------------- |
| `title`   | string         | title of the article                                                   |
| `extract` | string         | plain text of its introduction, under CC BY-SA                         |
| `url`     | string         | address of the article                                                 |
| `lang`    | string         | language the text is written in: `fr`, `en` or `es`                    |
| `photo`   | object or null | the page image of the article, see below; `null` when it has none      |

`lang` is not always the language asked for. The Wikipedias are asked in this order: the one of `{lang}`, the one
of the country of the station when it is a language of the site, then the others. Only "no article" leads to the
next one.

### `photo`

The page image of the article whose text the summary holds (`prop=pageimages` in the same request), described by
Wikimedia Commons (`prop=imageinfo`, `iiprop=url|extmetadata`).

| Member        | Type           | Content                                                                               |
| ------------- | -------------- | ------------------------------------------------------------------------------------- |
| `src`         | string         | thumbnail, 500 px wide, under `https://upload.wikimedia.org/wikipedia/commons/thumb/` |
| `width`       | number         | `500`                                                                                 |
| `height`      | number         | height of the thumbnail, in pixels                                                    |
| `page`        | string         | page of the file on Commons, `https://commons.wikimedia.org/wiki/File:…`              |
| `author`      | string or null | the `Artist` of the file, as plain text, at most 120 characters                       |
| `licence`     | string         | the `License` code of the file: `cc-by-sa-3.0`, `cc-by-2.0`, `cc0`, `pd`              |
| `licence_url` | string or null | the deed of the licence, under `https://creativecommons.org/`; `null` for `pd`        |

`photo` is `null` when the article has no free page image, when Commons does not hold the file, or when the file is
not under one of these licences: `cc-by-<version>`, `cc-by-sa-<version>` (any version, ported ones included),
`cc0` or `pd`. A file under CC BY or CC BY-SA without an author has no photo either, nor one whose `Artist`
Commons could not read: it then starts with "No machine-readable author provided" and names an author it assumes. When Commons fails, the summary
is answered with `photo: null` and `no-store`, and is not kept.

## `/map/style.json`

The Carto Voyager style, `https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json`, as Carto sends it. With a
`MAPTILER_KEY`, its `sources` hold one more member, `satellite`:

| Member        | Value                                                                       |
| ------------- | --------------------------------------------------------------------------- |
| `type`        | `raster`                                                                    |
| `tiles`       | `https://api.maptiler.com/tiles/satellite-v2/{z}/{x}/{y}.jpg?key=<key>`     |
| `tileSize`    | `512`                                                                       |
| `maxzoom`     | `22`                                                                        |
| `attribution` | the MapTiler and OpenStreetMap credits                                      |

## Requests to other services

Every request the server sends carries `User-Agent: ubac/<version> (https://github.com/nlamirault/ubac)`.

| Service     | Address                                                        | Asked by                         |
| ----------- | -------------------------------------------------------------- | -------------------------------- |
| Open-Meteo  | `https://api.open-meteo.com/v1/forecast`                       | the forecast pass, never a route |
| Wikipedia   | `https://{lang}.wikipedia.org/w/api.php`                       | summaries                        |
| Commons     | `https://commons.wikimedia.org/w/api.php`                      | the photo of a summary           |
| OpenSnowMap | `https://tiles.opensnowmap.org/pistes/{z}/{x}/{y}.png`         | `/pistes/{z}/{x}/{y}`            |
| Carto       | `https://basemaps.cartocdn.com/gl/voyager-gl-style/style.json` | `/map/style.json`                |

A request to Open-Meteo holds at most 100 locations (`MAX_LOCATIONS_PER_REQUEST`); the forecast pass asks more
stations in several requests. The routes answer what the last pass stored.
