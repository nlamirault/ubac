# Reference

Reference pages describe ubac as it is: what it serves, what it sends and how it is configured. Use them to look up
an exact address, header, setting or command.

## Available reference

### What the site serves

- [Routes](routes.md): pages, views, files, API routes and the addresses that redirect.
- [API answers](api.md): the JSON of each `/api/` route.
- [Cache](cache.md): the `Cache-Control` of each answer and the cache of the Worker.
- [Security headers](security-headers.md): the headers of every answer and the Content-Security-Policy.

### How the project is built and configured

- [Configuration](configuration.md): `wrangler.jsonc`, the keys, the toolchain and the limits written in the code.
- [Make targets](make-targets.md)
- [Crates](crates.md): the five crates of the workspace.
- [Data files](data-files.md): the files of `data/` and of the generator cache.
- [Avalanche sources](avalanche-sources.md): the avalanche services, their access, licence and credit.
- [Snow measurement sources](snow-measurement-sources.md): the networks that measure the snow near a resort, their
  access, their licence and the credit they ask.

The API of each crate is in its rustdoc: `make doc`.

## What is reference documentation?

Reference describes the machinery: routes, options, commands. It is factual and neutral. It is consulted while
working, not read to learn.
