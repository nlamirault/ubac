# Measured snow

The snow on the ground of a forecast is modelled: Open-Meteo computes it, and it can jump from one day to the next
where its models meet (see [Snow on the ground, today only](forecasts.md#snow-on-the-ground-today-only)). Since
issue #123, a resort page also shows, in its card of the day, the depth measured by a sensor near the ski area: the
figure, the name of the sensor, its altitude, its distance to the resort, the time of the measure and its source. This
page explains which networks give it, how a resort gets its sensors, how old a measure may be, what the page says of
it, and what it costs.

## Three networks, chosen by their terms

The networks the issue names were checked against the pages of their providers first, before any code: their access,
their authentication, their licence and the credit they ask are in
[Snow measurement sources](../reference/snow-measurement-sources.md). The site uses a network only when it needs no
account, no key and no agreement, and when its licence allows reuse with credit. Three do:

- **Météo-France, nivo-meteorological network**: the observation sites of the French ski areas, under the Licence
  Ouverte 2.0. One gzip-compressed CSV file a year, rewritten every day.
- **SLF, IMIS network**: the automatic stations of the Swiss Alps of the WSL Institute for Snow and Avalanche Research
  SLF, under CC BY 4.0. One JSON answer with the last 24 hours of every station.
- **ARPA Lombardia**: the snow sensors of the environmental agency of Lombardy, under CC0 1.0, on the SODA API of the
  open data portal of the region. One query for the last day of the sensors linked to a resort. The catalogue holds
  no Italian resort yet, but its sensors near the border reach Swiss resorts, two of which have no other sensor:
  Alpe di Neggia and San Bernardino.

The real-time observations of Météo-France need an account and a key, and the data of Meteocat a registration and a
licence: they stop at the reference page, with what they need. The hourly climatological files of Météo-France need
no key, but are about 20 MB a department.

## Sensors linked once, from the catalogue

A sensor belongs to a resort when it stands within 15 km of the resort, at an altitude of its pistes: from 200 m below
the lowest piste to 200 m above the highest, or 500 m around the reference altitude of a resort whose catalogue entry
lacks the ends of its pistes. A sensor in a valley far below the pistes, or on a summit far above them, measures
another snow. Of the IMIS stations, only those of type `SNOW_FLAT`, a "snow station in a flat field", are sensors: the
`WIND` stations stand on ridges, where the wind takes the snow away, and the few `SNOW_SLOPE` stations on a slope.

The links are computed once, by `make snow-sensors`, from the latitude, the longitude and the altitudes of the
catalogue and the lists of sensors the networks publish, and written into `data/snow-sensors.json`, which the crate
`ubac-measures` embeds (see [Data files](../reference/data-files.md)). No page view and no pass computes a distance:
the distances are those of the file, computed with the functions of `libm`, the same on every machine, as the
distances of the domain files. A test computes the links again from the sensors of the file and the stations of the
catalogue: a resort added to the catalogue, or moved, fails it until `make snow-sensors` runs, or `cargo run --package
ubac-measures -- links`, which links the resorts again to the sensors of the file without the network.

On 2026-12-23 the file lists 124 posts of Météo-France, 127 IMIS stations and 50 sensors of ARPA Lombardia, and links
299 resorts to 246 of them, by 907 links: 158 French resorts of 235, 134 Swiss resorts of 298, 2 resorts of Andorra of
4, and 5 Spanish resorts of 32, the last seven to French posts across the border. A resort page shows the nearest of
its sensors with a measure young enough. When the catalogue gains the Italian resorts, `links` gives those of
Lombardy their sensors from the file, without the network.

## How old a measure may be

A measure is shown while it is younger than an age of its network, checked when the page is written, never when the
pass stores it: a page written a day after the last pass that answered does not show a measure older than the age.

- **Météo-France: three days.** The file of a year is rewritten once a day, at about 06:30 UTC, with the
  observations up to the day before, which a post reads mostly between 07:00 and 09:00 UTC, once a day and sometimes
  twice. In the file of 2026, over the week to 22 December, the last measure of a post was a median 27 hours old at
  the pass of 11:00 UTC, 33 hours at 17:00 and 43 hours at 03:00, and 77 % of the posts had one younger than 48 hours.
  Three days keep the measure of the day before at every pass, and the one of the day before that when a post missed
  a day. During the first three days of January, the pass also reads the file of the year before.
- **SLF: one day.** An IMIS station measures every 30 minutes, and the API answers the last 24 hours: a measure of
  the last day is one of the passes of the day, three a day and at most ten hours apart.
- **ARPA Lombardia: one day.** A sensor measures every 10 minutes, and the portal publishes its measures every 6
  hours: the last one is a few hours old at a pass, and the pass asks the last day only. Its times are in "ora
  solare", UTC+1 the whole year, and are stored in UTC.

The time of a measure is written in UTC, as Météo-France and SLF give it, with `(UTC)` after it. The page of a resort writes
the time of its forecast on the clock of the resort, with the offset Open-Meteo gave with that forecast; a measure
up to three days older would need the offset of its own instant, which changes in March and in October, during the
ski season. The date of the domain is written in UTC too.

## What the page says

The card of the day keeps the forecast first, with its note, "Forecast from an Open-Meteo model, not a measurement".
The measure follows under its own overline, "Measured near the ski area", with its sensor, its time and its source,
and a sentence that says what the sensor measures:

- an IMIS station of type `SNOW_FLAT` stands in a flat field: "Natural snow measured on flat ground near the ski area,
  not on the pistes";
- a post of Météo-France is an observation site of the ski area, read by its observers, and Météo-France does not
  document where on the site the depth is read: "Natural snow read at an observation site near the ski area, not on
  the pistes". The page does not say "flat ground" for it: its technical description gives `ht_neige` as the "hauteur
  totale de la couche de neige, glace, autre, au sol", without the ground it is read on;
- a sensor of ARPA Lombardia is a field sensor of an automatic station, and the agency does not document its ground
  either: "Natural snow measured by a field sensor near the ski area, not on the pistes".

The credit is the one each network asks. Météo-France asks for its name and the date of the last update of the data
reused: the page writes "Météo-France" with the time of the measure. SLF asks for "a clearly visible reference to the
data source (WSL Institute for Snow and Avalanche Research SLF), in the case of digital products as link
(<https://www.slf.ch>)": the page writes that name as a link to `https://www.slf.ch/`. ARPA Lombardia gives its data
under CC0, which asks for no credit: the page writes "ARPA - Regione Lombardia", the attribution of its dataset, as
a link to that dataset all the same. The About page lists the three sources, with their licence and their credit.

A resort without a sensor, or whose sensors have no measure young enough, has its page as before: the card holds no
measure, and says nothing of it.

## What a pass costs

The Worker runs one measure pass after each forecast pass, in the same invocation of its Cron Triggers: three a day.
The pass is the library of `ubac-measures`; `make snow-depths` runs it locally and writes
`.cache/forecasts/snow-depths.json`, which the local server reads.

| What                    | One pass                                                                   | A day, three passes       |
| ----------------------- | -------------------------------------------------------------------------- | ------------------------- |
| Requests to other hosts | 3, one to each network; 4 from 1 to 3 January                              | 9; 12 from 1 to 3 January |
| R2 writes (class A)     | 1: `snow-depths.json`                                                      | 3                         |
| R2 reads (class B)      | 0, and 1 when a network did not answer                                     | 0 to 3                    |
| Downloaded              | about 350 KB from Météo-France, 3.4 MB from SLF, 60 KB from ARPA Lombardia | about 11 MB               |
| Stored                  | `snow-depths.json`, 12 KB on 2026-12-23, replaced by each pass             | 12 KB                     |

The file of Météo-France was 352 KB on 2026-12-23 (about 2 MB once decompressed, 9 498 rows), and the one of the whole
year 2025 was 366 KB: it stays this size through a season. The answer of SLF was 3.4 MB (9 907 rows), and the one
of ARPA Lombardia 59 KB (718 rows of 7 sensors), answered in 0.3 s. The stored object keeps the latest measure of the
linked sensors only: 104 posts, 118 IMIS stations and 7 sensors of ARPA Lombardia on 2026-12-23.

- **Subrequests.** The pass of 03:00 sends 9 requests to Open-Meteo and makes 570 operations on R2 when every request
  is answered (see [The quota](forecasts.md#the-quota)); the measure pass adds 3 requests, 4 in early January, and 1
  or 2 operations, and the avalanche pass 2 requests and 2 operations ([Avalanche danger](avalanche.md)): 14 or 15
  requests to other hosts and at most 574 operations on Cloudflare services. Cloudflare
  allows 50 requests to other hosts and 1 000 to its services on the Free plan, and 10 000 subrequests on the Paid
  one ([Workers limits](https://developers.cloudflare.com/workers/platform/limits/), read on 2026-12-23).
- **CPU.** Decompressing and reading the file of Météo-France took 8.4 ms, reading the answer of SLF 3.4 ms, and the
  one of ARPA Lombardia 0.25 ms, in a
  native release build on an Apple M4 Pro, best of 20 runs on the answers of 2026-12-23. The Worker runs the same
  code compiled to WebAssembly, which is slower, and was not measured: no deployment was made for this change. A
  Cron Trigger of the Paid plan may use 15 minutes of CPU when it runs at intervals of an hour or more, as the three
  of the site do.
- **Memory.** The pass holds the compressed and the decompressed file of Météo-France, about 2.4 MB, then the 3.4 MB
  of the answer of SLF and its rows, under the 128 MB of an isolate.
- **Wall time.** Three downloads, of a few seconds, after the forecast pass of about two minutes, under the 15 minutes
  of a scheduled invocation.
- **Page views.** A resort page reads `snow-depths.json` from R2 when it is written: one read more for each page the
  cache of the Worker does not hold, at the same time as the read of its forecast.

A network that does not answer, or whose answer holds no measure, keeps its measures of the pass before: the pass
then reads the object it replaces, and the pages stop showing those measures once they are too old. When no network
answers, the pass writes nothing.

The queries to ARPA Lombardia were only sent from a developer machine. Without an application token, Socrata throttles
"mainly" by source IP address, and a Worker sends its requests from addresses Cloudflare shares: whether the portal
answers them was not checked, since no deployment was made. A refused query makes ARPA Lombardia a network that did
not answer, as above: one R2 read more, and its measures leave the pages after a day. An application token would
need an account, which this change does not create.

## Related

- [Snow measurement sources](../reference/snow-measurement-sources.md): the access, the authentication, the licence
  and the credit of each network the issue names.
- [Forecasts](forecasts.md): the forecast pass this pass follows.
- [Data files](../reference/data-files.md): `data/snow-sensors.json`.
