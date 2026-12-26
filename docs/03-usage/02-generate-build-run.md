# `generate` / `build` / `run`

Generate Ninja build files without compiling (`generate`), compile the current project (`build`), or build and execute a binary or example target (`run`).

## Basic Usage

Generate `build.ninja` and `compile_commands.json` without building:

```sh
jekt generate
```

Compile the current project (debug/dev by default, or with `--release`):

```sh
jekt build
jekt build --release
```

Build only one binary or example target:

```sh
jekt build --bin sample1
jekt build --example basic
jekt build --examples
```

Build and run the binary target, forwarding arguments after `--`:

```sh
jekt run
jekt run -- --help
jekt run --bin tool -- --flag value
```

Build or run an example target (when defined under `examples/`):

```sh
jekt run --example demo
```

## Arguments

### `[ARGS]...` (`run` only)

Arguments passed to the executed binary after `--`.

## Options

Unless marked otherwise, options apply to `generate`, `build`, and `run`.

### `--release`

Builds artifacts in release mode with optimizations.

### `--profile <PROFILE>`

Builds artifacts using the specified profile.

### `--features <FEATURES>`

Comma-separated list of features to activate.

### `--no-default-features`

Does not activate the `default` feature.

### `--force`

Forces regeneration of `build.ninja` and `compile_commands.json`.

### `--pkgconf <PKGCONF>`

Path or name of the `pkgconf` executable. Default: `pkgconf`. Build commands use this value only and do not read `[toolchain].pkgconf`.

### `--cc <CC>`

Path or name of the C compiler. Overrides `Jekt.toml` and `$CC`.

### `--cxx <CXX>`

Path or name of the C++ compiler. Overrides `Jekt.toml` and `$CXX`.

### `--locked`

Fails if `Jekt.lock` is missing or out of date.

### `--update-lock`

Refreshes `Jekt.lock` before generating or building.

### `--bin <BIN>` (`build` / `run`)

Builds (`build`) only the specified binary target, or names the binary target to run (`run`). An unknown target is an error.

### `--example <EXAMPLE>` (`build` / `run`)

Builds (`build`) or runs (`run`) only the specified example target.

### `--examples` (`build` only)

Builds all example targets under `examples/`.
