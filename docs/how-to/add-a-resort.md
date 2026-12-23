# Add a resort

This guide adds resorts to the site: one resort written by hand with an embedded domain file, or every resort of a
country from the OpenSkiData dump.

A resort is named `station` in the code and in the data files.

## Add one resort by hand

Use this for a resort whose place, name and reference altitude you want to set yourself. Its domain file is
committed and compiled into the binary.

1. Find the ski area of the resort on [OpenSkiMap.org](https://openskimap.org/) and copy one of its sources: its
   OpenStreetMap relation, such as `openstreetmap:relation/4631854` for Gourette, or its Skimap.org number, such as
   `skimap.org:863`. Do not use the identifier OpenSkiData gives the ski area: it changes with every build of the
   dump.

2. Add the station to `data/stations.json`:

    ```json
    { "slug": "gourette", "nom": "Gourette", "pays": "FR", "lat": 42.958, "lon": -0.333, "alt": 1800, "ski_area": "openstreetmap:relation/4631854" }
    ```

    The slug is the public address of the resort, `/{lang}/resort/{slug}`: lowercase ASCII letters, digits and
    hyphens. It does not change once published.

3. Write its domain file:

    ```sh
    make domains
    ```

4. Add the slug to `DOMAINS` in `crates/ubac-web/src/domain.rs`.

5. Run the tests. `every_station_has_a_domain_file` fails while a station of `data/stations.json` has no embedded
   file, and `generated_file_holds_the_links_of_the_catalogue` while `data/snow-sensors.json` does not link the
   stations to their snow sensors: `cargo run --package ubac-measures -- links` writes it again, without the network.

    ```sh
    make test
    ```

6. Commit `data/stations.json`, `data/domains/<slug>.json`, `data/snow-sensors.json` and
   `crates/ubac-web/src/domain.rs`.

If a catalogue already holds a station with the same slug or the same `ski_area`, the station written by hand
replaces it.

## Add every resort of a country

Use this for a whole country. The stations come from the dump, and their domain files go to the R2 bucket, not to
the repository.

1. Write the catalogue of the country, here Spain:

    ```sh
    make stations COUNTRIES=es
    ```

    The command writes `data/stations/es.json` and updates `data/slugs.json`, the lock that keeps the slug of each
    ski area. It prints the number of stations of each country and the ski areas it left out. Without `COUNTRIES`,
    it writes every country of Europe the generator knows.

    If a station has an official name with a generic prefix, such as "Estación de Esquí de Valdesquí", add its
    common name to `COMMON_NAMES` in `crates/ubac-openskidata/src/catalogue.rs`. While the country is not in
    `CATALOGUES`, its slugs are not public yet: change the slug of that ski area in `data/slugs.json` to the one of
    the common name, then run the command again.

    If a ski area is not a resort, such as a sledge run, a fragment of another domain or a copy of another ski area,
    add its source to `EXCLUDED` in the same file, with the reason, and run the command again. Use the source the
    lock keys its slug by. It is then printed as `left out: {name} (Excluded)`; leave its entry in the lock, so that
    its slug is never given to another station.

2. If the country is not embedded yet, add its file to `CATALOGUES` in `crates/ubac-core/src/stations.rs`:

    ```rust
    const CATALOGUES: &[&str] = &[
        include_str!("../../../data/stations/fr.json"),
        include_str!("../../../data/stations/es.json"),
    ];
    ```

3. If the country is new, name its regions: add the ISO 3166-2 code and the name of each region its stations are in
    to `data/regions-en.json`, `data/regions-fr.json` and `data/regions-es.json`, from the CLDR files and with the
    changes listed in [Data files](../reference/data-files.md#region-names). A country page groups its stations
    under these names, and a test fails while a region of a station has none.

4. Link the stations to their snow sensors again, without the network, and run the tests:

    ```sh
    cargo run --package ubac-measures -- links
    make test
    ```

5. Write and publish the domain files of the catalogue: see
   [Refresh the ski domains](refresh-ski-domains.md#refresh-the-files-of-the-bucket).

6. Commit `data/stations/`, `data/slugs.json`, `data/regions-*.json`, `data/snow-sensors.json` and
   `crates/ubac-core/src/stations.rs`, then [deploy](deploy-the-worker.md).

## Related

- [Data files](../reference/data-files.md): the members of a station and of a catalogue file.
- [Ski domains](../explanation/ski-domains.md): why a station names its ski area by a source.
