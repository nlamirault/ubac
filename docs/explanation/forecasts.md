# Forecasts

The forecasts come from [Open-Meteo](https://open-meteo.com/). This page explains the two requests the site sends,
why a resort page asks for two altitudes, and how the map of every resort stays cheap.

## Two requests for two needs

The home page, the country pages, the map of every resort and `/api/stations` share one request: every station at
its reference altitude, over seven days. One answer serves them all, so a visitor who walks through the views of a
country costs Open-Meteo nothing more.

A resort page asks Open-Meteo once, with its own query: the series of the bulletins, plus the current conditions,
the gusts of each day and the altitude of the 0 °C level, over 14 days. The days past the first seven are shown
apart, as less certain. The days whose gusts go above 60 km/h are marked as strong wind (`STRONG_GUST_KMH`): the
lifts at the top may stop. That threshold is a first value, to adjust with use.

## Two altitudes for one resort

The weather at the bottom of a resort is not the weather at its top. When the domain file of a station gives the
bottom and the top of its pistes more than 200 m apart (`MIN_ALTITUDE_SPAN_M`), the one request of its page holds
two locations: the same point twice, at the two elevations
(`latitude=42.958,42.958&longitude=-0.333,-0.333&elevation=1353,2455` for Gourette). The page shows the forecast of
the top with the one of the bottom beside it; the new snow of the week and the strong wind mark are those of the
top.

Under 200 m the two forecasts would say nearly the same thing twice. A station without both altitudes, or whose
ends are that close, is asked at one location, its reference altitude (`alt`), which stays in the station files for
that. On 2026-12-17 the eleven embedded domain files span 624 m (La Pierre Saint-Martin) to 1 102 m (Gourette).

## What `elevation` changes is not documented

The Open-Meteo documentation does not say which variables `elevation` adjusts: it is "used for statistical
downscaling", and it "effects which grid-cell is selected" (open-meteo.com/en/docs, read on 2026-12-17). The answer
recorded that day for Gourette (`crates/ubac-web/tests/fixtures/open-meteo-station-bottom-top.json`) holds two grid
cells, and every measure the page shows differs between them: temperatures, weather code, snowfall, snow depth,
wind, gusts and, on the first eight days, the 0 °C level.

The page therefore assumes nothing and decides from each answer: a measure that reads the same at both ends on
every day of a table is shown once, and a note names it.

## A time without a time zone database

The requests send `timezone=auto`, so each forecast holds the offset of the time zone of the station
(`utc_offset_seconds`, 3 600 for Gourette on 2026-12-17). The resort page writes the time of the fetch with that
offset, "(resort time)", and the Worker bundle holds no time zone database. A forecast without its fetch time or
without an offset is shown with its source alone.

## The map of every resort

`/{lang}/map` shows every station on one map, whatever its country.

- **The list is the data.** The server writes every station as a card of a list, sorted by the measure, with its
  figures, its coordinates and the text of its marker. `web/map.js` builds the map from that list and asks the site
  for nothing: without JavaScript or WebGL the page is the list. Without a forecast the list still holds every
  station, with dashes.
- **Cost.** The page reads the bulletins of `/api/stations`, as the home page does: one request to Open-Meteo for
  every hundred stations, and none while the Worker holds the answer. It makes no request per station.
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
