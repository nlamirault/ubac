# Ski domains

The pistes and the lifts of a resort come from [OpenSkiData](https://openskidata.org/), the data behind
[OpenSkiMap.org](https://openskimap.org/): a daily dump of the ski areas, the runs and the lifts of OpenStreetMap.
This page explains why the site reads that data offline, and what the figures it shows mean.

## Built offline, served from a file

The site does not ask OpenSkiData when it answers. A generator reads the dump on a developer machine, or in a
scheduled workflow, and writes one file per station. The answer of `/api/domain/{slug}` is that file, sent as it
is.

There are three reasons.

**The terms.** OpenSkiData rebuilds its data daily and allows an automated download "at most once per day". A site
that asked on each visit would break that rule at once. The generator keeps the dump in a cache directory and asks
again only when its last request is a day old. A download that fails still counts as the request of the day.

**The size.** The dump is three GeoJSON files, and the runs alone weigh 250 MB on the wire. A Worker cannot read
that on a request.

**Availability.** A deployment never depends on OpenSkiData being up. A resort page shows its domain from a file
the site already holds.

The price is freshness: a new piste appears on the site after the next generation, not the next day.

## A domain is a ski area, not a radius

In the dump each run and each lift names the ski area it belongs to. A domain is therefore the ways of one ski
area, and not whatever lies within some distance of the resort: two resorts in neighbouring valleys do not borrow
each other's pistes.

Each station names its ski area in `ski_area`, by one of the sources of the ski area: its OpenStreetMap relation or
its Skimap.org number. The identifier OpenSkiData itself gives a ski area cannot be used: it is a hash that changes
with every build, and OpenSkiData says to join on a source identifier instead. For the same reason the three files
of the dump are downloaded and kept together: the runs of one day cannot be matched to the ski areas of another.

The generator refuses to guess. A station without `ski_area`, or whose ski area is missing from the dump or has no
piste or no lift in it, stops the generation, and no file is written. OpenSkiData says its formats are not stable,
so a field that goes missing also stops the generation instead of giving an empty domain.

## The figures are those of the map

A domain file holds three key figures, which the header of a resort page shows next to the kilometres of pistes:
the altitude of the bottom and of the top of the pistes, and the number of lifts.

- **The altitudes** are the lowest and the highest elevation of the points of the pistes. The lifts take no part:
  the cable car that leaves the village of Saint-Lary at 819 m, or the one that reaches the Pic du Midi at 2 856 m,
  would say that one skis there.
- **The lifts** counts the lifts in operation, whatever their type: magic carpets and rope tows count, as in the
  count a resort gives of its own lifts. OpenSkiData has one feature per OpenStreetMap way, so a lift drawn as
  several ways would count several times. Ways that have the same name, the same type and a point in common are one
  lift. Lifts without a name are never joined.

These are the figures of the map, not of the brochure. On 2026-12-17 Wikipedia gives Gourette 1 350 m to 2 450 m
and 12 lifts, where the file says 1 353 m, 2 455 m and 12; Baqueira Beret 1 500 m to 2 610 m and 36 lifts, where
the file says 1 504 m, 2 600 m and 36; and Piau-Engaly 1 400 m to 2 528 m and 11 lifts, where the file says
1 498 m, 2 530 m and 8. The site shows what the open data says, and a figure the dump does not give
is left out and not invented.

The altitudes have a second use. When the bottom and the top are more than 400 m apart, a resort page asks
Open-Meteo for the forecast at both, and shows the top with the bottom beside it: see
[Forecasts](forecasts.md).

## The figures travel with the station

The header of a resort page and its forecast need five things from a domain: the kilometres by category, the
bottom, the top, the lifts and the date of the dump. A domain file holds them, but it also holds every point of
every piste, up to 884 kB for Dolomiti Superski, and the files of the catalogue live in R2. Reading one there to
get five numbers cost a resort page a read of the bucket, and each forecast pass one read per station; the page
lost its figures when the bucket did not answer.

So `make stations` writes the same figures into each station of the catalogue file: `km`, `bottom_m`, `top_m`,
`lifts` and `dump_built_at`, about 150 bytes a station. They are not a second computation. The generator builds the
domain of each station with the code that writes the domain files, from the runs and the lifts of the same dump,
and copies its figures, so a station and its domain file agree when both come from the same dump. The statistics
OpenSkiData gives with each ski area are not used: the figures of a station are those of its domain file, computed
the same way.

The site reads the figures from the station it embeds. The resort page and the forecast pass then read no domain
file, and only the map asks `/api/domain/{slug}` for the pistes. A station whose ski area has no downhill piste or
no lift in operation has no domain file and no figures, and its page shows none.

The stations written by hand in `data/stations.json` hold no figures. Each one has a twin in a catalogue, the
station of the same ski area, and takes its figures when the site reads its stations. Their domain files are
embedded, and a test compares the figures of each with its file: `make stations` and `make domains` must run on the
same dump, or the test says which station differs.

## A date that is not the day the generator ran

A domain file holds the time OpenSkiData finished building the dump it was written from, and the resort page prints
that day with the sources of the domain. The time comes from the `metadata.json` OpenSkiData publishes, never from
the clock of the machine that ran the generator: a file written on Monday from the dump of Sunday says Sunday.

The generator reads that small file before and after the three files of the dump, and keeps the time only when
both readings agree. If the dump was rebuilt during the download, the files have no date, and the page names its
sources without one. A missing date is honest; a wrong one would not be.

## A link to the official piste map, and nothing more

When a ski area has exactly one Skimap.org source, its domain file keeps that identifier, and the resort page links
to the page of the ski area at Skimap.org. It is a link only. The official piste maps belong to their publishers:
the site fetches, stores and relays none of them.

## Two homes for the files

The first stations of the site, written by hand in `data/stations.json`, have their domain files in the repository
and in the binary. This was enough while the site covered the Pyrenees: the eleven files weigh 490 kB, and with
them the Worker was 2 961 KiB (950 KiB gzipped) instead of 2 535 KiB (824 KiB), far from the 64 MiB a Worker may
weigh. On 2026-12-16, eight of the eleven have the link to Skimap.org; Ax 3 Domaines, Les Angles and Saint-Lary do
not.

The site now covers every resort of France, Andorra, Spain and Switzerland, and its catalogue is built to hold
more countries. Their files are too many for the repository and for a Worker. So the catalogue of a country is
written from the dump (`make stations`), its domain files are written out of the repository
(`make domains-catalogue`) and sent to an R2 bucket (`make domains-publish`), and the Worker reads a file there for
the map of a station that has no embedded one. A weekly workflow does the same, well within the once-a-day rule. It
does not rewrite the catalogue: until the next `make stations`, the figures of a page, and the date under them, may
come from a dump older than its map.

The slug of a station is a public address, and the catalogue is rebuilt from data that changes. `data/slugs.json`
is the lock that keeps the two apart: it records the slug given to each ski area source, so a resort keeps its
address when its name changes in OpenStreetMap.

The name in OpenStreetMap is often the official one, with a generic prefix: "Estación de Esquí y Montaña de Sierra
Nevada". A skier says and types "Sierra Nevada". The generator holds the common name of such a ski area,
`COMMON_NAMES` in `crates/ubac-openskidata/src/catalogue.rs`, keyed by its source as the lock is: a new run of
`make stations` keeps the short name, and a new ski area takes its slug from it. The same table drops the word
"Skilift" from the name of a ski area with one lift and a place name ("Skilift Hallau" is "Hallau"), and corrects a
name misspelt in OpenStreetMap ("Gatrisch" is "Gantrisch").

Some ski areas of the dump are not resorts. In Switzerland, one is a sledge run, to which the dump ties 123 railway
segments; one is a 0.3 km fragment of the domain of Les Pléiades, drawn again as a ski area of its own; one has the
same five ways as another ski area under its name in the other order; and one has runs and lifts that all belong to
Arosa Lenzerheide. A page for each would show a resort that does not exist, or the same one twice. The generator
leaves them out: `EXCLUDED`, in `crates/ubac-openskidata/src/catalogue.rs`, lists their sources, each with the
reason, and `make stations` names them among the ski areas it left out. A ski area is matched by its own source,
the one the lock keys its slug by, so a resort that shares a Skimap.org source with an excluded area stays.

## License

The domain files and the catalogue are a part of the OpenSkiData dump, under the Open Database License like the
OpenStreetMap data it comes from. The resort page credits OpenSkiData, OpenSkiMap.org, the OpenStreetMap
contributors and Skimap.org.

## Related

- [Refresh the ski domains](../how-to/refresh-ski-domains.md)
- [Data files](../reference/data-files.md): the members of a station and of a domain file.
