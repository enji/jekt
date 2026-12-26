# `test` / `clean`

Build and run all tests under `tests/` (`test`), or remove build artifacts from `target/` (`clean`).

## Basic Usage

Build and run all test targets:

```sh
jekt test
jekt test --release
```

Run one test target or forward arguments to every executed test binary:

```sh
jekt test --test basic_test
jekt test -- --flag value
```

Remove all build artifacts under `target/`:

```sh
jekt clean
```

Preview removals or clean only a single profile:

```sh
jekt clean --dry-run
jekt clean --release
jekt clean --profile dev
```

## Arguments

### `[ARGS]...` (`test` only)

Arguments passed to each executed test binary after `--`.

## Options

### `test`

`test` accepts the 10 common build and lock options from [`generate` / `build` / `run`](02-generate-build-run.md), plus `--test`.

| Option | Description |
| --- | --- |
| `--release` | Builds artifacts in release mode with optimizations. |
| `--profile <PROFILE>` | Builds artifacts using the specified profile. |
| `--features <FEATURES>` | Comma-separated list of features to activate. |
| `--no-default-features` | Does not activate the `default` feature. |
| `--force` | Forces regeneration of `build.ninja` and `compile_commands.json`. |
| `--pkgconf <PKGCONF>` | Path or name of the `pkgconf` executable. Default: `pkgconf`. |
| `--cc <CC>` | Path or name of the C compiler. Overrides `Jekt.toml` and `$CC`. |
| `--cxx <CXX>` | Path or name of the C++ compiler. Overrides `Jekt.toml` and `$CXX`. |
| `--locked` | Fails if `Jekt.lock` is missing or out of date. |
| `--update-lock` | Refreshes `Jekt.lock` before generating or building. |
| `--test <TEST>` | Runs only the specified test target. An unknown name is an error listing available tests. |

### `clean`

Without `--release` or `--profile`, `clean` removes `target/` and the `compile_commands.json` symlink. It leaves a regular `compile_commands.json` file and `Jekt.lock` untouched, fails when run outside a Jekt project, and is a no-op if `target/` does not exist.

#### `--release`

Cleans only the `release` target directory (and a matching `compile_commands.json` symlink).

#### `--profile <PROFILE>`

Cleans only the specified profile target directory (and a matching `compile_commands.json` symlink).

Profile names are rejected if empty, `.`, or containing `..`, `/`, or `\`. Names containing single dots such as `v1.0` are allowed.

#### `--dry-run`

Prints planned removals without deleting any files.
