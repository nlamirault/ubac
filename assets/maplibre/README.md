# MapLibre GL JS

The map library of the country pages, the station pages and the map of every station, served by the site itself. The files are embedded in the binary with
`include_str!` (`crates/ubac-web/src/assets.rs`). The browser calls no CDN, and the Content-Security-Policy of the site allows scripts and
style sheets from the site alone.

| File                               | Served at                           | Size (bytes) | SHA-256                                                            |
| ---------------------------------- | ----------------------------------- | ------------ | ------------------------------------------------------------------ |
| `maplibre-gl-csp-5.24.2.js`        | `/maplibre-gl-csp-5.24.2.js`        | 975,496      | `14a009703ef66cf393b25ceebec2a2ecaf29d3bca09141b811a94c68bc008ad1` |
| `maplibre-gl-csp-worker-5.24.2.js` | `/maplibre-gl-csp-worker-5.24.2.js` | 457,974      | `46c0bbcf88ecb561572360061be97f9dead0e97f2f3acb0f5b4d84e90ffb586c` |
| `maplibre-gl-5.24.2.css`           | `/maplibre-gl-5.24.2.css`           | 70,024       | `ab1e70d59ec40465bae7e7030da2f3ccf28133fd502e62bd598eefbadfd7a732` |

Total: 1,503,494 bytes.

## Source

MapLibre GL JS 5.24.2, from <https://github.com/maplibre/maplibre-gl-js>: tag `v5.24.2`, commit
`0d9cab71d7212212fc4ac72dc4419293b9f0fc72`, released on 2026-12-14. It is the latest release of the 5.x line (the
`latest-5` tag of the npm registry): the `latest` tag is a 6.x release.

The files come from the npm package `maplibre-gl@5.24.2`
(<https://registry.npmjs.org/maplibre-gl/-/maplibre-gl-5.24.2.tgz>), whose integrity in the npm registry is
`sha512-DDk/s+91kHQ7FTz967meLpVdb1+H0g8Sn6izPaT7Mlm2LUcOk+VqcMjiTxoMuWsnvTnrkcIEgDSx7hIVAcqWWQ==`. They are the files
`dist/maplibre-gl-csp.js`, `dist/maplibre-gl-csp-worker.js` and `dist/maplibre-gl.css` of the package, unchanged: only
the version was added to each name. The same three files, with the same SHA-256, are in `dist.zip` of the GitHub
release `v5.24.2`. All of this was read and compared on 2026-12-17.

To check a file against the package:

```sh
curl -sSLO https://registry.npmjs.org/maplibre-gl/-/maplibre-gl-5.24.2.tgz
tar -xzf maplibre-gl-5.24.2.tgz
shasum -a 256 package/dist/maplibre-gl-csp.js package/dist/maplibre-gl-csp-worker.js package/dist/maplibre-gl.css
shasum -a 256 assets/maplibre/*.js assets/maplibre/*.css
```

The files stay as they were published: the `trailing-whitespace`, `end-of-file-fixer` and `check-added-large-files`
hooks leave this folder alone (`.pre-commit-config.yaml`).

Each script ends with a `sourceMappingURL` comment. The site does not serve the source maps (4.9 and 2.4 MB): the
developer tools of a browser ask for them and receive a 404, which changes nothing for the map.

## Why the CSP build

MapLibre publishes two builds. The default one, `maplibre-gl.js`, holds the code of its web worker as text and starts
the worker from a `blob:` URL, which a policy has to allow with `worker-src blob:`. The CSP build is the same library
in two files, and the worker is started from a file of the site: `carteStation`, in `web/common.js`, gives its address
with `maplibregl.setWorkerUrl`. The policy keeps `worker-src 'self'`.

The cost is the size: 1,433,470 bytes for the two scripts, against 1,060,736 bytes for `maplibre-gl.js`.

## License

MapLibre GL JS is under the 3-Clause BSD license. `LICENSE.txt` is the file of the package, unchanged: it also holds
the licenses of the code MapLibre GL JS contains.

## Updating MapLibre

The version is part of each address because the files are served with `Cache-Control: immutable`. A new version needs
new file names, in `crates/ubac-web/src/assets.rs` (handlers), `crates/ubac-web/src/lib.rs` (routes), the tests under
`crates/ubac-web/src/` (`cache.rs`, `security.rs`, `router_tests.rs`), `web/country.html`, `web/resort.html`,
`web/map.html`, `web/common.js` (the address of the worker), `crates/ubac-web/tests/integration_test.rs` and the table
above. Then load a country page, a station page and the map of every station in a browser and read its console: a new
version may load its tiles or its images another way, which the Content-Security-Policy has to allow.

Read the changelog of every release in between. Two things the 5.x line does to a marker, which the scripts of
`web/` answer:

- A marker element without a `role` receives `role="button"`. The markers of the country map are links: they carry
  `role="link"` (`web/country.js`).
- A marker element keeps its own `aria-label` (the 4.x line replaced it with "Map marker"): the buttons of the map of every
  station are named by the script (`web/map.js`).
