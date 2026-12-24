# Jekt

Jekt is a Cargo-like build-system frontend for C and C++ projects. It reads `Jekt.toml`, discovers sources by convention, resolves dependencies with `pkgconf`, and emits Ninja build graphs with `compile_commands.json`.

- **Project name:** `Jekt`
- **Binary:** `jekt`
- **Manifest:** `Jekt.toml`
- **Package:** `jekt` v0.1.0, Rust Edition 2024
- **Target platform:** Linux-first (POSIX paths, UTF-8, FHS, GCC/Clang flags, `.a`/`.so`)

## Architecture

Jekt is a meta-build frontend built on two core tools:

- **`pkgconf`** — dependency resolution, version checks, and local `.pc` export.
- **Ninja** — build execution, dependency tracking (`-MMD -MF` / `deps = gcc`), parallel builds, and `compile_commands.json` generation from `build.ninja`.

Jekt never implements its own build executor or package manager.

## Runtime Prerequisites

- `ninja`
- `pkgconf` (or pass `--pkgconf pkg-config`)
- `gcc`/`g++` or `clang`/`clang++`
- `ar` (`gcc-ar` / `llvm-ar` are preferred automatically when LTO is enabled)
- For Qt projects: Qt5 or Qt6 `moc`, `uic`, and `rcc` plus the matching `pkgconf` `.pc` files

## Build and Install

```bash
cargo build --release
./target/release/jekt --help

# Optional: install into Cargo's bin directory
cargo install --path .
```

## CLI Quickstart

```bash
# Create a C++ binary project, then build, run, and test it
jekt new myapp
cd myapp
jekt build
jekt run
jekt test
jekt generate

# Other common forms
jekt new mylib --lib
jekt new mylib --header-only
jekt new myapp --template qt
jekt init --name mylib --lib
jekt build --release
jekt build --features foo,bar --no-default-features
jekt build --example basic
jekt run --bin tool -- --flag value

# Install (release default, prefix defaults to $HOME/.jekt)
jekt install
jekt install --prefix /usr/local
DESTDIR=/tmp/stage jekt install --prefix /usr/local
jekt install --dry-run
jekt install --bin tool
jekt install --profile dev

# Clean build artifacts and uninstall installed artifacts
jekt clean
jekt clean --profile dev
jekt clean --release
jekt clean --dry-run
jekt uninstall
jekt uninstall --prefix /usr/local
jekt uninstall --destdir /tmp/stage --prefix /usr/local
jekt uninstall --bin tool
jekt uninstall --dry-run

# Read-only package queries (work outside a Jekt.toml project)
jekt pkg-list
jekt pkg-list --names-only
jekt pkg-search zlib
jekt pkg-search zlib --names-only
jekt pkg-info zlib
jekt pkg-info zlib --static
jekt pkg-info zlib --with-path /usr/local/lib/pkgconfig --pkgconf pkgconf

# Manifest dependency editing (.pc / pkgconf contract only)
jekt pkg-add fmt
jekt pkg-add 'fmt@>= 11.0'
jekt pkg-add libfoo --dev
jekt pkg-add libprivate --private
jekt pkg-add optdep --optional
jekt pkg-add --path ../mylib
jekt pkg-add foo --no-verify
jekt pkg-add foo --dry-run
jekt pkg-remove fmt
jekt pkg-rm fmt libfoo
```

`pkg-*` commands target `.pc` / `pkgconf` dependencies only. `pkg-add --path <DIR>` accepts `.pc`-exporting Jekt projects and writes them to `[workspace-dependencies]`; manual `pkgconf = false` entries stay hand-edited in `Jekt.toml`.

`src/lib.*` targets without a `[lib]` table default to static libraries with `export-pc = true`; internal-only libraries can add `[lib]` with `export-pc = false` to opt out of `.pc` export.

### Commands

- `jekt new <name> [--template|-t <tpl>] [--lib] [--header-only] [--qt] [--c] [--std <std>] [--c-std <std>]`
  Create a new project directory and scaffold files.
- `jekt init [--name <name>] [--force] [scaffold options]`
  Initialize a project in the current directory.
