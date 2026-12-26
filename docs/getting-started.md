# Getting Started

## Prerequisites

- Rust 1.85+ (Edition 2024; MSRV not yet verified)
- `ninja`
- C/C++ compiler (`gcc`/`g++` or `clang`/`clang++`)
- `ar` (`gcc-ar` / `llvm-ar` are selected automatically when LTO is enabled)
- `pkgconf` (or pass `--pkgconf pkg-config` to use `pkg-config`)

Qt Widgets projects also require:

- Qt 5 or Qt 6 `moc`, `uic`, and `rcc`
- Matching `.pc` files such as `Qt5Core` / `Qt5Widgets` or `Qt6Core` / `Qt6Widgets`

Qt Quick / QML is not supported. Qt Quick / QML packages are not required.

## System Packages

Arch Linux:

```bash
sudo pacman -S --needed base-devel ninja pkgconf qt5-base qt6-base
# optional: clang llvm
```

Debian / Ubuntu:

```bash
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
  build-essential \
  binutils \
  clang \
  llvm \
  ninja-build \
  pkgconf \
  qtbase5-dev \
  qtbase5-dev-tools \
  qt6-base-dev \
  qt6-base-dev-tools
# optional: qt5-qmake (when using QT_SELECT=qt5)
```

Packages align with `.github/workflows/ci.yml`: the Qt 5 job installs `qtbase5-dev`, `qtbase5-dev-tools`, and `qt5-qmake`; the Qt 6 Widgets job installs `qt6-base-dev` and `qt6-base-dev-tools`.

## Build and Install

```bash
git clone https://github.com/enji/jekt.git
cd jekt
cargo build --release --locked
./target/release/jekt --help

# Optional: install into Cargo's bin directory
cargo install --path . --locked
```

`crates.io`, AUR, and prebuilt GitHub Releases binaries are not yet published. `jekt` runs as a single binary, and per-project configuration lives in `Jekt.toml`. Build artifacts are written under `target/<profile>/` inside the project.

> **Tip:** Jekt itself does not include a custom compiler or package manager. It uses the `pkgconf`, Ninja, and system compilers available in your environment.

## Quick Start

```bash
jekt new myapp
cd myapp
jekt build
jekt run
jekt test
```

- `jekt new` creates a directory and generates `Jekt.toml` and source files based on the selected template. Use `jekt init` to start in an existing directory.
- `jekt build` builds libraries and binaries (by default, `examples/` and `tests/` are excluded).
- `jekt run` builds and runs a binary or an `--example` target.
- `jekt test` builds and runs all tests under `tests/` plus explicit `[[test]]` entries.

```bash
jekt init --name mylib --lib
jekt build --release
jekt build --example basic
jekt run --bin tool -- --flag value
jekt generate
jekt pkg-add fmt
jekt pkg-remove fmt
```

The main templates are `bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, and `mixed`. Select one with `--template` / `-t`. `jekt generate` updates `target/dev/build.ninja`, `target/dev/compile_commands.json`, and the project-root `compile_commands.json` symlink. The root `compile_commands.json` is a relative symlink to `target/<profile>/compile_commands.json` for the active profile.

`pkg-add` and `pkg-remove` edit `Jekt.toml` while preserving comments and formatting. They operate on dependencies whose contract is `.pc` / `pkgconf`. See [Dependencies](guide/dependencies.md) for lockfiles, workspace dependencies, and `.pc` export.
