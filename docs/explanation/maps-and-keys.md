# Maps, keys and the browser

The maps are the one part of the site where the browser talks to other services. This page explains which services,
why one key is kept secret and the other is not, and what the security headers protect.

## What the browser may call

The server reads the stored forecasts and asks Wikipedia itself, and writes them into the page. The browser never calls
them. The Content-Security-Policy therefore names neither, and it did not change when the site gained two
languages.

What is left is the map. MapLibre GL JS draws it in the browser, and the browser loads the tiles, the sprites and the
glyphs from their hosts, which serve them without a key. The policy names exactly those hosts.

Two things are relayed all the same:

- **The map style**, `/map/style.json`, because the request to Carto carries a key.
- **The piste tiles**, `/pistes/{z}/{x}/{y}`, so that the 3D view loads them from the origin of the site.

MapLibre itself is served by the site and not by a CDN. That is what keeps `script-src` and `style-src` at
`'self'`: no inline script, no inline style, no third-party origin. The pages hold no `<script>` block and no
`style` attribute; the server gives a script its data in `data-` attributes.

## Two keys, two kinds of secrecy

**The Carto key stays on the server.** The browser asks the site for the style, the server asks Carto with the key,
and the browser receives the JSON alone. Carto serves the tiles, the sprite and the fonts of the style without a
key, so nothing else needs it. The key is never in an answer, never in a cache key and never in a log line.

**The MapTiler key is public by design.** The satellite imagery is tiles the browser loads from MapTiler itself, so
the browser needs the key, and the server writes it into the style. What protects it is not secrecy but the
restriction of the key at MapTiler: it is valid from the origin of the site only. A key with no restriction would
work from any site, on the quota of whoever owns it.

This difference is why the two keys are named fields of a struct in the code, and not two strings in a row: they
must never be swapped.

The policy follows the same care. It allows `https://api.maptiler.com/tiles/satellite-v2/` and not the host alone:
the host would allow the whole MapTiler API with a key any visitor can read.

The imagery is off on every page load, and a hidden layer loads no tile. That keeps the site within the small quota
of the free MapTiler plan. MapTiler requires its text credit on the map, and its logo for a free account: the map
shows both while the imagery is visible.

## A second basemap without a relay

Every map can switch from the default basemap, Carto Voyager, to the
[Winter style](https://docs.maptoolkit.org/map-styles/) of Maptoolkit. It needs no key and no account.

Here the server relays nothing: the browser reads the style and loads its tiles, glyphs and sprites from
Maptoolkit. The style is used under the
[Community License](https://www.maptoolkit.org/tos) of Maptoolkit (read on 2026-12-17), which is free for "a project
distributed under an Open Source Initiative-approved license, provided that the project itself is not operated as a
commercial service", and which forbids mirroring its tiles, fonts and sprites. The license also asks whoever runs the site to use it in a professional or organizational capacity, not as
a consumer: read the terms before deploying a copy of the site.

The attribution rules of Maptoolkit ask for a credit that never folds and for its logo, and the map shows both with
the Winter basemap.

The Winter style draws pistes and lifts itself, in other colours. The OpenSnowMap piste tiles are drawn over them,
so the legend of a resort page holds on both basemaps.

When the Winter style or one of its sources cannot be read, the map shows the default basemap, a sentence says so,
and the choice is forgotten.

## The relief of a flat map

The map of a resort shows its relief without the 3D view: a shading and contour lines, under the pistes. The browser
draws both from the Mapterhorn elevation tiles the 3D view already reads, so the policy names no new host.

[maplibre-contour](https://github.com/onthegomap/maplibre-contour) computes the lines, and the site serves it as it
serves MapLibre. It can run in a worker of its own, but starts it from a `blob:` URL, which `worker-src 'self'`
refuses: the lines are computed on the main thread, and the policy does not change.

Mapterhorn has zoom 12 everywhere, and deeper zooms only where a country publishes a finer elevation model: zoom 16 is
served in the French Pyrenees and is a `404` in Andorra (2026-12-26). The map then uses the closest zoom it has, so the
relief is coarser there and never missing. The console of the browser shows these `404`: they are expected.

The Winter style shades its relief and draws contour lines itself, so this relief goes with the Carto basemap alone. The
map of a country and the map of every resort do not have it: they look at whole regions, where it would cost its
tiles on every visit and hide behind the markers.

## A preference without consent banner

The choice of the basemap is kept in the local storage of the browser, under `ubac-basemap`, only after a click on
the button. It is a display preference the visitor asked for. It holds no identifier, no script sends it anywhere,
and the server never sees it. So the site asks for no consent and has no banner, and the About page says the choice
is kept.

## The position of the visitor

The map of every resort has a "near me" button. The position is asked on a click on that button, never on load.
The answer of the map page is the only one whose `Permissions-Policy` allows the position, and only to the site
itself. Every other page refuses it, so no script, even one that should not be there, can ask for it.

## The other headers

One layer of the router gives the same security headers to every answer: pages, files, API answers and errors
alike. A header that only matters for a page is harmless elsewhere, and one rule for all leaves no route to forget.

`Strict-Transport-Security` has no `includeSubDomains` and no `preload`. Both commit the whole domain the Worker is
attached to, which is not for this site to decide.

An answer the Worker takes from its cache receives the headers again when it leaves. A stored answer would
otherwise keep the policy of the day it was stored, after a deployment changed it.

## A policy is proven in a browser

Tests read the addresses the scripts name and fail when one is missing from the policy. They catch a mistake before
a browser does, but they do not replace one: MapLibre fetches a tile or loads it as an image depending on the
browser, and turns some tiles into `blob:` URLs. After a change to the policy, to the map or to MapLibre, the pages
are loaded in a browser with the console open.

## Related

- [Security headers](../reference/security-headers.md)
- [Configure the map keys](../how-to/configure-map-keys.md)
- [Check the Content-Security-Policy in a browser](../how-to/check-the-content-security-policy.md)
