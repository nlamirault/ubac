# Check a change before a pull request

This guide runs on your machine the checks the continuous integration runs on a pull request. The rules of a
contribution are in [CONTRIBUTING.md](../../CONTRIBUTING.md).

## Before you start

- Install the Rust tools the targets use:

    ```sh
    make install-tools
    ```

- Install [prek](https://github.com/j178/prek), which runs the hooks of `.pre-commit-config.yaml`, and `hawkeye`,
  which checks the license headers. `cargo audit` comes with `make install-tools`.

## Steps

1. Format the code:

    ```sh
    make fmt
    ```

2. Run the linter and the tests:

    ```sh
    make clippy
    make test
    ```

3. If you changed `crates/ubac-web`, build the Worker: the site must also compile for WebAssembly.

    ```sh
    make worker-check
    ```

4. Run every hook on every file, then the tests, in one command:

    ```sh
    make pre-commit
    ```

5. Commit with a sign-off and a [Conventional Commits](https://www.conventionalcommits.org/) subject. The
   `commit-msg` hooks check both.

    ```sh
    git commit -s
    ```

## If a hook changes a file

The formatting hooks (license header, TOML, YAML, Markdown, shell, Rust) write their fix and fail. Read the change
with `git diff`, add it, and run `make lint` again.

## If a new file fails the license header hook

`licenserc.toml` lists the files that need the header of `hack/header.txt`: `*.rs`, `*.sh`, `*.toml`, `*.yaml`,
`*.yml` and `Makefile`. Run `hawkeye format` to add it.

## Related

- [Make targets](../reference/make-targets.md)
