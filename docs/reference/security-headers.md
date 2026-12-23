# Security headers

Every answer carries the same security headers: pages, files, API answers, errors and unknown addresses. One layer
of the router sets them (`security_headers`, in `crates/ubac-web/src/security.rs`), so the local server and the
Worker send the same ones.

## Headers

| Header                      | Value                             |
| --------------------------- | --------------------------------- |
| `Content-Security-Policy`   | see [the policy](#the-policy)     |
| `X-Content-Type-Options`    | `nosniff`                         |
| `Referrer-Policy`           | `strict-origin-when-cross-origin` |
| `Strict-Transport-Security` | `max-age=31536000`                |
| `Permissions-Policy`        | see below                         |
| `X-Frame-Options`           | `DENY`                            |

`Strict-Transport-Security` has no `includeSubDomains` and no `preload`.

### `Permissions-Policy`

| Answer                      | Value                                                                                                               |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| `/{lang}/map` and its views | `accelerometer=(), camera=(), geolocation=(self), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()` |
| every other answer          | `accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()`     |

## The policy

Built by `content_security_policy`. The same value goes with every answer.

| Directive         | Sources                                                               |
| ----------------- | --------------------------------------------------------------------- |
| `default-src`     | `'self'`                                                              |
| `script-src`      | `'self'`                                                              |
| `style-src`       | `'self'`                                                              |
| `img-src`         | `'self' data: blob:`, the map sources, the two logos                  |
| `connect-src`     | `'self'`, the map sources, the map documents                          |
| `font-src`        | `'self'`                                                              |
| `worker-src`      | `'self'`                                                              |
| `object-src`      | `'none'`                                                              |
| `base-uri`        | `'none'`                                                              |
| `form-action`     | `'self'`                                                              |
| `frame-ancestors` | `'none'`                                                              |

### Map sources

Allowed in `img-src` and in `connect-src` (`MAP_SOURCES`):

| Constant             | Source                                           | What is loaded there                                 |
| -------------------- | ------------------------------------------------ | ---------------------------------------------------- |
| `CARTO_TILES`        | `https://tiles.basemaps.cartocdn.com`            | tiles, sprite and glyphs of the Carto style          |
| `TERRAIN_TILES`      | `https://tiles.mapterhorn.com`                   | Mapterhorn terrain tiles of the 3D view              |
| `SATELLITE_TILES`    | `https://api.maptiler.com/tiles/satellite-v2/`   | MapTiler satellite tiles                             |
| `MAPTOOLKIT_TILES`   | `https://tiles.maptoolkit.org`                   | TileJSON and tiles of the Winter style               |
| `MAPTOOLKIT_SPRITES` | `https://icons.maptoolkit.org`                   | the two sprites of the Winter style                  |

### Map documents

Allowed in `connect-src` only (`MAP_DOCUMENTS`):

| Constant            | Source                          | What is loaded there                              |
| ------------------- | ------------------------------- | ------------------------------------------------- |
| `MAPTOOLKIT_STYLES` | `https://styles.maptoolkit.org` | the Winter style and its language versions        |
| `MAPTOOLKIT_GLYPHS` | `https://fonts.maptoolkit.org`  | the glyphs of the Winter style                    |

### Logos

Allowed in `img-src` only, each as one address:

| Constant          | Address                                                        |
| ----------------- | -------------------------------------------------------------- |
| `MAPTILER_LOGO`   | `https://api.maptiler.com/resources/logo.svg`                  |
| `MAPTOOLKIT_LOGO` | `https://www.maptoolkit.org/assets/maptoolkit-attribution.png` |

## What the pages hold

- No `<script>` block, no `style` attribute and no `on…` attribute. The one exception is the structured data of a
    resort page, `<script type="application/ld+json">`: a data block, which the browser never runs, so `script-src`
    does not apply to it. Its JSON writes every `<` as `\u003c`.
- The data of a script is in `data-` attributes; a color is a class of `web/style.css`.
- MapLibre GL JS is served by the site: see [assets/maplibre/README.md](../../assets/maplibre/README.md).
- The one form of the site is the search, which sends its query to the site.

## Tests

The tests of `crates/ubac-web/src/security.rs` check, among others:

| Test                                                         | Checks                                                   |
| ------------------------------------------------------------ | -------------------------------------------------------- |
| `every_answer_of_the_router_carries_the_security_headers`    | the headers of every kind of answer                      |
| `scripts_and_styles_only_come_from_the_site`                 | `script-src` and `style-src`                             |
| `every_address_a_script_calls_is_allowed_by_connect_src`     | the addresses the scripts of `web/` name                 |
| `pages_hold_no_inline_script_style_or_handler`               | the HTML of the pages, the blocks of structured data     |

## Related

- [Check the Content-Security-Policy in a browser](../how-to/check-the-content-security-policy.md)
- [Maps, keys and the browser](../explanation/maps-and-keys.md): why each header and source is there.
