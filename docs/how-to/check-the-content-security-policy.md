# Check the Content-Security-Policy in a browser

A policy is only proven in a browser. Follow this guide after a change to the policy
(`crates/ubac-web/src/security.rs`), to a map script of `web/`, or to the files of `assets/maplibre/` and
`assets/maplibre-contour/`.

## Steps

1. Start the site:

    ```sh
    make run
    ```

    To check the satellite view too, start it with a development key: see
    [Configure the map keys](configure-map-keys.md#use-a-maptiler-key-in-development).

2. Open the console of the browser.

3. Load each of these pages:

    - `http://127.0.0.1:3000/fr/`
    - `http://127.0.0.1:3000/en/country/fr`
    - `http://127.0.0.1:3000/es/country/fr/ground/2`
    - `http://127.0.0.1:3000/fr/map`
    - `http://127.0.0.1:3000/en/resort/gourette`

4. On the resort page, switch the map to the 3D view, then to the satellite view.

5. On each map, switch to the Winter basemap and back.

6. Check that the console shows no `Content-Security-Policy` message.

## If a script must call a new host

Add the host to the policy in `crates/ubac-web/src/security.rs`, as a constant with the reason it is there. A test
of that file reads the addresses the scripts name and fails when one is missing from the policy:

```sh
make test
```

## Related

- [Security headers](../reference/security-headers.md): the policy, directive by directive.
