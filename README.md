# jekt

A lightweight, convention-based C/C++ build generator modeled after Cargo. `jekt` reads a `Jekt.toml` manifest, resolves dependencies with `pkgconf`, and generates Ninja build files, `compile_commands.json`, `.pc` metadata, and deterministic `Jekt.lock` lockfiles.

## Features

- **Cargo-like workflow:** Convention layout (`src/`, `include/`, `examples/`, `tests/`), `Jekt.toml`, `Jekt.lock`, and per-profile outputs under `target/<profile>/`.
- **Templates:** `bin`, `lib`, `header-only`, `c-bin`, `c-lib`, `mixed`, `qt6-app`, `qt6-lib`, `qt5-app`, and `qt5-lib` (selected via `-t, --template`).
- **Build & packaging:** Ninja generation, `compile_commands.json` symlink, Cargo-style `[profile.<name>]` inheritance, GCC/Clang LTO and archiver selection, `rpath`, workspace path dependencies, `.pc` export, and `install` / `uninstall`.
- **Qt Widgets (Qt 5 / Qt 6):** `moc` (header, inline `<stem>.moc`, and Pimpl header-MOC inlining), `uic`, and `rcc` rules. Qt Quick / QML is not supported.

## Quick Start

Requires **Rust 1.85+ (Edition 2024)** to build from source (see [Installation](docs/02-installation.md) for details).

```sh
git clone [https://github.com/enji/jekt.git](https://github.com/enji/jekt.git)
cd jekt
cargo build --release --locked
cargo install --path . --locked   # optional
```

Create and run a project:

```sh
jekt new sample1
cd sample1
jekt run
```

This prints `Hello from sample1!`.

## Commands

| Commands | Reference |
| --- | --- |
| `new`, `init` | [New / Init](docs/03-usage/01-new-init.md) |
| `generate`, `build` (`--bin`, `--example`, `--examples`), `run` | [Generate / Build / Run](docs/03-usage/02-generate-build-run.md) |
| `test` (`--test`, `-- <ARGS>`), `clean` | [Test / Clean](docs/03-usage/03-test-clean.md) |
| `pkg-list`, `pkg-search`, `pkg-info` | [Package Inspection](docs/03-usage/04-pkg-list-search-info.md) |
| `pkg-add`, `pkg-remove` | [Package Editing](docs/03-usage/05-pkg-add-remove.md) |
| `install` (`--locked`, `--update-lock`), `uninstall` | [Install / Uninstall](docs/03-usage/06-install-uninstall.md) |

## Verification Status (`v0.2.0`)

- **Arch Linux:** 184 passed / 0 failed / 0 ignored (90 unit + 94 integration, no `SKIP`) on `3bc4528` with Qt 5.15.19 and Qt 6.12.1; end-to-end dogfooding passed on a header-only C++23 project (`sprite-engine`).
- **Debian stable (`debian:stable-slim`, rootless Podman, `:ro` + `--network none`):** Qt 5.15.15 and Qt 6.8.2 side by side (`pkgconf 1.8.1`, `rustc 1.101.0`, `/usr/lib/qt6/libexec`); full test suite and `cargo clippy --all-targets --locked -- -D warnings` passing on `3bc4528`.
- **GitHub Actions CI:** Ubuntu Qt 5, Ubuntu Qt 6 Widgets, and Windows MSYS2 UCRT64 jobs pass on `3bc4528`. The Windows job uses GCC 16.2.0, Rust 1.101.0 (`x86_64-pc-windows-gnu`), `ninja 1.13.2`, `pkgconf 3.0.11`, and Qt 6.12.1 (`Qt6Core`, `Qt6Widgets`, `Qt6Test`), including `tests/qt6_widgets.rs` offscreen with no `SKIP`.

## Documentation

[Documentation](https://enji.github.io/jekt/) | [Changelog](CHANGELOG.md)

- User guide & reference: https://enji.github.io/jekt/
- Source docs (`mdBook`): [`docs/`](docs/)

## Current Limitations

- **Platforms:** Linux is the primary platform; Windows (MSYS2 UCRT64 only) is supported in `v0.2.0` and verified via CI (Windows / MSVC is not supported). See [Limitations & Roadmap](docs/08-limitations-and-roadmap.md) for known Windows caveats (no shared library / DLL bundling, copied `compile_commands.json`, stale static-archive members on incremental object removal).
- **Qt Widgets only:** Qt Quick / QML is not supported.
- **`pkgconf` 1-character module names:** Some versions of `pkgconf` fail silently on 1-character `.pc` basenames; use names of 2 or more characters.

## License

Licensed under either of:

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT License ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

