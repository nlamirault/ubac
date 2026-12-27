# ubac Documentation

ubac is a snow and weather bulletin for ski resorts, in French, English and Spanish, served as a Cloudflare Worker
written in Rust.

The content is organized following the [Diátaxis framework](https://diataxis.fr/), which structures documentation by
user need.

## Where to start

| I want to...                         | Go to                                |
| ------------------------------------ | ------------------------------------ |
| Run ubac for the first time          | [Tutorials](tutorials/README.md)     |
| Accomplish a specific task           | [How-to guides](how-to/README.md)    |
| Look up a route, a header, a setting | [Reference](reference/README.md)     |
| Understand why ubac works as it does | [Explanation](explanation/README.md) |

## Tutorials

Step-by-step lessons for a first contact with ubac.

- [Getting started](tutorials/getting-started.md): run the site on your machine and read a bulletin. Start here.

## How-to guides

Task-oriented guides for a specific goal.

- [Deploy the Worker](how-to/deploy-the-worker.md)
- [Configure the map keys](how-to/configure-map-keys.md)
- [Refresh the ski domains](how-to/refresh-ski-domains.md)
- [Add a resort](how-to/add-a-resort.md)
- [Run the site locally](how-to/run-the-site-locally.md)
- [Add a text or a language](how-to/add-a-text-or-a-language.md)
- [Check the Content-Security-Policy in a browser](how-to/check-the-content-security-policy.md)
- [Check a change before a pull request](how-to/check-a-change.md)

## Reference

Technical descriptions of what the site serves and how it is configured.

- [Routes](reference/routes.md)
- [API answers](reference/api.md)
- [Cache](reference/cache.md)
- [Security headers](reference/security-headers.md)
- [Configuration](reference/configuration.md)
- [Make targets](reference/make-targets.md)
- [Crates](reference/crates.md)
- [Data files](reference/data-files.md)
- [Snow measurement sources](reference/snow-measurement-sources.md)

## Explanation

Concepts and design decisions.

- [Architecture](explanation/architecture.md)
- [Ski domains](explanation/ski-domains.md)
- [Forecasts](explanation/forecasts.md)
- [Measured snow](explanation/measured-snow.md)
- [Caching](explanation/caching.md)
- [Languages and addresses](explanation/languages-and-addresses.md)
- [Maps, keys and the browser](explanation/maps-and-keys.md)

The visual design system of the site has its own document: [DESIGN.md](../DESIGN.md).

---

*Documentation structured with [Diátaxis](https://diataxis.fr/).*
