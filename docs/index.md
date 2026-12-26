# Jekt Overview

Jekt is a Cargo-like build-system frontend for C and C++ projects. It reads `Jekt.toml`, discovers sources by convention, resolves dependencies with `pkgconf`, and generates `build.ninja` and `compile_commands.json` for Ninja. Compilation and linking are delegated to the system compilers (such as GCC and Clang).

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
- Supporting Qt Quick / QML (no `.qml` discovery, `QML_ELEMENT`, `qmltyperegistrar`, or `qmlcachegen`)

## Basic Workflow

```bash
jekt new myapp
cd myapp
jekt build
jekt run
jekt test
```

`jekt generate` generates only `build.ninja` and `compile_commands.json` without building. Editor integrations such as clangd can consume `compile_commands.json`.

## How to Read This Documentation

- If you are new to Jekt, start with [Installation](getting-started/installation.md) and [Quick Start](getting-started/quick-start.md).
- For project layout, dependencies, lockfiles, and Qt Widgets integration, see the Guide pages.
- Every subcommand and flag is documented in the [CLI Reference](reference/cli.md), and every `Jekt.toml` field is documented in the [Jekt.toml Reference](reference/manifest.md).
