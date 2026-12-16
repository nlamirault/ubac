# Fonts

The two families of the site, served by the site itself at `/fonts/{file}`. They are embedded in the binary with
`include_bytes!` (`crates/ubac-web/src/assets.rs`) and declared in `web/style.css`.

| File                                        | Family              | Weights       | Characters | Size (bytes) |
| ------------------------------------------- | ------------------- | ------------- | ---------- | ------------ |
| `bricolage-grotesque-1.001-latin.woff2`     | Bricolage Grotesque | 600, 800      | latin      | 39,464       |
| `bricolage-grotesque-1.001-latin-ext.woff2` | Bricolage Grotesque | 600, 800      | latin-ext  | 17,652       |
| `dm-sans-4.004-latin.woff2`                 | DM Sans             | 400, 500, 700 | latin      | 36,768       |
| `dm-sans-4.004-latin-ext.woff2`             | DM Sans             | 400, 500, 700 | latin-ext  | 18,068       |

Total: 111,952 bytes. Each file is a variable font with one axis, `wght`. One static file per weight and per set of
characters would total 124,372 bytes.

## Source

Both come from the [Google Fonts repository](https://github.com/google/fonts) at commit
`97b86ff6f36da243cc5de16185f9e82eebec2970` (2026-12-11).

| Family              | File in `google/fonts`                                          | Version | SHA-256 of the TTF                                                 |
| ------------------- | --------------------------------------------------------------- | ------- | ------------------------------------------------------------------ |
| Bricolage Grotesque | `ofl/bricolagegrotesque/BricolageGrotesque[opsz,wdth,wght].ttf` | 1.001   | `413e7357809ddd12fd80a96a8a396de0e401638d4acd3cb3e37532f0472ac682` |
| DM Sans             | `ofl/dmsans/DMSans[opsz,wght].ttf`                              | 4.004   | `8cd08d97e89c24d0aa92edd2f0f4c8ee6195eee9b7c9f154865a58b02f0c1c0d` |

The `METADATA.pb` file next to each TTF names the designers' repository and commit:

- Bricolage Grotesque, by Mathieu Triay: <https://github.com/ateliertriay/bricolage> at
  `84745e5b96261ae5f8c6c856e262fe78d1d6efdd`.
- DM Sans, by Colophon Foundry: <https://github.com/googlefonts/dm-fonts> at
  `d0520ba03bd780f5dccb3024854463d44f699b78`.

## License

Both families are under the SIL Open Font License, version 1.1. `OFL-BricolageGrotesque.txt` and `OFL-DMSans.txt` are
the `OFL.txt` files of the two folders above, unchanged. Neither declares a Reserved Font Name.

## How the files were built

The files reproduce what Google Fonts served for
`css2?family=Bricolage+Grotesque:wght@600;800&family=DM+Sans:wght@400;500;700`: the optical size is fixed at 14 for
both families, the width of Bricolage Grotesque at 100, and the weight axis is kept. Fixing the optical size at the
default of each font (96 and 9) gives other letter widths.

Built with fonttools 4.69.1 and brotli 1.2.1 (`uv run --with 'fonttools[woff]' …`):

```sh
LATIN="U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+0304,U+0308,U+0329,U+2000-206F,U+20AC,U+2122,U+2191,U+2193,U+2212,U+2215,U+FEFF,U+FFFD"
LATIN_EXT="U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+0304,U+0308,U+0329,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2020,U+20A0-20AB,U+20AD-20C4,U+2113,U+2C60-2C7F,U+A720-A7FF"
FEATURES="calt,ccmp,dnom,frac,kern,liga,locl,mark,mkmk,numr,pnum,tnum"

fonttools varLib.instancer "BricolageGrotesque[opsz,wdth,wght].ttf" opsz=14 wdth=100 -o bricolage.ttf
fonttools varLib.instancer "DMSans[opsz,wght].ttf" opsz=14 -o dm-sans.ttf

pyftsubset bricolage.ttf --unicodes="$LATIN" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file=bricolage-grotesque-1.001-latin.woff2
pyftsubset bricolage.ttf --unicodes="$LATIN_EXT" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file=bricolage-grotesque-1.001-latin-ext.woff2
pyftsubset dm-sans.ttf --unicodes="$LATIN" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file=dm-sans-4.004-latin.woff2
pyftsubset dm-sans.ttf --unicodes="$LATIN_EXT" --layout-features="$FEATURES" --flavor=woff2 \
  --output-file=dm-sans-4.004-latin-ext.woff2
```

The two character ranges and the feature list are the ones of the Google Fonts stylesheet and files. The Vietnamese
range that Google also offered for Bricolage Grotesque is not kept: no page uses a character of it.

## Updating a font

The version is part of the file name because `/fonts/{file}` is served with `Cache-Control: immutable`. A new version
needs a new file name, in `crates/ubac-web/src/assets.rs`, the tests under `crates/ubac-web/src/`, `web/style.css` and `crates/ubac-web/tests/integration_test.rs`.
