# Data files

The files of `data/`, which are committed, and of `.cache/`, which git ignores.

| Path                                               | Written by               | Embedded in                                    | Content                                         |
| -------------------------------------------------- | ------------------------ | ---------------------------------------------- | ----------------------------------------------- |
| `data/stations.json`                               | hand                     | `ubac-core`                                    | the first stations of the site                  |
| `data/stations/{country}.json`                     | `make stations`          | `ubac-core`, for the countries of `CATALOGUES` | the catalogue of a country, with its figures    |
| `data/slugs.json`                                  | `make stations`          | no                                             | the slug of each ski area source                |
| `data/domains/{slug}.json`                         | `make domains`           | `ubac-web`                                     | the domain of a station of `data/stations.json` |
| `data/pays.json`                                   | from the Unicode CLDR    | `ubac-core`                                    | French names of the countries                   |
| `data/countries-en.json`, `data/countries-es.json` | from the Unicode CLDR    | `ubac-core`                                    | English and Spanish names of the countries      |
| `data/regions-{lang}.json`                         | from the Unicode CLDR    | `ubac-core`                                    | names of the regions, in `fr`, `en` and `es`    |
| `data/snow-sensors.json`                           | `make snow-sensors`      | `ubac-measures`                                | the sensors near each station                   |
| `.cache/openskidata/`                              | the generator            | no                                             | the OpenSkiData dump and its markers            |
| `.cache/domains/{slug}.json`                       | `make domains-catalogue` | no                                             | the domain of every station of the catalogue    |
| `data/avalanche-areas.json`                        | `make avalanche-areas`   | `ubac-avalanche`                               | the EAWS micro-region of each station           |
| `.cache/eaws-regions/{tag}/`                       | `make avalanche-areas`   | no                                             | the shapes and names of the micro-regions       |
| `.cache/forecasts/avalanche/{source}.json`         | `make avalanche`         | no                                             | the avalanche ratings of a source               |

On this branch `CATALOGUES` holds `data/stations/fr.json`, `data/stations/ad.json`, `data/stations/es.json` and
`data/stations/ch.json`: France, Andorra, Spain and Switzerland.

## Station

A station of `data/stations.json` or of a catalogue file. An unknown member is refused.

| Member          | Type   | Content                                                                                    |
| --------------- | ------ | ------------------------------------------------------------------------------------------ |
| `slug`          | string | public address of the station: lowercase ASCII letters, digits and hyphens                 |
| `nom`           | string | name of the station                                                                        |
| `pays`          | string | two-letter country code                                                                    |
| `region`        | string | ISO 3166-2 code of the region, such as `FR-64`; catalogue files only                       |
| `lat`           | number | latitude, in degrees                                                                       |
| `lon`           | number | longitude, in degrees                                                                      |
| `alt`           | number | reference altitude, in metres                                                              |
| `ski_area`      | string | a source of its OpenSkiData ski area: `openstreetmap:relation/4631854` or `skimap.org:863` |
| `other_sources` | array  | the other sources of the same ski area, written as `ski_area`; catalogue files only        |
| `km`            | object | kilometres of ways of each category of its domain; catalogue files only                    |
| `bottom_m`      | number | altitude of the lowest point of the pistes, in metres; catalogue files only                |
| `top_m`         | number | altitude of the highest point of the pistes, in metres; catalogue files only               |
| `lifts`         | number | lifts in operation, a lift drawn as several ways counted once; catalogue files only        |
| `dump_built_at` | string | when OpenSkiData finished building the dump of these figures, UTC; catalogue files only    |

