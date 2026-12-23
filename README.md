# ubac

[![License: Apache-2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://github.com/nlamirault/ubac/blob/main/LICENSE)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/nlamirault/ubac/badge)](https://scorecard.dev/viewer/?uri=github.com/nlamirault/ubac)

Ubac is a snow and weather bulletin for ski resorts, in French, English and Spanish.

## Run locally

```sh
make forecasts    # fetch the forecasts into .cache/forecasts, once before the first run
make avalanche    # fetch the avalanche danger levels into .cache/forecasts/avalanche
make run          # native server, http://127.0.0.1:3000
make worker-dev   # Cloudflare Worker, http://localhost:8787
```

## Documentation

The documentation is in [docs/](docs/README.md):

- [Tutorials](docs/tutorials/README.md): run ubac for the first time.
- [How-to guides](docs/how-to/README.md): deploy, configure the map keys, refresh the data.
- [Reference](docs/reference/README.md): routes, API, cache, security headers, configuration.
- [Explanation](docs/explanation/README.md): architecture and design decisions.

## Contributing

Contributions are welcome! Please feel free to submit a Pull Request.
See [CONTRIBUTING](CONTRIBUTING.md)

## License

See [LICENSE](LICENSE)
