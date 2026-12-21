# Forecasts

The forecasts come from [Open-Meteo](https://open-meteo.com/). This page explains why the site fetches them on a
schedule, the two requests a pass sends, why a resort is asked at two altitudes, and how the map of every resort
stays cheap.

## Fetched on a schedule, never on a page view

No page view and no `/api/` route asks Open-Meteo. A forecast pass fetches the forecasts of every station and
stores them, and the site reads what was stored. The cost at Open-Meteo is then the stations times the passes a
day, whatever the traffic. Before, every page view could ask, and the quota of the free tier depended on the
visitors.

- **The pass** is the library of the crate `ubac-forecast`. It sends a hundred locations a request at most: 16
  requests for the 561 stations of 2026-12-21.
- **What it reads**: nothing but Open-Meteo. The altitudes of a station are the bottom and the top of its pistes that
  the station holds (see [Two altitudes for one resort](#two-altitudes-for-one-resort)), never its domain file.
- **What it stores**: `bulletins.json`, the bulletins of every station, and `stations/{slug}.json`, the answer of
  `/api/forecast/{slug}`. Each holds the time its forecasts were received.
- **In production** the Worker runs the pass from a Cron Trigger and stores into the R2 bucket `ubac-forecasts`, one
  object per station and one for the bulletins (see [The quota](#the-quota)).
  Three passes a day: 03:00, 11:00 and 17:00 UTC, which is 04:00, 12:00 and 18:00 in Paris in winter, and one hour
  later in summer. A cron expression knows no daylight saving, and winter is the ski season.
- **Locally** `make forecasts` runs the same pass and writes `.cache/forecasts`, which the local server reads.

A failed pass keeps the pass before. The bulletins are written whole or not at all, and a request that fails
leaves the stations it held as they were stored. A page then shows the older forecast, and a resort page the time
it was fetched. Before the first pass, or when what is stored has another `version` than the site reads, a page
keeps its frame and says that the forecast is unavailable, and the routes answer `503`.

The first day stored is the day of the pass. Between midnight and the first pass of the day, the pages still start
at the day before: every day is written with its date.

## The quota

Open-Meteo counts the free tier in calls: "Less than 10'000 API calls per day, 5'000 per hour and 600 per minute",
where each location is a call and "more than 10 weather variables or … more than 2 weeks for a single location are
considered multiple API calls" (open-meteo.com/en/terms and /en/pricing, read on 2026-12-17). A location of the
bulletins is one call and a location of a resort, with its 13 variables, 1.3: with the 561 resorts of France,
Andorra, Spain and Switzerland, a pass is at most about 2 020 calls, and three passes about 6 060 a day. The pass
spaces its requests so that no minute holds 600 calls, and lasts about four and a half minutes.

Cloudflare counts too. A pass writes one object per resort and one for the bulletins: with 561 resorts, 562
operations on R2 in one invocation. The Free plan of Workers allows 1 000 "subrequests to internal services" an
invocation, and the Paid plan 10 000 (developers.cloudflare.com/workers/platform/limits/, read on 2026-12-21). The
pass reads the altitudes from the stations, never from R2 (issue #101). When it read the domain file of each resort
without an embedded one, it made 1 112 operations, over the limit of the Free plan.

Workers share their outgoing addresses, and the terms answer that: "Consider using Cloudflare Workers, as we apply
limits per Cloudflare user". The free tier is for non-commercial use. The stations of a continent would need more
calls a pass than the free tier gives in an hour: the computation must be done again when a country is added.

## Two requests for two needs

The home page, the country pages, the map of every resort and `/api/stations` share the bulletins: every station at
its reference altitude, over seven days. One stored object serves them all.

A resort is asked with its own query: the series of the bulletins, plus the current conditions,
the gusts of each day and the altitude of the 0 °C level, over 14 days. The days past the first seven are shown
apart, as less certain. The days whose gusts go above 60 km/h are marked as strong wind (`STRONG_GUST_KMH`): the
lifts at the top may stop. That threshold is a first value, to adjust with use.

## Two altitudes for one resort

The weather at the bottom of a resort is not the weather at its top. When a station holds the bottom and the top of
its pistes more than 200 m apart (`MIN_ALTITUDE_SPAN_M`), the pass asks it at
two locations: the same point twice, at the two elevations
(`latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455` for Gourette). The page shows the forecast of
the top with the one of the bottom beside it; the new snow of the week and the strong wind mark are those of the
top.

Under 200 m the two forecasts would say nearly the same thing twice. A station without both altitudes, or whose
ends are that close, is asked at one location, its reference altitude (`alt`), which stays in the station files for
that. On 2026-12-17 the eleven embedded domain files span 624 m (La Pierre Saint-Martin) to 1 102 m (Gourette).

The bottom and the top are the `bottom_m` and the `top_m` that `make stations` writes into each station of the
catalogue, from the same computation as its domain file, and that a station of `data/stations.json` takes from its
station of the catalogue: see [Ski domains](ski-domains.md#the-figures-travel-with-the-station). With the figures of
the dump built on 2026-12-16, 407 of the 561 stations are asked at both ends, and 154 at their reference altitude.

## What `elevation` changes is not documented

The Open-Meteo documentation does not say which variables `elevation` adjusts: it is "used for statistical
downscaling", and it "effects which grid-cell is selected" (open-meteo.com/en/docs, read on 2026-12-17). The answer
recorded that day for Gourette (`crates/ubac-forecast/tests/fixtures/open-meteo-station-bottom-top.json`) holds two grid
cells, and every measure the page shows differs between them: temperatures, weather code, snowfall, snow depth,
wind, gusts and, on the first eight days, the 0 °C level.

The page therefore assumes nothing and decides from each answer: a measure that reads the same at both ends on
every day of a table is shown once, and a note names it.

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
