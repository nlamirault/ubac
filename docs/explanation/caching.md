# Caching

Every answer of the site carries a `Cache-Control` header, and on Cloudflare the Worker stores some answers itself.
This page explains why each answer lives as long as it does, and why the cache is where it is. The values
themselves are in the [Cache reference](../reference/cache.md).

## Two caches, two purposes

The `Cache-Control` header speaks to browsers and proxies. It saves a visitor a request.

The Worker cache protects the services the site depends on. Wikipedia, OpenSnowMap and Carto are free
services with quotas or with a patience to respect. The Worker stores the answers of the routes that call them, so
that a thousand visitors cost one request upstream.

Both use the same lifetime: the Worker stores an answer for the `max-age` of its `Cache-Control`.

## How long, and why

**The forecast of a resort: half an hour. The bulletins of every station: an hour.** Both are what the last
forecast pass stored, and a pass runs three times a day, once a day for a small resort: these lifetimes only say how
soon a browser sees a new pass. They cost Open-Meteo nothing, since no route asks it: see [Forecasts](forecasts.md). The Worker does not
store these answers, which it reads from R2.

**The pages, the style sheet and the scripts: five minutes.** They share one short lifetime because a page calls
functions of its script: a fresh page must not run long with a stale script.

**The Wikipedia summary: a week.** The introduction of an article changes rarely. A week keeps the calls to
Wikipedia to a few per station, and a correction made in Wikipedia shows within a week.

**The map style, the piste tiles, the domain of a resort, the redirects, the logos, the preview image and the
sitemap: a day.** They change rarely, or only with a deployment.

**The fonts and MapLibre: a year, immutable.** The address of each file holds its version. A new version has a new
address, so a browser never needs to ask again.

**Everything else: never.** An error, an unknown address, a page that lacks a block because a service failed or no
forecast is stored. A `502` or a `503` that the next request can turn into an answer must not be kept by anyone.

## Why a resort page may be kept for less

A resort page shows the avalanche danger level of the day only while its bulletin is valid, and a page written a
minute before the end of the bulletin would show it for five more minutes from a cache. A page whose bulletin ends in
less than five minutes is therefore sent with `no-store`, and so is a page whose stored levels could not be read. The
page is written again at the next request, without the level once the bulletin has ended: see
[Avalanche danger](avalanche.md).

## Why a page shows a true time

A resort page prints the time its forecast was fetched. The forecast pass stores the time with the forecast, so a
page shows the time of the fetch and not the time it is served at. With three passes a day that time is up to ten
hours old, up to 24 hours for a small resort, which one pass a day asks, and older when a pass failed: it is true
however old the page and the forecast are.

## Why the cache is around the router

The cache could have been placed around each call to another service. It is around the router instead, in the
entry point of the Worker, for two reasons:

- one lookup answers the request;
- the key is a public address, where the upstream URL of the map style holds the Carto key.

The pages are not stored. A page is written from the stored forecasts and the stored summary, which costs little
more than reading a stored page would. Not storing pages also removes a whole class of mistakes: the Worker can never
serve a page of one language to a visitor of another.

## Why no route reads a query string

The key of a stored answer is its address without the query string, and no stored route reads one. If a route did,
`?n=1`, `?n=2` and so on would each be a new key, and anyone could go around the cache to spend the patience of
Wikipedia.

This is also why the measure and the day of a bulletin are in the path and not in a query string: a cache that
drops the query string cannot mix two views. The search page is the one page that reads a query string, and it
calls no other service.

## Why the cache is never needed

A failure of the cache is logged and the request goes on to the router. Where the Cache API stores nothing, as on
the local server or on a `*.workers.dev` address, every request is a miss and the site still works. The cache makes
the site cheaper and faster; it is not a part the site leans on.

The cache is local to each Cloudflare data center, so the first visitor of each region pays the request upstream.

## A consequence to remember: key rotation

The stored map style holds the MapTiler key. The Worker keeps the style a day, and so does each browser. A new key
therefore reaches every visitor only after two days, and the old key must stay valid that long. The Carto key has
no such delay: it is never in a stored answer.

## Related

- [Cache](../reference/cache.md)
- [Configure the map keys](../how-to/configure-map-keys.md)
