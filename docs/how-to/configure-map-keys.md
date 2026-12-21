# Configure the map keys

This guide sets, restricts and rotates the two optional keys of the site: `CARTO_KEY`, for the map style, and
`MAPTILER_KEY`, for the satellite view of a resort map.

Both keys are optional. Without `CARTO_KEY` the server asks Carto for the style with no key. Without `MAPTILER_KEY`
the map has no satellite source and its button stays hidden. In each case the server writes one log line.

The two keys do not have the same secrecy: the Carto key never leaves the server, the MapTiler key is sent to every
browser. [Maps, keys and the browser](../explanation/maps-and-keys.md) says why.

## Set the Carto key

- **Deployed Worker**: store it as a secret. Do not put it in `wrangler.jsonc`.

    ```sh
    npx wrangler secret put CARTO_KEY
    ```

- **`make worker-dev`**: copy `.dev.vars.example` to `.dev.vars` and set the value there. Git ignores `.dev.vars`.

- **`make run`**: set the environment variable.

    ```sh
    CARTO_KEY=<key> make run
    ```

## Rotate the Carto key

1. Create a new key at Carto.
2. Run `npx wrangler secret put CARTO_KEY` again with the new value. The new secret is live as soon as the command
   returns.
3. Revoke the old key at Carto.

## Set the MapTiler key

1. In the [MapTiler account](https://cloud.maptiler.com/account/keys/), give the key the domain of the site as its
   only **Allowed HTTP origin**, without protocol or port. A key with no restriction works from any site, on your
   quota.

2. Store it as a secret. Do not put it in `wrangler.jsonc` or in any tracked file.

    ```sh
    npx wrangler secret put MAPTILER_KEY
    ```

3. Open a resort page, such as `/en/resort/gourette`, and check that the map has its satellite button.

If you use a Preview of the Worker, it has another domain: allow that domain too, or the imagery fails there.

## Use a MapTiler key in development

Never use the production key locally.

1. Create a second key whose allowed origins are `localhost`, the origin of `make worker-dev`, and `127.0.0.1`, the
   origin of `make run`. MapTiler warns that such a rule matches any machine, so that key must not be the one of the
   site.

2. For `make worker-dev`, set it in `.dev.vars`. For `make run`:

    ```sh
    MAPTILER_KEY=<key> make run
    ```

## Read the keys from Infisical

`hack/secrets.sh` reads both keys from Infisical and exports them in your shell, for `make run`: `CARTO_KEY` from
the secret `UBAC_API_KEY` of the folder `/carto`, `MAPTILER_KEY` from the secret `UBAC_API_KEY` of the folder
`/maptiler`.

1. Log in with the [Infisical CLI](https://infisical.com/docs/cli/overview):

    ```sh
    infisical login
    ```

2. Source the script, in bash or zsh. Running it as a program would lose the keys with its process, so it refuses.

    ```sh
    export INFISICAL_PROJECT_ID=<project id>
    . hack/secrets.sh && make run
    ```

    The keys come from the `prod` environment of the project. Set `INFISICAL_ENVIRONMENT` to read another one, such
    as the environment that holds the development MapTiler key. The script names the variables it sets and never
    prints a value.

## Rotate the MapTiler key

1. Create a new key at MapTiler with the same origin restriction.
2. Run `npx wrangler secret put MAPTILER_KEY` again.
3. Delete the old key at MapTiler **two days later**. The Worker and the browsers each keep the map style for a day,
   and a stored style still holds the old key.

## Related

- [Configuration](../reference/configuration.md): where each key is read.
- [Security headers](../reference/security-headers.md): the map hosts the policy allows.
