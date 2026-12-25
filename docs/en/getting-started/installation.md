# Installation

## Prerequisites

The following environment is required to build and use Jekt.

- Rust toolchain (`cargo` and `rustc`, with Edition 2024 support)
- `ninja`
- C/C++ compiler (`gcc`/`g++` or `clang`/`clang++`)
- `ar` (`gcc-ar` / `llvm-ar` are selected automatically when LTO is enabled)
- `pkgconf` (or pass `--pkgconf pkg-config` to use `pkg-config`)

Qt Widgets projects also require:

- Qt5 or Qt6 `moc`, `uic`, and `rcc`
- Matching `.pc` files such as `Qt5Core` / `Qt5Widgets` or `Qt6Core` / `Qt6Widgets`

Qt Quick / QML is not supported.

## Build from Source

```bash
cargo build --release
./target/release/jekt --help
```

## Install into Cargo's bin Directory

```bash
cargo install --path .
```

`jekt` runs as a single binary, and per-project configuration lives in `Jekt.toml`. Build artifacts are written under `target/<profile>/` inside the project.

> **Tip:** Jekt itself does not include a custom compiler or package manager. It uses the `pkgconf`, Ninja, and system compilers available in your environment.
