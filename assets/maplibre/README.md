# MapLibre GL JS

The map library of the country pages, the station pages and the map of every station, served by the site itself. The files are embedded in the binary with
`include_str!` (`crates/ubac-web/src/assets.rs`). The browser calls no CDN, and the Content-Security-Policy of the site allows scripts and
style sheets from the site alone.

| File                              | Served at                          | Size (bytes) | SHA-256                                                            |
| --------------------------------- | ---------------------------------- | ------------ | ------------------------------------------------------------------ |
| `maplibre-gl-csp-4.7.1.js`        | `/maplibre-gl-csp-4.7.1.js`        | 731,469      | `55557346a86db282433469a8ca1ff0b4889bfc2809547c809c780171bd4553cf` |
| `maplibre-gl-csp-worker-4.7.1.js` | `/maplibre-gl-csp-worker-4.7.1.js` | 351,603      | `86f6a52cae3b4dfb7141480ec8ed66a8cd6b763cd16d48a2dd7342d245094f98` |
| `maplibre-gl-4.7.1.css`           | `/maplibre-gl-4.7.1.css`           | 65,534       | `576b085fdd9487a65a19215328c1e086c07ce5bf6da09b666b3806d3d008dae9` |

Total: 1,148,606 bytes.

## Source

MapLibre GL JS 4.7.1, from <https://github.com/maplibre/maplibre-gl-js>: tag `v4.7.1`, commit
`87486a5ef2085e600e8fa4e31252629dd8488dcd`, released on 2024-09-23.

The files come from the npm package `maplibre-gl@4.7.1`
(<https://registry.npmjs.org/maplibre-gl/-/maplibre-gl-4.7.1.tgz>), whose integrity in the npm registry is
`sha512-lgL7XpIwsgICiL82ITplfS7IGwrB1OJIw/pCvprDp2dhmSSEBgmPzYRvwYYYvJGJD7fxUv1Tvpih4nZ6VrLuaA==`. They are the files
`dist/maplibre-gl-csp.js`, `dist/maplibre-gl-csp-worker.js` and `dist/maplibre-gl.css` of the package, unchanged: only
the version was added to each name. The same three files, with the same SHA-256, are in `dist.zip` of the GitHub
release `v4.7.1`. All of this was read and compared on 2026-12-15.

To check a file against the package:

```sh
curl -sSLO https://registry.npmjs.org/maplibre-gl/-/maplibre-gl-4.7.1.tgz
tar -xzf maplibre-gl-4.7.1.tgz
shasum -a 256 package/dist/maplibre-gl-csp.js package/dist/maplibre-gl-csp-worker.js package/dist/maplibre-gl.css
shasum -a 256 assets/maplibre/*.js assets/maplibre/*.css
```

The files stay as they were published: the `trailing-whitespace`, `end-of-file-fixer` and `check-added-large-files`
hooks leave this folder alone (`.pre-commit-config.yaml`).

Each script ends with a `sourceMappingURL` comment. The site does not serve the source maps (1.7 and 3.4 MB): the
developer tools of a browser ask for them and receive a 404, which changes nothing for the map.

## Why the CSP build

MapLibre publishes two builds. The default one, `maplibre-gl.js`, holds the code of its web worker as text and starts
the worker from a `blob:` URL, which a policy has to allow with `worker-src blob:`. The CSP build is the same library
in two files, and the worker is started from a file of the site: `carteStation`, in `web/commun.js`, gives its address
with `maplibregl.setWorkerUrl`. The policy keeps `worker-src 'self'`.

The cost is the size: 1,083,072 bytes for the two scripts, against 803,086 bytes for `maplibre-gl.js`.

## License

MapLibre GL JS is under the 3-Clause BSD license. `LICENSE.txt` is the file of the package, unchanged: it also holds
the licenses of the code MapLibre GL JS contains.

## Updating MapLibre

The version is part of each address because the files are served with `Cache-Control: immutable`. A new version needs
new file names, in `crates/ubac-web/src/assets.rs` (handlers), `crates/ubac-web/src/lib.rs` (routes), the tests under `crates/ubac-web/src/`, `web/pays.html`,
`web/station.html`, `web/commun.js` (the address of the worker), `crates/ubac-web/tests/integration_test.rs` and the table above. Then
load a country page and a station page in a browser and read its console: a new version may load its tiles or its
images another way, which the Content-Security-Policy has to allow.
