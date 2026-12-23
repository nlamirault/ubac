# Refresh the ski domains

This guide updates the pistes and the lifts the resort pages show, from the daily dump of
[OpenSkiData](https://openskidata.org/).

There are two sets of domain files:

- the files of `data/domains/`, committed and compiled into the binary, for the stations of `data/stations.json`;
- the files of the R2 bucket `ubac-domains`, for the stations of the catalogue (`data/stations/`).

OpenSkiData allows an automated download at most once a day. The generator keeps the dump in `.cache/openskidata/`
and reads it from there while its last request is less than 24 hours old, so the commands below can be run several
times in a day.

## Refresh the embedded files

1. Write the files, and the catalogue from the same dump:

    ```sh
    make domains
    make stations
    ```

    The generator prints one line per station, with its ways, its kilometres of pistes, its altitudes, its lifts and
    its Skimap.org identifier, then says whether the files are dated by their dump. Each station of the catalogue
    holds the figures of its domain, and a station of `data/stations.json` takes those of its twin in the catalogue:
    the tests refuse an embedded domain file whose figures differ from those of its station.

2. Read the changes:

    ```sh
    git diff --stat data/domains data/stations data/slugs.json
    ```

    A new figure changes many lines of `data/stations/`. A station or a slug that appears, disappears or is renamed
    is a change of the catalogue: check it before keeping it.

3. Link the stations to their snow sensors again, without the network, and run the tests:

    ```sh
    cargo run --package ubac-measures -- links
    make test
    ```

4. Commit the files and [deploy](deploy-the-worker.md). A resort page shows the new domain within a day, the time a
   browser keeps the old answer of `/api/domain/{slug}`.

## Refresh the files of the bucket

The workflow `.github/workflows/publish-domains.yml` does this every Monday at 04:17 UTC, and on a manual run. To do
it by hand:

1. Write the domain file of every station of the catalogue in `.cache/domains/`, which git ignores:

    ```sh
    make domains-catalogue
    ```

    The command prints how many files it wrote and the stations it left out, each with the reason.

2. Check the result locally. `make run` reads `.cache/domains/` when the directory exists, where the Worker reads
   the bucket:

    ```sh
    make run
    ```

3. Send the files to the bucket with the Cloudflare CLI, `cf`. Log in with `cf auth login`, or set
   `CLOUDFLARE_API_TOKEN` to a token with the permission "Workers R2 Storage: Edit".

    ```sh
    make domains-publish
    ```

    The target sends three files at once. If you want another number, set `PUBLISH_JOBS`:

    ```sh
    make domains-publish PUBLISH_JOBS=6
    ```

## If the generation stops

- **A station is named in the error**: it has no `ski_area`, or its ski area is not in the dump, or has no piste or
  no lift in it. No file is written. Fix the `ski_area` of the station: see [Add a resort](add-a-resort.md).
- **The dump cannot be read**: OpenSkiData says its formats are not stable. `crates/ubac-openskidata/src/lib.rs`
  follows `openskidata-format` 16.0.0, and a field that goes missing stops the generation.
- **The download failed**: it still counts as the request of the day. The generator keeps the dump of the day before
  when it has one, and otherwise says how long to wait.
- **A station of the catalogue names no ski area of the dump, or several**: run `make stations` on the same dump
  first.
- **The tests say a station does not hold the figures of its domain file**: `make domains` and `make stations` ran on
  different dumps. Run both again on the dump of the cache.

## If the files have no date

The generator writes `dump_built_at` only when it read the same build time before and after the download. It says
which case it is in: a dump rebuilt during the download, a `metadata.json` that cannot be read, or a cache filled
before the date existed. Run `make domains` again the next day.

## Related

- [Data files](../reference/data-files.md): the members of a domain file.
- [Ski domains](../explanation/ski-domains.md): why the files are built offline.
