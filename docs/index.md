# Jekt Overview

Jekt is a Cargo-like build-system frontend for C and C++ projects. It reads `Jekt.toml`, discovers sources by convention, resolves dependencies with `pkgconf`, and generates `build.ninja` and `compile_commands.json` for Ninja. Compilation and linking are delegated to the system compilers (such as GCC and Clang).

## Scope

- **Platform:** Linux-first (POSIX paths, UTF-8, FHS, GCC/Clang flags, `.a` / `.so`). Windows / MSVC and MSYS2 UCRT64 are not yet supported or verified.
- **Qt:** Qt Widgets on Qt 5 and Qt 6 using `moc`, `uic`, and `rcc`. Qt Quick / QML is not supported: there is no `.qml` discovery, `QML_ELEMENT` detection, `qmltyperegistrar`, or `qmlcachegen`.

## What Jekt Handles

- Loading and validating `Jekt.toml`
- Discovering sources under `src/`, `include/`, `examples/`, `tests/`, `ui/`, and `resources/`
- Resolving `.pc` dependencies with `pkgconf` and collecting static/shared link flags
- Generating Qt Widgets code-generation rules from `.ui`, `.qrc`, Qt headers, and inline `.moc` files
- Generating `target/<profile>/build.ninja` and `compile_commands.json`
- Deciding when to regenerate based on fingerprints
- Managing `install` / `uninstall`, `clean`, and `Jekt.lock`

## What Jekt Does Not Handle

- Providing its own build execution engine in place of Ninja
- Providing its own package manager in place of `pkgconf`
- Replacing the system compiler or linker
- Reimplementing Qt's `moc`, `uic`, or `rcc`
- Supporting Qt Quick / QML

## Verification Snapshot

| Environment | Result |
|---|---|
| Arch Linux (x86_64) | 54 unit + 74 integration tests passing; Qt 5.15.19 and Qt 6.12.1 via `/usr/lib/qt6`; `cargo fmt --check` (zero warnings), `cargo clippy --all-targets --locked -- -D warnings`, and end-to-end dogfooding on an existing C++23 header-only library |
| Debian stable (`debian:stable-slim`, rootless Podman, read-only + offline) | Qt 5.15.15: the 127-test suite was verified before Qt 6 packages were added. Qt 6.8.2: `tests/qt6_widgets.rs` passes offscreen via `/usr/lib/qt6/libexec`. A full 128-test Debian rerun after adding Qt 6 packages is not yet recorded. |
| Ubuntu 26.04.1 (GitHub Actions) | Qt 5 job verified passing (`pkgconf 2.5.1-4`). The `qt6-widgets` CI job is configured and awaiting confirmation of its first live run. |
| Windows / MSVC, MSYS2 UCRT64 | Not supported or verified |

## Basic Workflow

```bash
jekt new myapp
cd myapp
jekt build
jekt run
jekt test
```

`jekt generate` generates only `build.ninja` and `compile_commands.json` without building. Editor integrations such as clangd can consume `compile_commands.json`.

## Documentation

- [Getting Started](getting-started.md)
- [Projects and Builds](guide/projects-and-builds.md)
- [Dependencies](guide/dependencies.md)
- [Qt Widgets](guide/qt-widgets.md)
- [Install and Packaging](guide/install-and-packaging.md)
- [Jekt.toml Reference](reference/manifest.md)
- [CLI Reference](reference/cli.md)
- [Troubleshooting and Limitations](reference/troubleshooting-and-limitations.md)
- [README](../README.md), [CHANGELOG](../CHANGELOG.md), and [SECURITY](../SECURITY.md)
- [Manifest specification](../spec/manifest.md) and [build pipeline specification](../spec/build-pipeline.md)
