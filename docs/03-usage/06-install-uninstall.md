# `install` / `uninstall`

Install built binaries, libraries, headers, and `.pc` files (`install`), or remove previously installed files from an install prefix (`uninstall`).

## Basic Usage

Install into the default prefix (`$HOME/.jekt`):

```sh
jekt install
```

Stage an installation under a custom prefix and `DESTDIR`:

```sh
jekt install --prefix /usr/local --destdir /tmp/stage
```

Install only a specific binary target, or preview actions without building or writing files:

```sh
jekt install --bin sample1
jekt install --dry-run
```

Verify or refresh `Jekt.lock` during install:

```sh
jekt install --locked --prefix /usr/local
jekt install --update-lock --prefix /usr/local
```

Uninstall from the default prefix or a staged prefix, optionally targeting a single binary:

```sh
jekt uninstall
jekt uninstall --prefix /usr/local --destdir /tmp/stage
jekt uninstall --bin sample1
jekt uninstall --dry-run
```

## Options

Unless marked otherwise, options apply to both `install` and `uninstall`.

### `--prefix <PREFIX>`

Installation prefix. Default: `$HOME/.jekt`. Relative paths resolve against the current directory; missing or empty `HOME` without `--prefix` is an error.

### `--destdir <DESTDIR>`

Staging directory prepended to the install prefix. When specified, it overrides the `DESTDIR` environment variable. Empty `DESTDIR` is ignored.

### `--bin <BIN>`

Installs (`install`) or uninstalls (`uninstall`) only the specified binary target. An unknown name is an error (`Binary target '<name>' not found`).

### `--dry-run`

Prints planned actions without writing or deleting files. For `install`, it also skips building and generation, and does not write `Jekt.lock` (unless `--locked` is passed, in which case the lockfile is validated read-only).

### Build and Lock Options (`install` only)

`install` accepts the 10 common build and lock options from [`generate` / `build` / `run`](02-generate-build-run.md):

| Option | Description |
| --- | --- |
| `--release` | Builds artifacts in release mode with optimizations. |
| `--profile <PROFILE>` | Builds artifacts with the specified profile. |
| `--features <FEATURES>` | Comma-separated list of features to activate. |
| `--no-default-features` | Does not activate the `default` feature. |
| `--force` | Forces regeneration of `build.ninja` and `compile_commands.json`. |
| `--pkgconf <PKGCONF>` | Path or name of the `pkgconf` executable. Default: `pkgconf`. |
| `--cc <CC>` | Path or name of the C compiler. Overrides `Jekt.toml` and `$CC`. |
| `--cxx <CXX>` | Path or name of the C++ compiler. Overrides `Jekt.toml` and `$CXX`. |
| `--locked` | Fails before building/installing if `Jekt.lock` is missing or out of date. |
| `--update-lock` | Refreshes `Jekt.lock` before building/installing. |

## Notes

- **Default profile and `PATH` warning:** `install` builds the `release` profile by default for any prefix. After installing a binary, when no destdir is used and `--dry-run` is not set, Jekt warns if `<prefix>/bin` is not in `PATH`.
- **Header-only libraries and `.pc` export:** `install` and `uninstall` support header-only library projects. The `.pc` file is installed to `<prefix>/lib/pkgconfig/<name>.pc`. Setting `export-pc = false` under `[lib]` skips `.pc` file generation and installation.
- **`--dry-run` and `Jekt.lock`:** `install --dry-run` does not create or update `Jekt.lock`; `--update-lock` is ignored in dry-run mode, while `--locked` still validates against the existing lockfile.
- **Idempotent and safe removal:** `uninstall` is idempotent, prunes empty header subdirectories, and leaves unrelated files in non-empty subdirectories untouched.
