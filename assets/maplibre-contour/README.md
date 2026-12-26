# maplibre-contour

The library that draws the contour lines of the map of a station, served by the site itself. The file is embedded in
the binary with `include_str!` (`crates/ubac-web/src/assets.rs`), as the ones of [MapLibre](../maplibre/README.md) are.

| File                        | Served at                    | Size (bytes) | SHA-256                                                            |
| --------------------------- | ---------------------------- | ------------ | ------------------------------------------------------------------ |
| `maplibre-contour-0.2.0.js` | `/maplibre-contour-0.2.0.js` | 31,972       | `1d033eb2af0a08da379126c6c7c0b8f3cf56f21eb4a6d85e3551549e4055f407` |

## Source

The file is `dist/index.min.js` of the npm package `maplibre-contour@0.2.0`
(<https://registry.npmjs.org/maplibre-contour/-/maplibre-contour-0.2.0.tgz>), unchanged: only its name is new. The
integrity of the package in the npm registry is
`sha512-C5MV4+wLkDkCh851/HkQYCTCtEMfkVaLymkYtsc4Bp7ziBLPfKrNhlXrw2IAblo1/Y3xjzgg0dO2bxRSjcAuZQ==`
(read on 2026-12-26). The source is at <https://github.com/onthegomap/maplibre-contour>.

To check the file against the package:

```sh
curl -sSLO https://registry.npmjs.org/maplibre-contour/-/maplibre-contour-0.2.0.tgz
tar -xzf maplibre-contour-0.2.0.tgz
shasum -a 256 package/dist/index.min.js assets/maplibre-contour/*.js
```

## No worker

The library starts its worker from a `blob:` URL, which `worker-src 'self'` refuses. `addReliefSources`, in
`web/common.js`, asks for `worker: false`: the lines are computed on the main thread.

## License

maplibre-contour is under the 3-Clause BSD license, and holds code of d3-contour under the ISC license. `LICENSE.txt`
is the file of the package, unchanged.

## Updating

The version is part of the address, because the file is served with `Cache-Control: immutable`. A new version needs a
new file name in `crates/ubac-web/src/assets.rs`, `crates/ubac-web/src/lib.rs`, `web/resort.html`, the tests under
`crates/ubac-web/` and the table above. Then load a station page in a browser and read its console.