- `jekt build [--release] [--profile <name>] [--features a,b] [--no-default-features] [--force] [--pkgconf <bin>] [--cc <bin>] [--cxx <bin>] [--example <name> | --examples]`
  Generate the build graph when needed and build default targets or examples.
- `jekt run [common build options] [--bin <name> | --example <name>] [-- <args>...]`
  Build and execute a binary or example target.
- `jekt test [common build options]`
  Build and run all test targets under `tests/` and explicit `[[test]]` entries.
- `jekt generate [common build options]`
  Generate `build.ninja` and `compile_commands.json` without building.
- `jekt install [common build options] [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`
  Build with `release` default and install binaries, libraries, headers, and `.pc` files. Default prefix is `$HOME/.jekt`; `--destdir`/`DESTDIR` stages under a destdir; `--bin` installs only one binary; `--dry-run` prints `[dry-run]` plans.
- `jekt clean [--release | --profile <NAME>] [--dry-run]`
  Remove `target/` or one validated profile directory plus a matching root `compile_commands.json` symlink.
- `jekt uninstall [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`
  Plan-based removal of installed binaries, libraries, headers, and `.pc` files from the resolved prefix/destdir; no Ninja or build generation is invoked.
- `jekt pkg-list [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`
  Read-only listing of packages known to `pkgconf`; works outside a `Jekt.toml` project.
- `jekt pkg-search <QUERY> [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`
  Case-insensitive substring search over package names and descriptions (empty/whitespace query errors; no matches exits 0 with a stderr notice).
- `jekt pkg-info <NAME> [--pkgconf <BIN>] [--with-path <DIR>]... [--static]`
  Show version, description, path, cflags, libs, requires, and private requires for a package.
- `jekt pkg-add [<NAME>[@<REQ>]] [--path <DIR>] [--dev | --private] [--optional] [--pkgconf <BIN>] [--with-path <DIR>]... [--no-verify] [--dry-run]`
  Add/update a dependency in `Jekt.toml` while preserving comments and formatting; `--path` adds a `.pc`-exporting local Jekt project under `[workspace-dependencies]`.
- `jekt pkg-remove <NAME>... [--dev | --private | --workspace] [--dry-run]` (alias: `pkg-rm`)
  Remove dependencies from the selected table (or all dep tables), pruning empty table headers; unknown names fail atomically.

For libraries installed under the default `$HOME/.jekt` prefix, downstream tools typically need:

```bash
export PKG_CONFIG_PATH="$HOME/.jekt/lib/pkgconfig"
export LD_LIBRARY_PATH="$HOME/.jekt/lib"  # shared libraries
```

### Templates

`bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, `mixed`.

## Tests

```bash
cargo test
```

The repository contains 32 unit tests and 51 integration tests (`8` in `tests/clean.rs`, `4` in `tests/export_pc.rs`, `8` in `tests/install.rs`, `6` in `tests/items_7_9.rs`, `6` in `tests/pkg_edit.rs`, `5` in `tests/pkg_query.rs`, `7` in `tests/section5_items.rs`, `7` in `tests/uninstall.rs`).

- Integration tests create isolated temporary directories and clean them with `Drop` guards.
- Checks that depend on external tools (`gcc`/`g++`, `ninja`, `readelf`, `pkgconf`, Qt tools) print an explicit `SKIP` reason instead of passing silently.
- The live Qt5 build/run test probes `pkgconf Qt5Core Qt5Widgets`, Qt5 `moc`/`uic`/`rcc`, `g++`, and `ninja`; it runs when those prerequisites are available and skips cleanly otherwise.

## Documentation

- [Manifest reference](spec/manifest.md) — complete `Jekt.toml` schema, defaults, dependencies, features, and profiles.
- [Build pipeline](spec/build-pipeline.md) — source discovery, excludes, compilation/linking, flag quoting, LTO/`ar`, `pkgconf`, Qt MOC/UIC/RCC, fingerprinting, regeneration, and `compile_commands.json`.
- [AGENTS.md](AGENTS.md) — repository layout, coding conventions, and agent verification commands.
