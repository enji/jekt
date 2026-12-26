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

## Verification Status (`v0.1.0`)

- **Arch Linux:** Full 148-test suite (63 unit + 85 integration) passing with Qt 5.15.19 and Qt 6.12.1; end-to-end dogfooding passed on a header-only C++23 project (`sprite-engine`).
- **Debian stable (`debian:stable-slim`, rootless Podman, `:ro` + `--network none`):** Qt 5.15.15 and Qt 6.8.2 side by side (`pkgconf 1.8.1`, `rustc 1.101.0`, `/usr/lib/qt6/libexec`); full 148-test suite and `cargo clippy --all-targets --locked -- -D warnings` passing on `6a95628` (including `tests/qt6_widgets.rs` and `tests/qt_inline_moc.rs` offscreen with no `SKIP`).
- **GitHub Actions CI:** Ubuntu Qt 5 CI passes (`pkgconf 2.5.1-4`); a dedicated Ubuntu `qt6-widgets` CI job is configured in `.github/workflows/ci.yml` (pending its first live CI run).

## Documentation

Full manual index: [`docs/SUMMARY.md`](docs/SUMMARY.md)

- [Overview](docs/01-overview.md)
- [Installation](docs/02-installation.md)
- [Project Layout & Outputs](docs/04-project-layout.md)
- [Manifest Reference (`Jekt.toml`)](docs/05-manifest.md)
- [Qt Widgets Integration](docs/06-qt-widgets.md)
- [Troubleshooting](docs/07-troubleshooting.md)
- [Limitations & Roadmap](docs/08-limitations-and-roadmap.md)

See also [`CHANGELOG.md`](CHANGELOG.md) and [`SECURITY.md`](SECURITY.md).

## Current Limitations

- **Platforms:** Linux is the primary platform. Windows MSYS2 UCRT64 support is implemented in `v0.2.0` and awaiting its first live CI run; Windows / MSVC is not supported.
- **Qt Widgets only:** Qt Quick / QML is not supported.
- **`pkgconf` 1-character module names:** Some versions of `pkgconf` fail silently on 1-character `.pc` basenames; use names of 2 or more characters.

## License

Licensed under either of:

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT License ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

