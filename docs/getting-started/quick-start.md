# Quick Start

## Create a Project

```bash
jekt new myapp
cd myapp
```

`jekt new` creates a directory and generates `Jekt.toml` and source files based on the selected template. Use `jekt init` to start in an existing directory.

```bash
jekt init --name mylib --lib
```

The main templates are `bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, and `mixed`. Select one with `--template` / `-t`.

## Build, Run, and Test

```bash
jekt build
jekt run
jekt test
```

- `jekt build` builds libraries and binaries (by default, `examples/` and `tests/` are excluded).
- `jekt run` builds and runs a binary or an `--example` target.
- `jekt test` builds and runs all tests under `tests/` plus explicit `[[test]]` entries.

```bash
jekt build --release
jekt build --example basic
jekt run --bin tool -- --flag value
jekt run --example basic
```

## Generate Only the Build Graph

```bash
jekt generate
```

This updates `target/dev/build.ninja`, `target/dev/compile_commands.json`, and the project-root `compile_commands.json` symlink.

## Editor Integration

Pass the generated `compile_commands.json` to a C/C++ language server such as clangd. The root `compile_commands.json` is a relative symlink to `target/<profile>/compile_commands.json` for the active profile.

```bash
jekt generate
# Use the root compile_commands.json
```

## Add Dependencies

```bash
jekt pkg-add fmt
jekt pkg-add 'zlib@>= 1.2'
jekt pkg-add fmt --dev
jekt pkg-remove fmt
```

`pkg-add` and `pkg-remove` edit `Jekt.toml` while preserving comments and formatting. They operate on dependencies whose contract is `.pc` / `pkgconf`.
