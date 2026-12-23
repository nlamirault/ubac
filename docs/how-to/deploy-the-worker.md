# Deploy the Worker

This guide deploys ubac to Cloudflare as a Worker, from your machine.

## Before you start

- A Cloudflare account, and `npx` (Node.js). The Make targets run `npx --yes wrangler@4`.
- `rustup` 1.28 or later. `hack/worker-build.sh`, the build command of `wrangler.jsonc`, installs the toolchain of
  `rust-toolchain.toml` and `worker-build`; it installs rustup itself when `cargo` is missing.
- The R2 bucket `ubac-domains`, which `wrangler.jsonc` binds to the Worker as `ubac_domains`. The Worker reads there
  the domain files that are not embedded: see [Refresh the ski domains](refresh-ski-domains.md).
- The R2 bucket `ubac-forecasts`, bound as `ubac_forecasts`, where the Cron Triggers of the Worker store the
  forecasts and the avalanche danger levels. Create it once: `npx wrangler r2 bucket create ubac-forecasts`.
- The Workers Paid plan. A forecast pass parses the forecasts of every station in one scheduled invocation, which
  needs more CPU time than the Free plan gives a Cron Trigger.

## Steps

1. Build the Worker without deploying it:

    ```sh
    make worker-check
    ```

    The command runs `wrangler deploy --dry-run`. The Worker is written to `crates/ubac-web/build/`.

2. Try it locally, in the Workers runtime:

    ```sh
    make worker-dev
    ```

    The site answers at <http://localhost:8787>. `wrangler dev` builds again when a file of `crates/ubac-web/src`
    changes.

3. Deploy:

    ```sh
    make deploy
    ```

4. If you want the satellite view or a Carto key, store the secrets: see
   [Configure the map keys](configure-map-keys.md). The site works without them.

5. Wait for the first forecast pass. The Cron Triggers run at 03:00, 11:00 and 17:00 UTC; until the first pass
   after the first deployment, the pages say that the forecast is unavailable and the forecast routes answer `503`.
   The passes of 11:00 and 17:00 leave the small resorts out: when the first pass is one of them, a small resort has
   no forecast until the next pass of 03:00. Then check that the forecasts are stored:

    ```sh
    curl -s -o /dev/null -w '%{http_code}\n' https://<host>/api/stations
    ```

6. Check that the Worker cache works. Ask twice for a route the Worker stores:

    ```sh
    curl -sI https://<host>/api/summary/gourette | grep -i x-ubac-cache
    ```

    The first answer says `x-ubac-cache: miss`, the second `x-ubac-cache: hit`.

## If every request is a miss

The Cache API of Cloudflare works for a Worker on a custom domain or a route. On a `*.workers.dev` address its
operations may have no effect, and every request is then a `miss`. Attach the Worker to a custom domain.

## If you deploy a copy of the site

Read the terms of the map services first, the Maptoolkit Community License in particular: see
[Maps, keys and the browser](../explanation/maps-and-keys.md).

## Related

- [Configuration](../reference/configuration.md): every key of `wrangler.jsonc`.
- [Cache](../reference/cache.md): what the Worker stores.