The members are listed in the order `make stations` writes them. `km`, `bottom_m`, `top_m`, `lifts` and
`dump_built_at` are the figures of the domain of the station: they have the meaning and the value of the members of
its [domain file](#domain-file) with the same name, computed by the same code. The resort page and the forecast pass
read them in place of the domain file. A figure the generator could not compute is left out, and a station whose ski
area has no downhill piste or no lift in operation has none.

`region`, `ski_area`, `other_sources` and the figures are read and never written: the answers of `/api/stations` do
not hold them.

`other_sources` lists the sources of the ski area other than `ski_area`, in the order of the dump, and is left out
when there are none. Two stations whose ski areas share a source are parts of one ski area: Canaro and GrandValira
share `skimap.org:1808`. The list of the nearby resorts of a resort page leaves such parts out (issue #128).

The list of the site, `STATIONS`, is the stations of `data/stations.json` followed by those of each catalogue. A
station of a catalogue is left out when a station before it has its slug or its `ski_area`. A station of
`data/stations.json` takes from the catalogue station of its `ski_area` the `region` it lacks, as a country page groups
its stations by region, the `other_sources` it lacks, and the figures it lacks: this is how each station of
`data/stations.json` gets its own.

Example, the line of Gourette in `data/stations/fr.json`:

```json
{"slug":"gourette","nom":"Gourette","pays":"FR","region":"FR-64","lat":42.946,"lon":-0.336,"alt":1904,"ski_area":"openstreetmap:relation/4631854","other_sources":["skimap.org:863"],"km":{"novice":4.499,"easy":9.921,"intermediate":12.817,"advanced":2.292,"autre":0.013,"remontee":8.276},"bottom_m":1353,"top_m":2455,"lifts":12,"dump_built_at":"2026-12-21T06:20:22.716Z"}
```

## Slug lock

`data/slugs.json` is one object: each member is a source of a ski area, and its value the slug given to it.

```json
{
  "openstreetmap:relation/10183583": "gurtis"
}
```

## Region names

`data/regions-fr.json`, `data/regions-en.json` and `data/regions-es.json` are one object each: each member is the
ISO 3166-2 code of a region of a country of `CATALOGUES`, and its value the name of the region in that language. A
country page names its region groups with them.

```json
{
  "CH-VS": "Valais"
}
```

| File                   | Source                                                                                                           |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `data/regions-en.json` | `cldr-subdivisions-full/subdivisions/en/en.json` of [cldr-json](https://github.com/unicode-org/cldr-json) 49.0.0 |
| `data/regions-fr.json` | `common/subdivisions/fr.xml` of [CLDR](https://github.com/unicode-org/cldr), tag `release-49`                    |
| `data/regions-es.json` | `common/subdivisions/es.xml` of the same tag                                                                     |

CLDR writes the code `CH-VS` as `chvs`. cldr-json leaves out the French and Spanish names, which CLDR holds as
provisional, so they come from the XML. Three changes are made to a CLDR name:

- The generic word that opens it is dropped, with its article: "canton de Berne" is written "Berne", "Provincia de
  Huesca" "Huesca". An article that is part of the name stays: "La Corogne".
- The `²` with which CLDR tells apart two subdivisions of one name is dropped: "La Rioja²" is written "La Rioja".
- The first letter is a capital.

## Domain file

The answer of `/api/domain/{slug}`. An unknown member is refused.

| Member          | Type             | Content                                                                      | Optional |
| --------------- | ---------------- | ---------------------------------------------------------------------------- | -------- |
| `km`            | object           | kilometres of ways of each category that has at least one way                | no       |
| `skimap`        | string           | identifier of the ski area at Skimap.org, one to nine digits                 | yes      |
| `bottom_m`      | number           | altitude of the lowest point of the pistes, in metres                        | yes      |
| `top_m`         | number           | altitude of the highest point of the pistes, in metres                       | yes      |
| `lifts`         | number           | lifts in operation, a lift drawn as several ways counted once                | yes      |
| `dump_built_at` | string           | when OpenSkiData finished building the dump, UTC: `2026-12-16T23:43:57.227Z` | yes      |
| `ways`          | array of objects | the pistes and the lifts                                                     | no       |

An optional member the generator could not compute is left out of the file. Only the map of the resort page reads a
domain file; its figures are also in the station (see [Station](#station)).

A way:

| Member     | Type            | Content                                                        |
| ---------- | --------------- | -------------------------------------------------------------- |
| `name`     | string or null  | name of the way                                                |
| `category` | string          | one of the categories below                                    |
| `line`     | array of points | each point `[longitude, latitude]`, as a GeoJSON LineString    |

Categories, which are also the keys of `km`:

| Value          | Way                                              |
| -------------- | ------------------------------------------------ |
| `novice`       | piste for beginners                              |
| `easy`         | easy piste                                       |
| `intermediate` | intermediate piste                               |
| `advanced`     | advanced piste                                   |
| `autre`        | piste of another difficulty, or of none          |
| `remontee`     | lift                                             |

A domain holds the runs of the ski area with the `downhill` use, drawn as lines, and its lifts in operation. Nordic
and ski touring runs, runs drawn as areas and closed lifts are left out.

Example, the start of `data/domains/gourette.json`:

```json
{"km":{"novice":4.499,"easy":9.921,"intermediate":12.817,"advanced":2.292,"autre":0.013,"remontee":8.276},"skimap":"863","bottom_m":1353,"top_m":2455,"lifts":12,"dump_built_at":"2026-12-16T23:43:57.227Z","ways":[
```

## Avalanche areas

`data/avalanche-areas.json` is one object, written by `make avalanche-areas` from the shapes of `eaws/eaws-regions`
at the tag it names. An unknown member is refused.

| Member         | Type   | Content                                                                                    |
| -------------- | ------ | ------------------------------------------------------------------------------------------ |
| `eaws_regions` | string | the tag of `eaws/eaws-regions` the shapes and the names were read from                     |
| `stations`     | object | each slug of the catalogue, and the id of the micro-region it lies in, or `null` for none  |
| `regions`      | object | each micro-region of a station, and its names: `fr`, `en`, `es`                            |

Every station of `STATIONS` is in `stations`, and no other: a test fails until the file is written again after a
change of the catalogue. [Avalanche danger](../explanation/avalanche.md) explains how a station finds its area.

```json
{
  "eaws_regions": "v9.7.1",
  "stations": {
    "arosa-lenzerheide": "CH-5221",
    "les-rousses": null
  },
  "regions": {
    "CH-5221": {
      "fr": "Domleschg - Lenzerheide",
      "en": "Domleschg - Lenzerheide",
      "es": "Domleschg - Lenzerheide"
    }
  }
}
```

## Snow sensors

`data/snow-sensors.json` holds the sensors of the networks whose measures a resort page shows, and the sensors of
each resort: those within 15 km of it, at an altitude of its pistes, the nearest first (see
[Measured snow](../explanation/measured-snow.md)). `make snow-sensors` downloads the lists of the networks and writes
it; `cargo run --package ubac-measures -- links` writes it again from the sensors it lists, without the network. An
unknown member is refused.

| Member     | Type   | Content                                                                           |
| ---------- | ------ | --------------------------------------------------------------------------------- |
| `sensors`  | array  | every sensor the networks listed, linked or not, in the order of their identifier |
| `stations` | object | for the slug of each resort that has a sensor, its links, the nearest first       |

A sensor:

| Member    | Type   | Content                                                                                                                                                     |
| --------- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `network` | string | `meteo-france`, the nivo-meteorological network, `slf`, the IMIS network, or `arpa-lombardia`                                                               |
| `code`    | string | its code in the network: the five digits of a post, `07950`, the code of an IMIS station, `SLF2`, or the `idsensore` of a sensor of ARPA Lombardia, `14252` |
| `name`    | string | its name, as the network writes it                                                                                                                          |
| `lat`     | number | latitude, in degrees                                                                                                                                        |
| `lon`     | number | longitude, in degrees                                                                                                                                       |
| `alt`     | number | altitude, in metres                                                                                                                                         |

A link:

| Member       | Type   | Content                                                                      |
| ------------ | ------ | ---------------------------------------------------------------------------- |
| `sensor`     | string | the identifier of the sensor, its network and its code: `meteo-france:07950` |
| `distance_m` | number | its distance to the resort, from the coordinates of the catalogue, in metres |

The posts are read from `liste_postes_nivo.csv` of Météo-France, under the
[Licence Ouverte 2.0](https://www.data.gouv.fr/pages/legal/licences/etalab-2-0), credit "Météo-France"; the IMIS
stations of type `SNOW_FLAT` from `https://measurement-api.slf.ch/public/api/imis/stations` of SLF, under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), credit "WSL Institute for Snow and Avalanche Research SLF"
with a link to `www.slf.ch`; the snow sensors that still measure from
`https://www.dati.lombardia.it/resource/nf78-nj6b.json` of ARPA Lombardia, under
[CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), attribution "ARPA - Regione Lombardia" (see
[Snow measurement sources](snow-measurement-sources.md)).

The measures are not in `data/`: a measure pass stores them under `snow-depths.json` in the R2 bucket
`ubac-forecasts`, and `make snow-depths` in `.cache/forecasts/snow-depths.json`. That object holds a `version`, and
for each network that answered a pass, `fetched_at`, when the pass received the answer, in milliseconds since the
epoch, and `readings`, the latest measure of each linked sensor by its code: `depth_cm`, the depth in centimetres,
and `measured_at`, the time of the measure in milliseconds since the epoch, UTC.

## Generator cache

`.cache/openskidata/` holds the three files of the dump (ski areas, runs, lifts) and two markers:

| File        | Content                                                                    |
| ----------- | -------------------------------------------------------------------------- |
| `requested` | its modification time is the last request of the dump                      |
| `built`     | the build time of the dump kept there; absent when it is not known         |

The dump is read at `https://tiles.openskimap.org/geojson`, and its build time in the `run.finishedAt` of
`https://tiles.openskimap.org/metadata.json`. The generator follows
[openskidata-format](https://github.com/russellporter/openskidata-format) 16.0.0.

## Licenses

| Files                                                            | License                                                             | Credit                                                   |
| ---------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------------------------- |
| `data/domains/`, `data/stations/`, `data/slugs.json`             | [Open Database License](https://opendatacommons.org/licenses/odbl/) | © OpenStreetMap contributors, OpenSkiMap.org, Skimap.org |
| `data/pays.json`, `data/countries-*.json`, `data/regions-*.json` | [Unicode License v3](https://www.unicode.org/license.txt)           | © Unicode, Inc.                                          |
| `data/avalanche-areas.json`: the micro-regions and their names   | [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)       | none asked; the site names EAWS on its About page        |
| `data/snow-sensors.json`                                         | Licence Ouverte 2.0, CC BY 4.0, CC0 1.0                             | the networks: see [Snow sensors](#snow-sensors)          |
| the rest of the repository                                       | Apache License 2.0                                                  |                                                          |

## Related

- [Refresh the ski domains](../how-to/refresh-ski-domains.md)
- [Ski domains](../explanation/ski-domains.md)
- [Avalanche danger](../explanation/avalanche.md)
- [Measured snow](../explanation/measured-snow.md)
