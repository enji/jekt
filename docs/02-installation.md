# Installation

Requires Rust 1.85+ (Edition 2024).

## Build from Source

```sh
git clone https://github.com/enji/jekt.git
cd jekt
cargo build --release --locked
```

The compiled binary is written to `target/release/jekt`.

## Optional: Install with Cargo

To install `jekt` onto your `PATH` (Cargo's bin directory):

```sh
cargo install --path . --locked
```

