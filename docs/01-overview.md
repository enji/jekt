# Jekt

Jekt is a Cargo-style meta-build system for C and C++. Compared to general-purpose build systems, it intentionally constrains project layout and build workflows to keep day-to-day usage simple.

## Features

- **GCC and Clang support**, including LTO with appropriate archiver selection (`gcc-ar` / `llvm-ar`)
- **Ninja build generation**, emitting `build.ninja` and `compile_commands.json` from `Jekt.toml`
- **Dependency discovery and resolution via `pkgconf`**, with `Jekt.lock` locking, workspace path dependencies, and `.pc` export
- **Qt Widgets support (Qt 5 and Qt 6)** with automatic `moc` (including inline `moc`), `uic` (`.ui`), and `rcc` (`.qrc`) rules
- **Staged packaging workflow** via `install` and `uninstall` (`--prefix`, `--destdir`, `--dry-run`)

## Minimal Usage

If Jekt is not installed yet, see [Installation](02-installation.md) first.

```sh
jekt new sample1
cd sample1
jekt run
```

Expected output:

```text
Hello from sample1!
```

## Current Scope (`v0.2.0`)

- **Supported platforms:** Linux and Windows (MSYS2 UCRT64 only; Windows / MSVC is not supported). Windows support is verified via the `windows-msys2-ucrt64` GitHub Actions job (GCC, `pkgconf`, Ninja, Qt 6 Widgets offscreen).
- **Qt scope:** Qt Widgets only — Qt Quick / QML is not supported.

