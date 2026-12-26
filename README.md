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

- Rust 1.85+ and Cargo (Edition 2024; MSRV not yet verified)
- `ninja`
- `pkgconf` (or pass `--pkgconf pkg-config`)
- `gcc`/`g++` or `clang`/`clang++`
- `ar` (`gcc-ar` / `llvm-ar` are preferred automatically when LTO is enabled)
- For Qt Widgets projects: Qt 5 or Qt 6 `moc`, `uic`, and `rcc` plus the matching `pkgconf` `.pc` files (`Qt5Core`/`Qt5Widgets` or `Qt6Core`/`Qt6Widgets`)

## Platform / Support Status

- Live integration tests verify Linux with GCC/Clang toolchains and Qt Widgets on Qt 5 and Qt 6 (`tests/qt6_widgets.rs` passed locally against Qt 6.12.1, and on Debian stable Qt 6.8.2).
- A dedicated Ubuntu Qt 6 Widgets CI job is configured in `.github/workflows/ci.yml` (pending its first live CI run).
- Qt Quick / QML is not supported (no `.qml` discovery, `QML_ELEMENT` detection, `qmltyperegistrar`, or `qmlcachegen`).
- Windows / MSVC and MSYS2 UCRT64 are not yet supported or verified.

## Build and Install

```bash
git clone https://github.com/enji/jekt.git
cd jekt
cargo build --release --locked
./target/release/jekt --help

# Optional: install into Cargo's bin directory
cargo install --path . --locked
```

`crates.io`, AUR, and prebuilt GitHub Releases binaries are not yet published.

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
jekt new mylib -t lib
jekt new mylib -t header-only
jekt new myapp -t qt6-app
jekt new myapp -t qt5-app
jekt init --name mylib -t lib
jekt build --release
jekt build --features foo,bar --no-default-features
jekt build --locked
jekt generate --update-lock
jekt build --example basic
jekt build --bin tool
jekt run --bin tool -- --flag value
jekt test --test basic_test
jekt test -- --flag value

# Install (release default, prefix defaults to $HOME/.jekt)
jekt install
jekt install --prefix /usr/local
jekt install --locked --prefix /usr/local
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

### Qt Widgets and MOC

- Jekt targets Qt Widgets projects (Qt 5 and Qt 6) using `moc`, `uic`, and `rcc`. Qt Quick / QML is not supported: `.qml` files are not discovered, `QML_ELEMENT` is not detected, and `qmltyperegistrar` / `qmlcachegen` are not invoked.
- Source-local inline `#include "<stem>.moc"` is supported in C++ sources under `src/` (including `src/bin/*` and `src/main.*`), `examples/` (`examples/<name>.<ext>` and `examples/<name>/main.<ext>`), and `tests/` (recursive). Explicit `[[bin]]` sources outside `src/` and non-`main` nested files under `examples/<name>/` are not scanned.
- Shared `src/` implementation files can use `#include "<optional_dir>/moc_<stem>.cpp"` to inline a project header's generated MOC. Standalone `moc_<flat_id>.cc` generation is suppressed for inlined headers; ambiguity, duplicate includes, and use from binaries, `examples/`, or `tests/` are errors. Generated header MOC files include the header itself, so headers should use `#pragma once` or include guards.
- `src/qt.rs` uses lexer-based comment/string/raw-string handling and exact macro detection for `Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE`, and `Q_NAMESPACE_EXPORT`. Inline MOC compile dependencies are implicit (`|`) before order-only UI dependencies (`||`), with per-source `-I<moc_dir>` overrides; `compile_commands.json` excludes generated `.moc` and inlined `moc_*.cpp` files as standalone translation units.
- Current `qt_moc` limitations: no `-std`, no MOC depfiles, no per-header `-I`, and `dev-dependencies` include flags are not passed to `qt_moc`.

### `Jekt.lock`

`jekt generate`, `build`, `test`, `run`, and `install` maintain a Stage 1 `Jekt.lock` for reproducible dependency resolution. By default a missing lockfile is created; if dependencies drift, Jekt prints a warning diff to stderr and leaves the existing lockfile untouched. Use `--locked` in CI to fail before `build.ninja` or Ninja when the lockfile is missing or stale, or `--update-lock` to refresh it (identical files are not rewritten). `install --dry-run` never writes `Jekt.lock`.

```toml
# This file is automatically generated by Jekt.
# Do not edit manually.
version = 1

[[package]]
name = "zlib"
source = "pkgconf"
version = "1.3.1"
requires = []

[[package]]
name = "mylib"
source = "workspace"
version = "0.4.2"
path = "../mylib"
requires = ["zlib"]
```

