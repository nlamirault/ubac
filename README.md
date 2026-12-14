# ubac

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://github.com/nlamirault/ubac/blob/main/LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/nlamirault/ubac/badge)](https://scorecard.dev/viewer/?uri=github.com/nlamirault/ubac)

## Features

## Run locally

```sh
make run          # native server, http://127.0.0.1:3000
make worker-dev   # Cloudflare Worker, http://localhost:8787
```

## Deploy

The site runs as a Cloudflare Worker: the axum router of `src/lib.rs`, compiled to WebAssembly by
`worker-build`. It needs the `wasm32-unknown-unknown` Rust target and `npx`.

```sh
make worker-check   # build only
make deploy         # build and deploy
```

`CARTO_KEY` is optional: set it with `npx wrangler secret put CARTO_KEY`.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.
See [CONTRIBUTING](CONTRIBUTING.md)

## License

See [LICENSE](LICENSE)
