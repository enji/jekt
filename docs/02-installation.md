# Installation

Requires Rust 1.85+ (Edition 2024).

## Build from Source

```sh
git clone https://github.com/enji/jekt.git
cd jekt
cargo build --release --locked
```

The compiled binary is written to `target/release/jekt`.

## Windows (MSYS2 UCRT64)

Windows support in `v0.2.0` targets **MSYS2 UCRT64 only** (no MSVC, no `vcpkg`). Inside an MSYS2 UCRT64 shell, install the toolchain and Qt 6 Widgets with `pacman`:

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-ninja \
  mingw-w64-ucrt-x86_64-pkgconf mingw-w64-ucrt-x86_64-qt6-base
```

Then build as above with the `stable-x86_64-pc-windows-gnu` Rust toolchain. The `windows-msys2-ucrt64` GitHub Actions job verifies GCC, `pkgconf`, Ninja, and Qt 6 Widgets (offscreen) on UCRT64. Qt 5 is not covered on Windows CI in `v0.2.0`; see [Limitations and Roadmap](08-limitations-and-roadmap.md) for Windows caveats.

## Optional: Install with Cargo

To install `jekt` onto your `PATH` (Cargo's bin directory):

```sh
cargo install --path . --locked
```

