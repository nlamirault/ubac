# Architecture

ubac is a small site with an unusual shape: one Rust router that runs as a native server on a developer machine and
as a Cloudflare Worker in production, pages written whole by the server, and most of its data compiled into the
binary. This page explains those three choices and how the workspace follows from them.

## One router, two targets

The routes of the site are one axum `Router`, built in `crates/ubac-web/src/lib.rs`. Two thin entry points serve it:
`main.rs` binds it to `127.0.0.1:3000`, and `worker.rs` hands it each request of the Worker, compiled to
WebAssembly.

The benefit is that what runs locally is what runs in production. The security headers are a layer of the router,
so both targets send the same ones. The `Cache-Control` of an answer is set by its handler, so both targets send the
same one. A test asks the router directly, without a network, and what it checks holds for the Worker.

The two targets differ only where the platform does:

- **The cache.** A Worker has the Cache API; the local server has none. The cache sits around the router, in the
  Worker entry point, and the handlers do not know it is there. See [Caching](caching.md).
- **The forecasts.** The Worker reads them from an R2 bucket its Cron Triggers fill, the local server from the
  directory `make forecasts` writes; the avalanche danger levels too, which `make avalanche` writes there. `ForecastFiles` names the place. The pass itself is the same code on both
  targets: it asks its caller for the HTTP client, the store, the timer and the clock (`Services`), because
  `std::time` has no clock in a Worker, and a test gives its own.
- **The domain files of the catalogue.** The Worker reads them from an R2 bucket, the local server from a directory.
  `DomainFiles` names the place, and the handlers ask it without knowing which one it is.
- **The keys.** Worker secrets on Cloudflare, environment variables locally, both read into the same `Keys`.

Everything a handler needs from the outside world is in that state: the addresses of Wikipedia and Carto, the
keys, the places the stored files are read from. The tests replace the addresses with one where nothing listens
and store the forecasts they need, so a test never reaches another host.

## Pages written by the server

The HTML that leaves the server already holds the figures, the dates, the sentences and the lists. The templates
are the files of `web/`, compiled into the binary by [Askama](https://askama.rs), which escapes every value it
writes.

A script does only what needs a browser: the map, its markers, the 3D view, the pistes of a resort. Without
JavaScript every page still shows its forecast, and the measures and the days of the map of every resort are plain
links. This is why each view of the map has an address of its own: a view is something a link can name, a visitor can
share and the back button can return to.

The `/api/` routes are all kept, as a JSON form of the same data, but the pages call only `/api/domain/{slug}`: a
page does not fetch its forecast and build itself.

Writing the page on the server has a cost: a resort page waits for Wikipedia. The wait is short (3 seconds), and
a service that fails, or a forecast that is not stored, does not fail the page. The page answers `200` with its
frame and says that the forecast or the description is unavailable, and it is sent with `no-store` so that no cache
keeps the incomplete page.

## Data in the binary

The stations, the country names, the texts of the three languages, the templates, the scripts, the fonts, MapLibre
and the domain files of the first stations are all compiled into the binary. A Worker has no file system, so this
is partly a constraint. It is also a choice: a deployment is one artifact, nothing is parsed from a file at run
time, and the site never depends on a data source being up to show what it already knows.

The limit is size. The domain files of the eleven first stations weigh 490 kB and fit easily. Those of a whole
continent do not: 2 349 files and 31 MB for Europe on 2026-12-17. So the domain files have two homes. The first
stations keep theirs in the repository and in the binary; the stations of the catalogue have theirs in an R2
bucket, read when a page or `/api/domain/{slug}` needs one. [Ski domains](ski-domains.md) tells that story.

## Three crates

The workspace is cut along what may do I/O and what must build for WebAssembly.

`ubac-core` holds the types everything shares, and does no I/O at all: it opens no socket and no file and reads no
clock. A caller fetches, reads the time and passes both in. That rule is what lets the crate build for the native
target and for wasm32 without a single `cfg`, and what lets its code be tested from fixture files.

`ubac-openskidata` is the generator of the data files. It downloads a dump of several hundred megabytes and writes
files: it is native only, and the site does not depend on it. Keeping it in its own crate keeps its dependencies
out of the Worker.

`ubac-web` is the site. It embeds the domain files itself, and not `ubac-core`, because it is the only crate that
serves them: the other users of `ubac-core` must not carry their 490 kB.

`wrangler.jsonc` stays at the root of the repository, where `npx wrangler` runs, while the Worker is built in the
crate of the site: `worker-build` needs the `Cargo.toml` of a package, not the virtual manifest of the root.

## The words of the code

The site was first in French only, and a part of its code still is: `routeur`, `fiche`, `pays`, `nom`. New code is
written in English. The member names of the JSON answers did not change when the paths became English, which is why
`/api/stations` says `nom` and `jours`. A resort is a `Station` in the code and in the data files.

## Related

- [Crates](../reference/crates.md): the modules of each crate.
- [Routes](../reference/routes.md): what the router serves.
