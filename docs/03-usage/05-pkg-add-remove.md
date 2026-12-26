
# `pkg-add` / `pkg-remove`

Add a dependency or local workspace project to `Jekt.toml` (`pkg-add`), or remove dependencies from `Jekt.toml` (`pkg-remove`, alias: `pkg-rm`).

## Basic Usage

Add a `pkgconf` dependency, optionally with a version requirement (quote operators such as `>=` in your shell):

```sh
jekt pkg-add zlib
jekt pkg-add "fmt@>=10"
```

Add to `[dev-dependencies]` or `[private-dependencies]`, or mark a dependency optional:

```sh
jekt pkg-add doctest --dev
jekt pkg-add mylib --private
jekt pkg-add foo --optional
```

Add a local Jekt project as a workspace dependency:

```sh
jekt pkg-add --path ../my-lib
```

Preview changes without modifying `Jekt.toml`, or skip `pkgconf` verification:

```sh
jekt pkg-add zlib --dry-run
jekt pkg-add mylib --no-verify
```

Remove one or more dependencies (optionally scoped to a table; `pkg-rm` is an alias for `pkg-remove`):

```sh
jekt pkg-remove zlib
jekt pkg-rm doctest --dev
jekt pkg-remove my-lib --workspace
jekt pkg-remove foo bar --dry-run
```

## Arguments

### `[SPEC]` (`pkg-add` only)

Dependency specification in `<NAME>` or `<NAME>@<REQ>` format. Optional in the CLI syntax.

- Without `--path`, `[SPEC]` is required; `<NAME>` alone is verified with `pkgconf` unless `--no-verify` is passed.
- With `--path <DIR>`, `[SPEC]` may be omitted. If provided, it must use `<NAME>` without `@<REQ>` and match the `.pc` package name exported by the target project; otherwise `pkg-add` errors.

### `<NAMES>...` (`pkg-remove` only)

One or more dependency names to remove.

## Options

Unless marked otherwise, options apply to both `pkg-add` and `pkg-remove`.

### `--dev`

Targets `[dev-dependencies]` (adds to it with `pkg-add`, or removes only from it with `pkg-remove`). For `pkg-add`, mutually exclusive with `--private` and `--path`.

### `--private`

Targets `[private-dependencies]` (adds to it with `pkg-add`, or removes only from it with `pkg-remove`). For `pkg-add`, mutually exclusive with `--dev` and `--path`.

### `--dry-run`

Prints planned changes without modifying `Jekt.toml`.

### `--path <PATH>` (`pkg-add` only)

Adds a local `.pc`-exporting Jekt project as a workspace dependency. The target must contain `Jekt.toml` and a library target with `export-pc` enabled; self-dependencies are rejected. Cannot be combined with `@<REQ>`, `--dev`, `--private`, or `--optional`.

### `--optional` (`pkg-add` only)

Marks the dependency as optional. Mutually exclusive with `--path`.

### `--pkgconf <PKGCONF>` (`pkg-add` only)

Path or name of the `pkgconf` executable. Falls back to `[toolchain].pkgconf` in `Jekt.toml`, then `pkgconf`.

### `--with-path <WITH_PATH>` (`pkg-add` only)

Additional `pkgconf` search path for `.pc` files. Can be specified multiple times.

### `--no-verify` (`pkg-add` only)

Skips `pkgconf` verification when adding a dependency.

### `--workspace` (`pkg-remove` only)

Removes only from `[workspace-dependencies]`. `--dev`, `--private`, and `--workspace` are mutually exclusive; without any of them, `pkg-remove` removes the named dependencies from all four dependency tables.

## Notes

- **Alias:** `pkg-rm` is an alias for `pkg-remove`.
- **Editing and lockfile:** Edits preserve comments in `Jekt.toml`, prune empty dependency tables on removal, and keep an existing `Jekt.lock` in sync when present.
- **Qt modules:** Adding or removing Qt module dependencies emits a warning or hint when related `[qt]` settings may need attention. See the Qt Widgets guide for details.
- **1-character module names:** Some versions of `pkgconf` fail silently (exit status 1, no output) when querying a 1-character `.pc` basename via `PKG_CONFIG_PATH`. Use module names of 2 or more characters; Jekt prints a diagnostic hint when this occurs.
