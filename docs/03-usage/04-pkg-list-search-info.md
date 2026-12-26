
# `pkg-list` / `pkg-search` / `pkg-info`

Inspect packages known to `pkgconf` using flat subcommands (for example, `jekt pkg-info`, not `jekt pkg info`). These commands are read-only and do not modify `Jekt.toml` or `Jekt.lock`.

## Basic Usage

List all available packages (or names only for scripting/piping):

```sh
jekt pkg-list
jekt pkg-list --names-only
```

Search packages by case-insensitive substring in their name or description:

```sh
jekt pkg-search qt
jekt pkg-search image --names-only
```

Inspect details for a specific package, including static link flags or an extra `.pc` directory:

```sh
jekt pkg-info zlib
jekt pkg-info zlib --static
jekt pkg-info mylib --with-path /opt/custom/lib/pkgconfig
```

## Arguments

### `<QUERY>` (`pkg-search` only)

Case-insensitive substring matched against package names and descriptions.

### `<NAME>` (`pkg-info` only)

Package name to inspect.

## Options

Unless marked otherwise, options apply to `pkg-list`, `pkg-search`, and `pkg-info`.

### `--pkgconf <PKGCONF>`

Path or name of the `pkgconf` executable. Falls back to `[toolchain].pkgconf` in `Jekt.toml`, then `pkgconf`.

### `--with-path <WITH_PATH>`

Additional `pkgconf` search path for `.pc` files. Can be specified multiple times.

### `--names-only` (`pkg-list` / `pkg-search`)

Prints only package names.

### `--static` (`pkg-info` only)

Queries static link flags.

## Notes

- **pkgconf lookup:** `--pkgconf` > `[toolchain].pkgconf` > `pkgconf`.
- **1-character module names:** Some versions of `pkgconf` fail silently (exit status 1, no output) when querying a 1-character `.pc` basename via `PKG_CONFIG_PATH`. Use module names of 2 or more characters; Jekt prints a diagnostic hint when this occurs.
