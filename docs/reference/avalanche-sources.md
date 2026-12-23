# Avalanche sources

The sources of the avalanche danger level of a resort page (issue #124): for each one, how it is reached, what access
it asks, its licence and the credit it asks. Every fact below was read on the page it links, on 2026-12-23. The site
shows a source only when it needs no account, no key and no agreement, and when its licence explicitly allows reuse
with credit.

| Source                                                | Area of the site                        | Access                     | Licence               | Shown |
| ----------------------------------------------------- | --------------------------------------- | -------------------------- | --------------------- | ----- |
| [SLF](#switzerland-slf)                               | Switzerland                             | none                       | CC BY 4.0             | yes   |
| [Lauegi](#val-daran-lauegi)                           | Val d'Aran (Spain)                      | none                       | CC BY 4.0             | yes   |
| [EAWS micro-regions](#eaws-micro-regions)             | every area, at build time               | none                       | CC0 1.0               | yes   |
| [Météo-France](#france-météo-france)                  | France, Andorra                         | account and authentication | Licence Ouverte 2.0   | no    |
| [avalanche.report](#avalanchereport-and-the-eaws-map) | Tyrol, South Tyrol, Trentino, Carinthia | none                       | CC BY 4.0             | no    |
| [EAWS aggregate](#avalanchereport-and-the-eaws-map)   | every EAWS member                       | none                       | none granted          | no    |
| [ICGC](#catalonia-icgc)                               | Catalan Pyrenees                        | none, API not documented   | CC BY 4.0, to confirm | no    |
| [Andorra](#andorra)                                   | Andorra                                 | none                       | none found            | no    |
| [AEMET](#spain-aemet)                                 | Spanish massifs                         | API key                    | not read              | no    |
| [Aragon](#aragon)                                     | Aragon Pyrenees                         | none                       | none for the data     | no    |

## Switzerland: SLF

The avalanche bulletin of the WSL Institute for Snow and Avalanche Research SLF.

- **Access**: CAAML through `https://aws.slf.ch/api/bulletin/caaml`, one JSON answer per language:
  `https://aws.slf.ch/api/bulletin/caaml/{de,fr,it,en}/json` ("The avalanche bulletin data can be obtained as CAAML
  … via the API <https://aws.slf.ch/api/bulletin/caaml>", [SLF data service](https://www.slf.ch/en/services-and-products/slf-data-service/)).
  The answer of `en` was 2.0 MB on 2026-12-23: 135 bulletins of one region each, ids `CH-1111` to `CH-8213`, the
  EAWS micro-regions. The warning regions are also at `https://aws.slf.ch/api/warningregion/`, as GeoJSON or KML.
- **Update**: "the avalanche bulletin is published daily at 5 pm", valid "until 5 pm the next day", and "updated at
  8 am … when the evening bulletin indicates danger level 3 (considerable) or higher anywhere in Switzerland"
  ([Publication times and validity](https://www.slf.ch/en/avalanche-bulletin-and-snow-situation/about-the-avalanche-bulletin/publication-times-and-validity/)).
- **Authentication**: none. "The data that can be obtained through the channels mentioned on this page are free of
  charge." The same page says: "By obtaining the data, the client accepts the terms of use on this page." Those terms
  forbid using the services "in a form that could impair, overload or damage the infrastructure of the SLF", exclude
  any liability, and say that "the SLF does not provide a stand-by service".
- **Licence**: "The data is subject to the licence CC BY 4.0."
- **Credit asked**: "When displaying, processing or otherwise using the data, there must be a clearly visible
  reference to the data source (WSL Institute for Snow and Avalanche Research SLF), in the case of digital products
  as link (<https://www.slf.ch>)." The resort page writes it next to the level, and the About page lists it.
- **Asked, not required**: "we recommend that you send a message to data(at)slf.ch" to join the "Avalanche Bulletin"
  mailing list, and "Please link to our feedback tool" (`https://pro.slf.ch/reply/public/#/`). Joining the list is
  for the maintainer to decide; nobody subscribed for the project.

## Val d'Aran: Lauegi

The avalanche bulletin of the Centre de Lauegi d'Aran, the avalanche service of the Conselh Generau d'Aran: the name
of the site and of the service in the metadata of the EAWS shapes.

- **Access**: the [open data page](https://lauegi.report/content/more/open-data.ES-CT-L/en.html) lists
  `http://static.lauegi.report/albina_files_local/latest/ES-CT-L_{lang}.xml`, which answered 404 on 2026-12-23. The
  same folder serves the CAAML v6 files under the names the site reads
  (`app/config.ES-CT-L.json` of [albina-website](https://gitlab.com/albina-euregio/albina-website) at commit
  `a86e237`): `https://static.lauegi.report/albina_files_local/latest/ES-CT-L_{lang}_CAAMLv6.json`, for `es`,
  `en`, `fr`, `ca` and the other languages of the bulletin. On 2026-12-23 it was one bulletin of 4.6 KB for the
  micro-regions `ES-CT-L-01`, `ES-CT-L-02` and `ES-CT-L-03`, published at 16:00 UTC and valid until 16:00 UTC the next
  day. The metadata of the EAWS shapes names the same file under `albina_files/latest/`, which answered the same.
- **Authentication**: none. "All data developed and generated within this project is freely available."
- **Licence**: "All data provided, such as the avalanche report, weather station data, etc., are licensed under CC BY
  4.0".
- **Credit asked**: the page names no wording. CC BY 4.0 asks for the creator and a link: the site writes "Centre de
  Lauegi d'Aran" with a link to `https://lauegi.report/`.

## EAWS micro-regions

The shapes of the avalanche warning regions of the EAWS members, which give each resort its area at build time.

- **Access**: the repository [eaws/eaws-regions](https://gitlab.com/eaws/eaws-regions), "geodata of avalanche
  warning regions". The site pins the tag `v9.7.1` (commit `fa11ed45c201`, 2026-12-23) and reads
  `public/micro-regions/{CH,FR,AD,ES,ES-CT,ES-CT-L,ES-AR}_micro-regions.geojson.json` and
  `public/micro-regions_names/{fr,en,es}.json`. A polygon holds `id`, and `start_date` and `end_date` for its period
  of use: "Current polygons have no end of validity" (README).
- **Authentication**: none.
- **Licence**: [CC0 1.0 Universal](https://gitlab.com/eaws/eaws-regions/-/blob/v9.7.1/LICENSE).
- **Credit asked**: none. The About page names it.

## France: Météo-France

The 36 bulletins d'estimation du risque d'avalanche (BRA), "1 bulletin avalanche par massif montagneux pour les
massifs des Alpes, de Corse et des Pyrénées, dont l'Andorre", "diffusés de début novembre à fin mai quotidiennement,
vers 16h00" ([descriptif technique](https://static.data.gouv.fr/resources/archive-des-bulletins-avalanches/20260805-132029/donnees-expertisees-descriptif-bulletin-avalanche-format-xml-20260805.pdf)).

- **Access, live**: "L'accès aux données publiques du bulletin avalanche se fait en téléchargement direct au travers
  d'une API DonneesPubliquesBRA avec authentification depuis le portail des API de Météo-France" (same document), on
  [portail-api.meteofrance.fr](https://portail-api.meteofrance.fr/).
- **Access, archive**: "Ces bulletins sont également archivés sur la plateforme des données publiques data.gouv.fr.
  Les fichiers PDF et XML y sont librement accessibles depuis mars 2016": the dataset
  [Archive des Bulletins Avalanches](https://www.data.gouv.fr/datasets/archive-des-bulletins-avalanches), published by
  Météo-France, whose files are under `https://files.data.gouv.fr/meteofrance/data/BULLETIN/BRA/{yyyy}/{mm}/{dd}/xml/`.
- **Authentication**: an account on the API portal for the live bulletin; none for the archive.
- **Licence**: Licence Ouverte 2.0 (`lov2`), the licence of both datasets on data.gouv.fr
  ([archive](https://www.data.gouv.fr/api/1/datasets/archive-des-bulletins-avalanches/),
  [bulletin](https://www.data.gouv.fr/api/1/datasets/bulletin-destimation-du-risque-davalanche/)).
- **Credit asked**: the attribution of [Licence Ouverte 2.0](https://www.etalab.gouv.fr/wp-content/uploads/2017/04/ETALAB-Licence-Ouverte-v2.0.pdf):
  "mentionner la paternité de l'« Information » : sa source (au moins le nom du « Concédant ») et la date de
  dernière mise à jour de l'« Information » réutilisée".
- **Why it is not shown**: the live API needs an account, which the project does not create on behalf of its
  maintainer. The archive comes a day late. On 2026-12-23 at 14:13 UTC its last folder was `2026/12/21`; there, the
  bulletin of the Aravis, issued on 21 December at 15:53 (`DATEDIFFUSION`) and valid until 22 December at 18:00
  (`DATEVALIDITE`), was uploaded on 22 December at 15:57 UTC: its newest bulletin is expired or about to be. Its file
  names also hold the minute of issue (`Aravis_20261221155300.xml`), listed only by an HTML index.
- **Other endpoint**: the metadata of the EAWS shapes (`public/outline_properties/index.json` at `v9.7.1`) names
  `https://rwg.meteofrance.com/gdss/v1/metronome_bra/blob?…&blob_filename=BRA_{micro_region}.xml` as the API of
  France. It answered `401` without credentials on 2026-12-23, and Météo-France documents no such public access.
- **What it needs**: an account on the API portal of Météo-France and its authentication, held as a secret of the
  Worker. The XML holds the level as `RISQUEMAXI` of `<RISQUE>`, the massif as `ID` and `MASSIF`, and the validity as
  `DATEVALIDITE`; the massifs are the micro-regions `FR-01` to `FR-74` of the EAWS shapes. Revisiting the decision on
  the archive is the maintainer's call.

## avalanche.report and the EAWS map

[avalanche.report](https://avalanche.report/more/open-data) publishes the bulletins of Tyrol, South Tyrol, Trentino
and Carinthia, and the aggregated ratings of the EAWS map.

- **Access**: CAAML v6 at `https://avalanche.report/bulletins/latest/EUREGIO_{lang}_CAAMLv6.json`; the EAWS ratings,
  one file a day for every member, at `https://static.avalanche.report/eaws_bulletins/{date}/{date}.ratings.json`
  (`maxDangerRatings` by micro-region, 131 KB on 2026-12-23, with `FR`, `AD`, `ES-AR`, `ES-CT` and `CH`).
- **Authentication**: none. "Requests must be identified by a unique User-Agent."
- **Licence**: "Avalanche Bulletins (CC BY 4.0)" for the four services above. The page also says, under "Not Covered
  by This License": "Avalanche bulletins of other EAWS members that are displayed in aggregated form" ([open data
  page](https://avalanche.report/content/more/open-data/en.html)).
- **Credit asked**: "Avalanche Warning Service of the Province of Tyrol", "… of the Autonomous Province of Bolzano",
  "… of the Autonomous Province of Trento", "Avalanche Warning Service Carinthia, Office of the Carinthian Provincial
  Government".
- **Why it is not shown**: the site has no resort in Austria or Italy yet (`CATALOGUES`), and the aggregate grants no
  right on the bulletins of Météo-France, Andorra, Aragon, Catalonia or the SLF: each service's own terms apply.

## Catalonia: ICGC

The butlletí de perill d'allaus (BPA) of the Institut Cartogràfic i Geològic de Catalunya
([BPA](https://www.icgc.cat/ca/Ambits-tematics/Riscos-i-emergencies/Allaus/Butlleti-de-Perill-dAllaus-BPA)).

- **Access**: none asked. The metadata of the EAWS shapes names
  `https://bpa.icgc.cat/api/apiext/butlletiglobal?values={date};3` (`;1` Catalan, `;2` Spanish), which answered JSON
  on 2026-12-23: one entry per zone, `id_zona`, `nom_zona` ("Aran - Franja Nord Pallaresa"), `grau_perill_primari`,
  `grau_perill_secundari`, `databutlleti` and `datavalidesabutlleti`. The ICGC pages document no such API.
- **Licence**: "The Creative Commons licence that rules ICGC's information is the Attribution 4.0 International,
  known as CC BY 4.0", and "The current terms of use apply to all information owned by the ICGC", on a page titled
  "Conditions of use of the ICGC's geoinformation" ([Re-use of the information](https://www.icgc.cat/en/ICGC/Public-Information/Transparency/Re-use-information)).
- **Credit asked**: "the user is obliged, in all cases, to quote the source of the used information", with examples
  such as "… of the Institut Cartogràfic i Geològic de Catalunya (ICGC), under a CC BY 4.0 license".
- **Why it is not shown**: the API is not documented by the ICGC, the licence page speaks of geoinformation and does
  not name the bulletin, the zones are numbers and not EAWS micro-regions, and the validity is a day without an hour.
- **What it needs**: the ICGC's word that the BPA and this API are covered by CC BY 4.0 for reuse, the table from its
  zones to the micro-regions `ES-CT-*`, and the hour its bulletin ends.

## Andorra

The bulletin of the Servei Meteorològic Nacional, at [meteo.ad/en/snowstate](https://www.meteo.ad/en/snowstate).

- **Access**: none asked. The metadata of the EAWS shapes names `https://www.meteo.ad/xml/neige.xml`, which answered
  on 2026-12-23 with a date and, for the zones `nord`, `centre` and `sud`, the European level (`europeu`).
- **Licence**: none stated. The [legal warning](https://www.meteo.ad/en/legal) says that access "implies acceptance
  of the conditions set out in this legal notice", and holds no licence and no reuse terms.
- **What it needs**: a licence that allows reuse, and the validity of the bulletin, which the XML does not give.

## Spain: AEMET

The bulletins of the Agencia Estatal de Meteorología for the Spanish massifs it covers (micro-regions `ES-CL`, `ES-GU`,
`ES-NA` and `ES-PE` of the EAWS shapes).

- **Access**: AEMET OpenData answered `401` with `"API key invalido"` to
  `https://opendata.aemet.es/opendata/api/prediccion/especifica/nivologica/1` with an empty key on 2026-12-23. The XML
  that the metadata of the EAWS shapes names, `http://www.aemet.es/xml/montana/p18tarn1.xml`, holds a link to a PDF
  and no level.
- **What it needs**: an AEMET OpenData API key, and its terms of reuse read.

## Aragon

The bulletin of Aludes Aragón, for the micro-regions `ES-AR-01` to `ES-AR-20`.

- **Access**: none asked. The [open data page](https://aludes.aragon.es/open-data/) lists
  `https://static-aludes.aragon.es/bulletins/latest/ES-CT-L_{lang}.xml`, which answered 404 on 2026-12-23. The
  metadata of the EAWS shapes names `https://static-aludes.aragon.es/bulletins/latest/{region}_{lang}_CAAMLv6.json`:
  `ES-AR_es_CAAMLv6.json` answered 16 KB of CAAML the same day.
- **Licence**: the page states one for the software alone: "Todo nuestro programario tiene licencia GPLv3".
- **What it needs**: a licence of the bulletin data that allows reuse.

## Danger levels and colours

The levels are those of the European avalanche danger scale. Their words in the languages of the site are those of
the scale of the EAWS: [English](https://www.avalanches.org/standards/avalanche-danger-scale/) (Low, Moderate,
Considerable, High, Very high), [French, version France](https://www.avalanches.org/wp-content/uploads/2022/09/Echelle_de_risque_davalanche-EAWS.pdf)
(Faible, Limité, Marqué, Fort, Très fort) and [Spanish](https://www.avalanches.org/wp-content/uploads/2022/09/Escala_europea_peligro_aludes_EAWS.pdf)
(Débil, Limitado, Notable, Fuerte, Muy fuerte).

The colours are the "Colors" of the [EAWS downloads](https://www.avalanches.org/downloads/): Low `#ccff66`, Moderate
`#ffff00`, Considerable `#ff9900`, High `#ff0000`. That list gives no colour to Very high: the
[scale](https://www.avalanches.org/wp-content/uploads/2022/09/European_Avalanche_Danger_Scale-EAWS.pdf) draws it
with a tile of black (`#000000`) and red (`#c00000`) squares, the same PDF filling the four other levels with the four
colours above. Two other sets exist and were not taken: the highlights of the text of the danger scale page
(`#cbd859`, `#f1e60d`, `#f49717`, `#e51c20`, black) and the fills of the EAWS icons (`#BAD37C`, `#FFFF00`,
`#FE9800`, `#FE0000`). The CAAML values `no_rating` and `no_snow` are not a level: the page says that the area is not
rated.

## Related

- [Avalanche danger](../explanation/avalanche.md): how the levels are fetched, stored and shown, and what they cost.
- [Data files](data-files.md): `data/avalanche-areas.json`.
