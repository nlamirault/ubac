# Snow measurement sources

The networks that measure the snow on the ground near the stations of the site (issue #123): for each one, how its
data is reached, what it takes to reach it, its licence and the credit it asks for. Every fact below was read on the
provider's own pages or answers on 2026-12-23. The resort page shows the measures of the sources marked
**implemented**; [Measured snow](../explanation/measured-snow.md) explains the choices.

| Source                                                                                  | Country               | Access                                   | Licence                     | Status                                               |
| --------------------------------------------------------------------------------------- | --------------------- | ---------------------------------------- | --------------------------- | ---------------------------------------------------- |
| [Météo-France, nivo-meteorological network](#météo-france-nivo-meteorological-network)  | France                | yearly CSV file, no key                  | Licence Ouverte 2.0         | **implemented**                                      |
| [SLF, IMIS network](#slf-imis-network)                                                  | Switzerland           | JSON API, no key                         | CC BY 4.0                   | **implemented**                                      |
| [Météo-France, hourly climatological data](#météo-france-hourly-climatological-data)    | France                | CSV file per department, no key          | Licence Ouverte 2.0         | not implemented: about 20 MB a department and a pass |
| [Météo-France, real-time observations](#météo-france-real-time-observations)            | France                | API, key of an account                   | Licence Ouverte 2.0         | stops here: needs an account and a key               |
| [Meteocat, XEMA network](#meteocat-xema-network)                                        | Spain (Catalonia)     | API with a key, or the open data portal  | intellectual property       | stops here: needs a registration or a licence        |
| [ARPA Lombardia](#arpa-lombardia)                                                       | Italy (Lombardy)      | SODA API, no key                         | CC0 1.0                     | **implemented**                                      |

Andorra, Aragon, Piedmont, the Aosta Valley and South Tyrol were not studied: the issue knows no reusable snow
measure there.

## Météo-France, nivo-meteorological network

The observations of the mountain stations "operated by the partners under agreement with Météo-France for the
monitoring of the snowpack in winter": observation sites of the ski areas, where the depth of the snow on the
ground is read with the other observations of a nivo-meteorological post (clouds, avalanches, kind of snow grains).

- **Dataset**: [Archive réseau nivo-météorologique](https://www.data.gouv.fr/datasets/archive-reseau-nivo-meteorologique),
  by Météo-France on data.gouv.fr, update frequency `daily`.
- **Data**: one gzip-compressed CSV file a year, `;`-separated:
  `https://meteofrance.s3.sbg.io.cloud.ovh.net/data/OBS/NIVOSE/nivo_{year}.csv.gz`. `nivo_2026.csv.gz` was 352 KB on
  2026-12-23, 9 498 rows, rewritten every day at about 06:30 UTC with the observations up to the day before. The file
  of 2027 did not exist yet (`404`). The file is served as `binary/octet-stream`, without a `Content-Encoding`.
- **Members read**: `geo_id_wmo` (WMO number of the post, without its leading zero: `7393`), `validity_time` ("date
  and time of the measure", ISO 8601, UTC) and `ht_neige` ("total depth of the layer of snow, ice or other on the
  ground", in **metres**), described in
  [descriptif_technique_données_nivo.pdf](https://www.data.gouv.fr/api/1/datasets/r/17f749e8-46f0-4987-8745-676108e791d0).
  Météo-France says that `validity_time` "is the only date to take into account" for the time of a measure
  ([dates of the observation data](https://confluence-meteofrance.atlassian.net/wiki/spaces/OpenDataMeteoFrance/pages/457803330)).
- **Posts**: [liste_postes_nivo.csv](https://www.data.gouv.fr/api/1/datasets/r/256cd468-1c46-4523-a5eb-c765c37fb721),
  124 posts with `Latitude`, `Longitude`, `ID` (five digits: `07393`), `Altitude` and `Nom`. The file of 2026 holds
  110 posts, one of them (`7599`) missing from the list; 83 reported between 15 and 22 December, 16 of them in the
  Pyrenees and the others in the Alps.
- **Frequency**: "Fréquence : 12 h" in the documentation; in December 2026 a post reported once a day, sometimes
  twice, mostly between 07:00 and 09:00 UTC.
- **Authentication**: none.
- **Licence**: [Licence Ouverte 2.0](https://www.data.gouv.fr/pages/legal/licences/etalab-2-0) (`lov2` on the dataset). "Sans redevance sous Licence Ouverte d'Etalab. La source
  à indiquer est « Météo-France »"
  ([Observations in situ](https://confluence-meteofrance.atlassian.net/wiki/spaces/OpenDataMeteoFrance/pages/888143886)).
- **Credit asked**: "sa source (au moins le nom de « Météo-France ») et la date de dernière mise à jour de la donnée
  réutilisée", for example "Météo-France - Données originales téléchargées sur <https://meteo.data.gouv.fr>, mise à
  jour du 19 septembre 2024"
  ([reuse rights](https://confluence-meteofrance.atlassian.net/wiki/spaces/OpenDataMeteoFrance/pages/457803314)).
- **Status**: implemented. The resort page names Météo-France beside the figure, with the date of the measure.

## SLF, IMIS network

The automatic stations of the WSL Institute for Snow and Avalanche Research SLF in the Swiss Alps.

- **API**: [SLF Measurement API](https://measurement-api.slf.ch/) 1.1.0, described by its
  [OpenAPI document](https://measurement-api.slf.ch/openapi.json), which declares no security scheme.
- **Stations**: `GET /public/api/imis/stations`, 207 active stations on 2026-12-23 (205 in Switzerland, 2 in
  Liechtenstein), each with `code`, `label`, `lat`, `lon` (WGS84), `elevation` (m) and `type`: 127 `SNOW_FLAT` ("snow
  station in a flat field"), 67 `WIND`, 7 `FLOWCAPT` and 6 `SNOW_SLOPE`.
- **Measures**: `GET /public/api/imis/measurements`, "measurements for all active IMIS stations for the last 24h",
  every 30 minutes: 9 907 rows and 3.4 MB of JSON on 2026-12-23. Each row holds `station_code`, `measure_date`
  ("timestamp of measurement in UTC") and `HS` ("height of snowpack, total thickness of snowpack, instantaneous, cm"),
  or `null`, with the other variables of the station. `GET /public/api/imis/daily-snow` gives snow values "modeled by
  the snowpack model": it is not read.
- **Authentication**: none.
- **Licence**: "The data is subject to the licence CC BY 4.0"
  ([SLF data service](https://www.slf.ch/en/services-and-products/slf-data-service/)).
- **Credit asked**: "When displaying, processing or otherwise using the data, there must be a clearly visible
  reference to the data source (WSL Institute for Snow and Avalanche Research SLF), in the case of digital products as
  link (<https://www.slf.ch>)."
- **Terms of use**: the same page says "By obtaining the data, the client accepts the terms of use on this page".
  Those terms add that the interfaces "are not dimensioned to directly serve the requests of the customers'
  information systems" and that "It is not permitted to use electronically provided services of the SLF in a form
  that could impair, overload or damage the infrastructure of the SLF". They recommend, without requiring it, a
  registration by email to the "Live measurement and model data" mailing list, to hear of changes.
- **Status**: implemented, with one request a pass, never one a page view. The resort page links <https://www.slf.ch> beside
  the figure.

## Météo-France, hourly climatological data

The hourly data of every station of Météo-France, the automatic Nivose stations of the high mountains among them.

- **Dataset**: [Données climatologiques de base - horaires](https://www.data.gouv.fr/datasets/donnees-climatologiques-de-base-horaires),
  `lov2`, `daily`: "quotidiennes pour les deux dernières années".
- **Data**: one gzip-compressed CSV file a department and a period, such as
  `https://meteofrance.s3.sbg.io.cloud.ovh.net/data/synchro_ftp/BASE/HOR/H_73_latest-2025-2026.csv.gz`, 20.6 MB for
  Savoie on 2026-12-23, 19.3 MB for Isère, 18.3 MB for Haute-Savoie and 15.1 MB for the Pyrénées-Atlantiques.
  `NEIGETOT` is the "hauteur de neige totale au sol (en cm)"
  ([H_descriptif_champs.csv](https://meteofrance.s3.sbg.io.cloud.ovh.net/data/synchro_ftp/BASE/HOR/H_descriptif_champs.csv)).
- **Authentication**: none. **Licence and credit**: those of the nivo-meteorological network above.
- **Status**: not implemented. A pass would download and decompress tens of megabytes for the mountain departments,
  in the 128 MB of memory of a Worker isolate, to read a few hundred rows.

## Météo-France, real-time observations

The "Données d'observation du réseau sol" dataset, every 6 minutes or every hour over the last 24 hours, points to
the API portal of Météo-France ([portail-api.meteofrance.fr](https://portail-api.meteofrance.fr/web/fr/)).

- **API**: "API Ciblée Données d'Observation", one station a request
  ([documentation](https://confluence-meteofrance.atlassian.net/wiki/spaces/OpenDataMeteoFrance/pages/853639294)).
- **Authentication**: an API key of an account of the portal. A request without one, to
  `https://public-api.meteofrance.fr/public/DPObs/v1/liste-stations`, is answered `401 Unauthorized` with
  `WWW-Authenticate: … API Key realm="WSO2 API Manager"`.
- **Licence**: Licence Ouverte 2.0, as above.
- **Status**: stops here. It needs an account on the portal and a key; neither was asked for.

## Meteocat, XEMA network

The automatic stations of the Servei Meteorològic de Catalunya. The variable 38 is the "Gruix de neu a terra", in cm.

- **API**: the [API of Meteocat](https://apidocs.meteocat.gencat.cat/documentacio/acces-ciutada-i-administracio/)
  needs a key, asked for with a form that requires a NIF and an agreement to the conditions of use; the free plan
  is for personal use, students, research and the administration.
- **Open data portal**: [Dades meteorològiques de la XEMA](https://analisi.transparenciacatalunya.cat/d/nzvn-apee),
  half-hourly, updated continuously, on a SODA API without a key. Its licence is "See Terms of Use", and its
  description says "Tipus de Llicència: Propietat intel·lectual i industrial de METEOCAT", with a link to the
  [legal notice of Meteocat](https://www.meteo.cat/wpweb/avis-legal/). That notice forbids "Qualsevol forma, directa o
  indirecta, d'extracció i/o reutilització de la totalitat o d'una part substancial del contingut de qualsevol base
  de dades" and tells a user who wants to reuse such content to contact Meteocat "amb la finalitat d'obtenir una
  llicència per a aquesta reutilització".
- **Status**: stops here. It needs a registration and a key for the API, or a licence from Meteocat for the data of
  the portal.

## ARPA Lombardia

The automatic stations of the regional environment agency of Lombardy, on the open data portal of the region.

- **Data**: [Dati sensori meteo](https://www.dati.lombardia.it/d/647i-nhxk), "dati rilevati da sensori in campo nel
  mese in corso", every 10 minutes, updated every 6 hours (`idsensore`, `data` in "ora solare", `valore`), on a SODA
  API. **Sensors**: [Stazioni Idro Nivo Meteorologiche](https://www.dati.lombardia.it/d/nf78-nj6b), 57 sensors of
  type `Altezza Neve` (cm), 50 of them active.
- **Authentication**: none. A query without an application token was answered on 2026-12-23. Socrata says that
  without one, throttling is "based on a few simple criteria, mainly source IP address"
  ([application tokens](https://dev.socrata.com/docs/app-tokens.html)).
- **Fields**: the legend of the dataset gives `valore` `-9999` for a missing value, `stato` `VA` or `VV` for a valid
  one (`NA`, `NV`, `NC` invalid, `NI` uncertain, `ND` unavailable) and `idoperatore` `1` for a mean. SODA writes
  every value as a JSON string. "Ora solare" is the standard time of Italy, UTC+1 the whole year: the dataset, last
  updated at 11:30 UTC on 2026-12-23, held measures up to `2026-12-23T12:10:00.000`, which only UTC+1 explains.
- **Licence**: [CC0 1.0 Universal](https://creativecommons.org/publicdomain/zero/1.0/) (`licenseId` `CC0_10`),
  attribution "ARPA - Regione Lombardia". CC0 asks for no credit; the site gives it all the same.
- **Status**: implemented. The site has no Italian station yet, but within 15 km and at the altitude of their pistes
  its sensors reach 8 Swiss stations near the border; 2 of them, Alpe di Neggia and San Bernardino, have no other
  sensor. A pass asks only the sensors linked to a station, for the last day, in one query.

## Related

- [Measured snow](../explanation/measured-snow.md): why these sources, and what a pass costs.
- [Data files](data-files.md): `data/snow-sensors.json`, the sensors of each station.