Stage 1 records `name`, `source` (`pkgconf` or `workspace`), raw `version`, workspace-only relative `path`, and sorted operator-stripped direct `requires` (no `pc_path`, hashes, `cflags`/`libs`, or `Requires.private`; manual `pkgconf = false` dependencies are excluded). `[dev-dependencies]` are included in `Jekt.lock` unconditionally across `generate`, `build`, `run`, `test`, and `install`. Unqueryable `pkgconf` dependencies cause `--locked` and `--update-lock` to fail without modifying `Jekt.lock`; default mode warns and skips creating an incomplete lockfile (with an existing lockfile it warns and shows drift without overwriting). `pkg-add` / `pkg-remove` (`pkg-rm`) update an existing `Jekt.lock`; `--dry-run` and `--no-verify` leave it untouched. `clean`, `uninstall`, `install --dry-run`, `pkg-list`, `pkg-search`, and `pkg-info` do not touch `Jekt.lock`.

### Commands

- `jekt new <name> [-t|--template <tpl>] [--std <std>] [--c-std <std>]`
  Create a new project directory and scaffold files. Templates: `bin` (default), `lib`, `header-only`, `qt6-app`, `qt6-lib`, `qt5-app`, `qt5-lib`, `c-bin`, `c-lib`, `mixed`.
- `jekt init [--name <name>] [--force] [scaffold options]`
  Initialize a project in the current directory.
- `jekt build [--release] [--profile <name>] [--features a,b] [--no-default-features] [--force] [--pkgconf <bin>] [--cc <bin>] [--cxx <bin>] [--locked | --update-lock] [--bin <name>] [--example <name> | --examples]`
  Generate the build graph when needed and build default targets, one binary, or examples.
- `jekt run [common build options] [--locked | --update-lock] [--bin <name> | --example <name>] [-- <args>...]`
  Build and execute a binary or example target.
- `jekt test [common build options] [--locked | --update-lock] [--test <name>] [-- <args>...]`
  Build and run all test targets under `tests/` and explicit `[[test]]` entries, optionally filtered to one test and forwarding trailing arguments.
- `jekt generate [common build options] [--locked | --update-lock]`
  Generate `build.ninja` and `compile_commands.json` without building.
- `jekt install [common build options] [--locked | --update-lock] [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`
  Build with `release` default and install binaries, libraries, headers, and `.pc` files. Default prefix is `$HOME/.jekt`; `--destdir`/`DESTDIR` stages under a destdir; `--bin` installs only one binary; `--dry-run` prints `[dry-run]` plans without writing `Jekt.lock`.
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

`bin`, `lib`, `header-only`, `qt6-app`, `qt6-lib`, `qt5-app`, `qt5-lib`, `c-bin`, `c-lib`, `mixed`.

## Tests

```bash
cargo test --locked
```

The repository contains 63 unit tests and 85 integration tests (`8` in `tests/clean.rs`, `5` in `tests/cli_symmetry.rs`, `4` in `tests/export_pc.rs`, `8` in `tests/install.rs`, `6` in `tests/items_7_9.rs`, `10` in `tests/lockfile.rs`, `6` in `tests/pkg_edit.rs`, `5` in `tests/pkg_query.rs`, `1` in `tests/qt6_widgets.rs`, `12` in `tests/qt_inline_moc.rs`, `6` in `tests/scaffold_templates.rs`, `7` in `tests/section5_items.rs`, `7` in `tests/uninstall.rs`).

- Integration tests create isolated temporary directories and clean them with `Drop` guards.
- Checks that depend on external tools (`gcc`/`g++`, `ninja`, `readelf`, `pkgconf`, Qt tools) print an explicit `SKIP` reason instead of passing silently.
- The live Qt 5 tests probe Qt 5 `pkgconf` packages, Qt 5 `moc`/`uic`/`rcc`, `g++`, and `ninja`; they cover inline `.moc` in examples/tests and header-MOC inlining, running when prerequisites are available and skipping cleanly otherwise.
- `tests/qt6_widgets.rs` probes Qt 6 `pkgconf` packages (`Qt6Core`/`Qt6Widgets`) and Qt 6 `moc`/`uic`/`rcc`, then builds and runs a minimal Qt 6 Widgets application offscreen.

## Documentation

- [User documentation (English)](docs/SUMMARY.md) — English is the single canonical documentation source: [Overview](docs/01-overview.md), [Installation](docs/02-installation.md), [Usage](docs/03-usage/01-new-init.md), [Project Layout and Outputs](docs/04-project-layout.md), [Manifest Reference](docs/05-manifest.md), [Qt Widgets Integration](docs/06-qt-widgets.md), [Troubleshooting](docs/07-troubleshooting.md), and [Limitations and Roadmap](docs/08-limitations-and-roadmap.md).
- [CHANGELOG.md](CHANGELOG.md) — notable changes and release notes.
- [SECURITY.md](SECURITY.md) — vulnerability reporting and security scope.
- [Manifest reference](spec/manifest.md) — complete `Jekt.toml` schema, defaults, dependencies, features, and profiles.
- [Build pipeline](spec/build-pipeline.md) — source discovery, excludes, compilation/linking, flag quoting, LTO/`ar`, `pkgconf`, Qt Widgets MOC/UIC/RCC, fingerprinting, regeneration, and `compile_commands.json`.
- [AGENTS.md](AGENTS.md) — repository layout, coding conventions, and agent verification commands.

## License

Jekt is dual-licensed under either the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)) or the MIT License ([LICENSE-MIT](LICENSE-MIT)), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
