# Forecasts

The forecasts come from [Open-Meteo](https://open-meteo.com/). This page explains why the site fetches them on a
schedule, why the small resorts are asked once a day, why one request serves both the resort pages and the bulletins,
why a resort is asked at two altitudes, why a resort page shows the snow on the ground of today only, and how the map
of every resort stays cheap.

## Fetched on a schedule, never on a page view

No page view and no `/api/` route asks Open-Meteo. A forecast pass fetches the forecasts of the stations and stores
them, and the site reads what was stored. The cost at Open-Meteo is then the stations times the passes a day, whatever
the traffic. Before, every page view could ask, and the quota of the free tier depended on the
visitors.

- **The pass** is the library of the crate `ubac-forecast`. It sends a hundred locations a request at most: 9
  requests for the 569 stations of 2026-12-21, 7 for the 357 of them that are not small resorts.
- **What it reads**: Open-Meteo. The altitudes of a station are the bottom and the top of its pistes that the
  station holds (see [Two altitudes for one resort](#two-altitudes-for-one-resort)), never its domain file. A pass
  that leaves the small resorts out, or with a failed request, also reads the bulletins it is about to replace, and
  nothing else.
- **What it stores**: `stations/{slug}.json`, the answer of `/api/forecast/{slug}`, and last `bulletins.json`, the
  bulletins of every station, read from the same answers. Each holds the time its forecasts were received.
- **In production** the Worker runs the pass from two Cron Triggers and stores into the R2 bucket `ubac-forecasts`,
  one object per station it asked and one for the bulletins (see [The quota](#the-quota)).
  Three passes a day: 03:00, 11:00 and 17:00 UTC, which is 04:00, 12:00 and 18:00 in Paris in winter, and one hour
  later in summer. A cron expression knows no daylight saving, and winter is the ski season. The pass of 03:00 asks
  every station, those of 11:00 and 17:00 leave the small resorts out (see
  [Small resorts once a day](#small-resorts-once-a-day)).
- **Locally** `make forecasts` runs the same pass over every station and writes `.cache/forecasts`, which the local
  server reads.

A failed pass keeps the pass before. A request that fails leaves the stations it held as they were stored: their
resort pages keep their forecast, and their days in the bulletins are those of the bulletins before, matched by
date, so that no station leaves the pages. A station the pass does not ask is kept the same way. A day the bulletins before did not hold has no measure, and shows
dashes. The bulletins are written once, whole, after the resorts: when no request is answered, or when the bulletins
before cannot be read, they are left as they were. A page then shows the older forecast, and a resort page the time
it was fetched. Before the first pass, or when what is stored has another `version` than the site reads, a page
keeps its frame and says that the forecast is unavailable, and the routes answer `503`.

The first day stored is the day of the pass. Between midnight and the first pass of the day, the pages still start
at the day before: every day is written with its date.

## The quota

Open-Meteo counts the free tier in calls: "Less than 10'000 API calls per day, 5'000 per hour and 600 per minute",
where each location is a call and "more than 10 weather variables or … more than 2 weeks for a single location are
considered multiple API calls" (open-meteo.com/en/terms and /en/pricing, read on 2026-12-17). The server of
Open-Meteo counts a location `max(1, variables / 10, variables / 10 * days / 14)` calls, the variables being those of
`hourly`, `minutely_15`, `current` and `daily` together: a variable of `current` counts, and a name asked in two
lists counts twice (`calculateQueryWeight` in `Sources/App/Helper/Writer/ForecastApiResult.swift`, and
`Sources/App/Controllers/ForecastapiController.swift`, of
[open-meteo/open-meteo](https://github.com/open-meteo/open-meteo) at commit f1c7d39, read on 2026-12-22). A location,
with its 10 variables over 14 days, is one call, and fewer variables would cost no less. The 569 resorts of France,
Andorra, Spain and Switzerland are 867 locations, 298 resorts at two altitudes and 271 at one: a pass over every
resort is 867 calls. The 212 small resorts are 222 of these locations: the passes of 11:00 and 17:00 ask the 357
others, 645 locations and as many calls. Three passes are then 2 157 calls a day, where asking every resort three
times would be 2 601. The pass spaces its requests so that no minute holds 600 calls, and lasts about two minutes, a
minute and a half without the small resorts.

Until issue #120 the query held 13 variables, three more of them in `current`: a location was 1.3 calls, and three
passes about 2 804 calls a day. Until issue #118 a resort was asked at two altitudes when its ends were more than
200 m apart: 412 resorts, 981 locations and about 3 116 calls a day, at 1.3 calls a location.

Until issue #114 the bulletins had a request of their own, every resort once more over seven days: one call a
resort and a pass, about 5 533 calls a day with the same resorts. With the same shares of small resorts and of
resorts at two altitudes, the free tier now holds about 2 640 resorts, where it held about 2 030 with 13 variables,
about 1 830 over 200 m, about 1 490 with every resort asked three times a day, and about 1 030 before issue #114;
about 2 220 if every resort is asked at two altitudes. Issue #116 estimated, from the figures of the whole catalogue
on 2026-12-21, about 9 941 calls a day for its 2 362 resorts, 1 338 of them small. Issue #118 counted, from the
catalogue in the repository on 2026-12-22, about 9 949 calls a day over 200 m and about 8 730 over 400 m, 801 of its
resorts at two altitudes. Issue #120 counted, from the same catalogue, 6 715 calls a day at a call a location, 1 335
of its resorts small: about 33 % of the free tier is left. Italy, Austria and Germany, 771 resorts, would take the
site to 1 340 resorts and 4 770 calls a day. The test
`three_passes_over_the_stations_of_the_site_stay_in_the_free_tier` (`crates/ubac-forecast/tests/pass.rs`) pins these
figures: a new country fails it until they are written again here.

Cloudflare counts too. A pass writes one object per resort it asks and one for the bulletins: with 569 resorts, 570
operations on R2 in the invocation of 03:00, and one read more when a request failed. The passes of 11:00 and 17:00
write 358 objects and read the bulletins before: 359 operations. The Free plan of Workers allows 1 000
"subrequests to internal services" an
invocation, and the Paid plan 10 000 (developers.cloudflare.com/workers/platform/limits/, read on 2026-12-21). The
pass reads the altitudes from the stations, never from R2 (issue #101). When it read the domain file of each resort
without an embedded one, it made 1 112 operations, over the limit of the Free plan. The avalanche pass runs in the
same invocation and adds 2 requests and 2 writes: see [Avalanche danger](avalanche.md).

Workers share their outgoing addresses, and the terms answer that: "Consider using Cloudflare Workers, as we apply
limits per Cloudflare user". The free tier is for non-commercial use. The stations of a continent would need more
calls a pass than the free tier gives in an hour: the computation must be done again when a country is added.

## Small resorts once a day

A small resort, a lift or two, costs Open-Meteo as many calls as a large one. A resort is small when its pistes, the
lifts left out, add up to less than 5 km (`SMALL_RESORT_KM`, `crates/ubac-forecast/src/asked.rs`): the `km` of the
station, as `make stations` writes them (see [Ski domains](ski-domains.md#the-figures-travel-with-the-station)). A
station without these figures, or whose domain has no piste, is asked at every pass. With the figures of the dump
built on 2026-12-21, 212 of the 569 stations are small resorts.

- **The pass of 03:00 UTC asks every resort.** It is the first of the day: the days of a small resort then start on
  the same date as those of the others until the evening. Asked at 17:00, a small resort would lack the last day of
  the week every morning.
- **The passes of 11:00 and 17:00 UTC leave the small resorts out.** A small resort keeps its resort page, with the
  time its forecast was fetched, and its days of the bulletins before, matched by date: every resort stays in the
  bulletins after every pass. Its forecast and its current conditions are up to 24 hours old, just before the next
  pass of 03:00.
- **Two Cron Triggers.** One expression, `0 3,11,17 * * *`, fired the three passes, and the `scheduled` handler of
  the Worker could not tell them apart. `wrangler.jsonc` now holds `0 3 * * *`, every resort, and `0 11,17 * * *`, the
  larger resorts. The handler receives the expression that fired, "the exact cron expression string from your
  configuration" (developers.cloudflare.com/workers/runtime-apis/handlers/scheduled/, read on 2026-12-22), and
  `crates/ubac-web/src/triggers.rs` holds both, character for character. An expression the Worker does not know asks
  every resort, and is logged; a test reads the crons of `wrangler.jsonc` and checks that the Worker knows each.
- **The log line of a pass** counts the resorts not asked apart from those whose request failed:
  `bulletins of 569 stations (212 not asked, 0 without an answer)`.

A small resort whose request fails at 03:00 keeps its forecast of the day before until the next day, without the
figures of the last day of the week. It is not asked again at 11:00.

## One request for two needs

A resort is asked once a pass: the snow on the ground, the snowfall, the wind, the temperatures and the weather of
each day, plus the temperature and the gusts of the moment, the gusts of each day and the altitude of the 0 °C level
of each hour, over 14 days. Its page shows all of it but the snow on the ground past today (see
[Snow on the ground, today only](#snow-on-the-ground-today-only)); the days past the first seven are shown apart, as
less certain. The card of the moment shows the temperature and the gusts of the moment, the sky of the day and the 0 °C
level of the hour of the answer: since issue #120 the query no longer asks the weather code, the wind speed and the
0 °C level of the moment, with which it held 13 variables, 1.3 calls a location. The days whose gusts go above 60 km/h
are marked as strong wind (`STRONG_GUST_KMH`): the lifts at the top may stop. That threshold is a first value, to
adjust with use.

The sentence of the week sums the tables up from the same series, with no variable of its own (issue #126): the days
of strong wind of the week with their strongest gust (`wind_gusts_10m_max`), its clear days (`weather_code` 0), and
the first of the later days with new snow (`snowfall_sum`), said as a trend. Open-Meteo gives as the code of a day
"The most severe weather condition on a given day", and names 0 "Clear sky" and 1 "Mainly clear"
(open-meteo.com/en/docs, read on 2026-12-23): a day of code 0 is clear all day long. Code 1 is no clear day for the
sentence, because the tables write it "Nuages". Each clause reads the days with the threshold and the rounding of the
table under it, the strong wind mark, the "Soleil" of the sky column and the dark row of a day with snow from 0.5 cm
(`SNOWY_DAY_CM`): a sentence that said what a row contradicts would bring back the disagreement issue #125 removed.

The home page, the country pages, the map of every resort and `/api/stations` share the bulletins: every station
over seven days, one stored object for them all. The pass reads them from the answer of each resort, its first seven
days:

- **A resort asked at one altitude** gives the bulletins its forecast at that altitude, as the request of the
  bulletins did.
- **A resort asked at both ends of its pistes** gives the bulletins its top, where its page reads the new snow of
  the week and the strong wind mark. The pages write that altitude beside the figures: 2 455 m for Gourette.
  Before, the bulletins gave its reference altitude, about halfway, and the temperatures of the top are colder.

Before issue #114 the bulletins were a request of their own, every station at its reference altitude, with six
variables over seven days. The answer of a resort holds every series of it: for a resort asked at one altitude, the
same point at the same elevation, asked twice.

## Two altitudes for one resort

The weather at the bottom of a resort is not the weather at its top. When a station holds the bottom and the top of
its pistes more than 400 m apart (`MIN_ALTITUDE_SPAN_M`, `crates/ubac-forecast/src/altitudes.rs`), the pass asks it
at two locations: the same point twice, at the two elevations
(`latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455` for Gourette). The page shows the forecast of
the top with the one of the bottom beside it; the sentence of the week, the strong wind mark and the 0 °C level are
those of the top.

Two ends 400 m apart or less differ little, and each location costs calls of [the quota](#the-quota). The standard
atmosphere cools by 6.5 K a geopotential kilometre up to 11 km (U.S. Standard Atmosphere, 1976, NASA-TM-X-74335,
table 4, "−6.5" K/km′ for the layer from 0 to 11 km′; ntrs.nasa.gov/citations/19770009539, read on 2026-12-22):
about 2.6 °C over 400 m, and 1.3 °C over 200 m, the threshold until issue #118. The page already shows once a
measure that reads the same at both ends. The 114 resorts whose ends are 200 to 400 m apart, Valdesquí at 391 m or
Passy - Plaine Joux at 398 m, now cost one location instead of two: 240 calls a day less at a call a location (about
312 at the 1.3 calls of a location before issue #120), room for about 260 more resorts in the free tier.

A station without both altitudes, or whose ends are that close, is asked at one location, its reference altitude
(`alt`), which stays in the station files for that. Its page shows one forecast, and the bulletins give that
altitude, which the pages write beside the figures. On 2026-12-17 the eleven embedded domain files span 624 m
(La Pierre Saint-Martin) to 1 102 m (Gourette): each stays above the threshold.

The bottom and the top are the `bottom_m` and the `top_m` that `make stations` writes into each station of the
catalogue, from the same computation as its domain file, and that a station of `data/stations.json` takes from its
station of the catalogue: see [Ski domains](ski-domains.md#the-figures-travel-with-the-station). With the figures of
the dump built on 2026-12-21, 298 of the 569 stations are asked at both ends, and 271 at their reference altitude.

## What `elevation` changes is not documented

The Open-Meteo documentation does not say which variables `elevation` adjusts: it is "used for statistical
downscaling", and it "effects which grid-cell is selected" (open-meteo.com/en/docs, read on 2026-12-17). The answer
recorded that day for Gourette (`crates/ubac-forecast/tests/fixtures/open-meteo-station-bottom-top.json`) holds two grid
cells, and every measure the page shows differs between them: temperatures, weather code, snowfall, snow depth,
wind, gusts and, on the first eight days, the 0 °C level.

The page therefore assumes nothing and decides from each answer: a measure that reads the same at both ends on
every day of a table is shown once, and a note names it.

The 0 °C level is the exception (issue #125). It is one altitude of the air, not a measure at one end, and the two
grid cells give two of them: at noon on 23 December, 2 220 m in the answer for the top of Val Thorens and 1 760 m in
the one for its bottom. Two figures read as a contradiction, so the page shows the one of the top, once a day in the
tables and once in the card of the moment, which keeps the air above the ski area. `/api/forecast/{slug}` still sends
the `freezing_level_height` of both locations.

## Snow on the ground, today only

A resort page shows the snow on the ground of today only, in a tile of the card of the day, whose note says that it
is a model forecast and not a reading. Its tables of the week and of the days after show the new snow of each day
(`snowfall_sum`), and the sentence of the week, "7 cm en 7 jours…", reads that too (issue #122), as its coming snow
of the later days does (issue #126).

The query names no model, so Open-Meteo answers with `best_match`, which "automatically combines the most suitable
weather models for the requested coordinates": "For each weather variable and forecast hour, the highest-resolution
model takes precedence" (open-meteo.com/en/docs, read on 2026-12-23). At Val Thorens, below, these are the DWD ICON
models of `icon_seamless`: ICON-D2 over "48 hours", ICON Europe over "5 days" and the global ICON over "7.5 days",
and "ICON directly predicts" the snow depth (open-meteo.com/en/docs/dwd-api, read on 2026-12-23). Each model gives
its own depth, and the series jumps when the next one takes over: the jump is not weather.

The answer recorded on 2026-12-23 for Val Thorens
(`crates/ubac-forecast/tests/fixtures/open-meteo-station-val-thorens.json`) shows it:

- **At the bottom of the pistes** (1 727 m) the depth at noon is 37, 36, 5, 4, 3, 78 and 77 cm from 23 to 29
  December, without a centimetre of snowfall on any of these days.
- **At the top** (3 181 m) it goes from 113 cm on the 29th to 101 cm on the 30th, the first day of the later table,
  under 2.6 cm of new snow and at −9.8 °C at most.
- **Asked the same day with `models=best_match,icon_seamless`**, the two series are the same at both ends up to the
  29th. On the 30th, the last day `icon_seamless` covers, they differ.

Another model does not fix it. Asked the same day at both ends of Val Thorens, `meteofrance_seamless` gives no
`snow_depth` (`null` every hour), and `gfs_seamless` gives 30 cm at both ends on the first day, where `best_match`
gives 37 cm at the bottom and 141 cm at the top. A second model for this one variable would also cost at least one
call more a location, where a location is now one call (see [The quota](#the-quota)). Issue #122 also left aside
showing the first two days only: the day of the first changeover depends on the models `best_match` combines, which
change from a region to another.

The snow on the ground of the days after today is still in the bulletins: `neige_cm` of each of the seven days of
`/api/stations`, which the country pages and the map of every resort show for each day, in their view of the snow on
the ground and on the cards of their view of the new snow. `/api/forecast/{slug}` still sends the hourly
`snow_depth` of 14 days. The home page reads the snow on the ground of today only. A measured depth could replace the
modelled one of the day card: issue #123.

## A time without a time zone database

The requests send `timezone=auto`, so each forecast holds the offset of the time zone of the station
(`utc_offset_seconds`, 3 600 for Gourette on 2026-12-17). The resort page writes the time of the fetch with that
offset, "(resort time)", and the Worker bundle holds no time zone database. The pass stores the time with the
forecast, so the page shows the time of the fetch and not the time it is served at. A forecast without its fetch
time or without an offset is shown with its source alone.

## The map of every resort

`/{lang}/map` shows every station on one map, whatever its country.

- **The list is the data.** The server writes every station as a card of a list, sorted by the measure, with its
  figures, its coordinates and the text of its marker. `web/map.js` builds the map from that list and asks the site
  for nothing: without JavaScript or WebGL the page is the list. Without a forecast the list still holds every
  station, with dashes.
- **Cost.** The page reads the bulletins of `/api/stations`, as the home page does: one read of what the last pass
  stored. It makes no request per station.
- **Groups.** Clustering in MapLibre GL JS 5.24.2 applies to a GeoJSON source, not to DOM markers. The stations are
  a GeoJSON source with `cluster: true`, drawn by a layer nobody sees; the script reads the points and the groups
  of the source and gives each one a DOM marker, so that the value stays written as text, in the fonts of the site,
  on a button the keyboard reaches. No library was added.
- **Views are addresses.** The measure and the day are in the path, as on a country page: a view works without a
  script, can be shared, and the back button returns to the view before.

The colours of the markers are in [DESIGN.md](../../DESIGN.md), "Full map".

## Related

- [API answers](../reference/api.md): the members of a forecast.
- [Caching](caching.md): how long a forecast is kept, and why.
