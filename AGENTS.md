
# AGENTS.md — Jekt

Guidelines for AI coding agents working on **Jekt**, a Cargo-like C++ and C build system frontend written in Rust.

## 1. Project Identity & Scope

- **Project name:** `Jekt` | **Binary:** `jekt` | **Manifest:** `Jekt.toml`
- **Target platform:** Linux-first (POSIX paths, UTF-8, FHS, GCC/Clang flags, `.a`/`.so`). Windows/MSVC support is optional and must stay out of core abstractions (treat as a future adapter layer if ever requested).
- **Architecture:** Meta-build frontend implementing Cargo-style convention-over-configuration on top of **`pkgconf`** (dependency resolution and `.pc` export) and **Ninja** (`build.ninja` generation, header dependency tracking via `-MMD -MF`/`deps = gcc`, parallel builds, and `compile_commands.json`).
- **Core invariant:** Never replace Ninja or `pkgconf` with a custom build executor or custom package manager unless explicitly instructed.

## 2. Repository Layout & Toolchain

```text
Cargo.toml      # package "jekt" v0.2.0, edition = "2024", [[bin]] name = "jekt"
src/main.rs     # Single-file implementation (CLI, scaffold, scanner, pkgconf, Ninja emitter)
```

- **Crates:** `clap` (4.5, `derive`), `serde` (1.0, `derive`), `toml` (0.8), `walkdir` (2.5).
- **Runtime prerequisites:** `ninja`, `pkgconf` (or `pkg-config`), `gcc`/`g++` (or `clang`/`clang++`), `ar`, and Qt5/Qt6 `moc`/`uic`/`rcc` (for Qt projects).

## 3. Coding Conventions

- **Language:** Write all code, comments, CLI help, errors, logs, generated files, and docs in **English**.
- **Rust Edition 2024 rules:**
  - Do **not** use `gen` as an identifier (reserved keyword in Edition 2024).
  - Avoid `ref` / `ref mut` inside patterns; use match ergonomics (`if let Some(project) = &generated` or `.as_ref()`).
  - Follow standard naming: `snake_case` functions/variables, `PascalCase` types, `UPPER_SNAKE_CASE` constants.
  - Current error type across `src/main.rs` is `Result<T, String>`; match this style in small edits rather than introducing `anyhow` unrequested.
- **Scaffolded C/C++ style:** C++ defaults to `c++23` with `.cc` / `.hh` extensions; C defaults to `c17` with `.c` / `.h` extensions and `extern "C"` guards.
- **Keep diffs minimal and focused.** Do not split `src/main.rs` into multiple modules or add new crate dependencies unless the task calls for it.

## 4. Implemented Architecture & Key Mechanics

### CLI Subcommands (`clap` derive)
- `jekt new <name> [--template|-t <tpl>] [--lib] [--header-only] [--qt] [--c] [--std c++23] [--c-std c17]`
- `jekt init [--name <name>] [--force] [same scaffold options]`
- `jekt build [--release] [--profile <name>] [--features a,b] [--no-default-features] [--force] [--pkgconf <bin>] [--cc <bin>] [--cxx <bin>] [--example <name> | --examples]`
- `jekt run [common build opts] [--bin <name> | --example <name>] [-- <args>...]`
- `jekt test [common build opts]`
- `jekt generate [common build opts]`

Templates: `bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, `mixed`.

### Source Discovery & Extensions
- `C_EXTS`: `c` | `CPP_EXTS`: `cpp`, `cc`, `cxx`, `c++`, `C` | `HDR_EXTS`: `hpp`, `hh`, `hxx`, `h++`, `H`, `h`.
- `src/` (excluding `src/bin/`): shared project sources; `src/lib.*` (or `[lib]`) triggers library target; `src/main.*` (or `[[bin]]`) triggers default binary; `src/bin/*` auto-registers extra binaries.
- `examples/*.<src>` and `examples/<name>/main.<src>` (plus explicit `[[example]]`): built under `target/<profile>/examples/<name>`; excluded from default `jekt build`.
- `tests/**/*` (plus explicit `[[test]]`): one executable per test file under `target/<profile>/tests/<stem>`.
- Both `include/` and `src/` are automatically added via `-I` (so sibling headers work with `#include <foo.hh>` as well as `"foo.hh"`).
- Directories `target`, `.git`, `build`, and `[build].exclude` entries are ignored during scanning.

### C / C++ Hybrid Compilation & Linking
- `.c` compiles with `c_compile` (`$cc`, `$cflags`, `-std=<c-std>`).
- C++ files (and Qt generated `.cc` files) compile with `cxx_compile` (`$cxx`, `$cxxflags`, `-std=<std>`).
- Linking uses `link_c` (`$cc`) when a target has no C++ sources, no Qt, and no C++ workspace dependencies (avoids linking `libstdc++`), otherwise `link_cxx` (`$cxx`).

### `pkgconf` & Workspace Dependencies
- Local/workspace packages generate `target/<profile>/pkgconfig/<lib_base_name>.pc` and prepend their `pkgconfig/` directory to `PKG_CONFIG_PATH`.
- `[dependencies]` map to `Requires:`; `[private-dependencies]` map to `Requires.private:`.
- Cargo-style version strings (`^x.y`, `>=`, `<=`, `>`, `<`, `=`) are translated to `pkgconf` clauses.
- Executables, examples, and tests query `pkgconf --libs --static` for transitive static link resolution.
- Non-pkgconf dependencies use `pkgconf = false` with explicit `cflags` and `libs` (omitted from `.pc` `Requires`).

### Qt Integration (Qt5 / Qt6)
- Enabled via `[qt]` or auto-detected from `Qt5*`/`Qt6*` dependency names.
- Locates `moc`, `uic`, `rcc` via `pkgconf --variable=libexecdir|host_bins|bindir Qt<ver>Core`, falling back to `which <tool>-qt<ver>` / `which <tool>`.
- Scans `include/` and `src/` headers for `Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE` (skipping `//` comment lines), `src/` and `ui/` for `*.ui`, and `src/` and `resources/` for `*.qrc`.
- Adds generated UI directory to `-I` and order-only dependencies (`|| ui_*.h`) to compile edges.

### Regeneration & `compile_commands.json`
- Computes a fingerprint (`DefaultHasher`) over CLI build options, `Jekt.toml`, and discovered files (recursively across workspace deps) and stores it in `target/<profile>/.build_state`.
- Regenerates `build.ninja` when `--force` is passed, `build.ninja` is missing, or the fingerprint changes.
- Runs `ninja -f target/<profile>/build.ninja -t compdb c_compile cxx_compile`, writes `target/<profile>/compile_commands.json`, and updates a relative symlink at `<root>/compile_commands.json`.
- Empty default target sets (e.g., `header-only`) emit `build all: phony` and `default all` so `jekt build` exits cleanly without building examples/tests.

### `Jekt.toml` Schema Reference
- `[package]`: `name`, `version`, `std`, `c-std`, `description`, `license`, `authors`, `default-run`
- `[lib]`: `name`, `kind` (`"static"` | `"shared"` | `"header-only"`), `export-pc`
- `[[bin]]`: `name`, `path`, `cflags`, `cxxflags`, `ldflags`
- `[[example]]`, `[[test]]`: `name`, `path`
- `[build]`: `werror`, `pedantic`, `cflags`, `cxxflags`, `ldflags`, `defines` (table), `include-dirs`, `exclude`
- `[toolchain]`: `cc`, `cxx`, `ar`, `linker` (`-fuse-ld=<linker>` unless prefixed with `-`)
- `[qt]`: `enabled`, `version`, `modules`
- `[dependencies]`, `[private-dependencies]`, `[workspace-dependencies]`, `[dev-dependencies]`
- `[features]`: `default = [...]`, feature-to-feature / optional-dep activation (`-DFEATURE_<NAME>=1`)
- `[profile.<name>]`: `opt-level` (int or string like `"s"`/`"z"`), `debug`, `sanitizers`, `lto` (bool or string), `strip`, `rpath`, `defines`, `cflags`, `cxxflags`, `ldflags`

## 5. Known Issues & Pending Fixes

Check the current `src/main.rs` before editing, as the most recent fix may already be applied locally:

1. **GCC `-flto=thin` error (high priority):** `LtoSetting::as_flag` emits `-flto=thin` unconditionally, and scaffold templates default `[profile.release]` to `lto = "thin"`. ThinLTO is Clang-only and fails on GCC. Fix by detecting Clang (`<compiler> --version`), falling back to `-flto` on GCC (supporting `"auto"` -> `-flto=auto` on GCC), and changing template default to `lto = true`.
2. **Unescaped `$ORIGIN` in Ninja `ldflags`:** `prof.rpath` pushes `-Wl,-rpath,$ORIGIN` directly into `ldflags` without Ninja escaping (`$$ORIGIN`), causing Ninja to expand `$ORIGIN` as an empty variable.
3. **LTO with static archives:** Plain `ar` can fail or drop symbols with LTO bitcode objects; consider selecting `gcc-ar` / `llvm-ar` when LTO is enabled on a static library.
4. **`regenerate_ninja` drops CLI flags:** The generated rule invokes `$self_exe generate --profile <p> --force` without forwarding `--features`, `--no-default-features`, `--cc`, `--cxx`, or `--pkgconf`.
5. **Cache-hit fallback mismatches (`need_regen == false`):**
   - `run` fallback ignores `src/bin/*` convention binaries.
   - `build --example` / `run --example` fallback ignores explicit `[[example]]` entries in `Jekt.toml`.
   - `test` fallback uses `file_stem()` and ignores explicit `[[test]]` entries in `Jekt.toml`.
6. **Workspace cycle detection:** `compute_state_fingerprint` tracks `visited` directories, but `generate_project` does not guard against cyclic `workspace-dependencies`.
7. **Flag quoting & path matching:** `split_shell_flags` splits on whitespace only (breaks on quoted paths with spaces from `pkgconf`); `is_path_excluded` uses `starts_with`/`contains` substring matching rather than proper glob matching.
8. **Inline Qt `.moc` includes:** `#include "foo.moc"` inside `.cc`/`.cpp` files containing `Q_OBJECT` is not detected yet.
9. **External `which` call:** `resolve_qt_toolchain` shells out to `which` instead of searching `$PATH` in Rust.
10. **No automated test suite** in the `jekt` repository yet.

## 6. Verification Commands

Run these after modifying Jekt:

```bash
cargo check
cargo clippy --all-targets
cargo build
```

When changing code generation, scaffolding, or flags, smoke-test in a temporary directory (`/tmp/jekt-smoke-*`) and clean it up afterward:

```bash
./target/debug/jekt new /tmp/jekt-smoke-cpp && (cd /tmp/jekt-smoke-cpp && jekt run && jekt test && jekt build --release)
./target/debug/jekt new /tmp/jekt-smoke-ho --header-only && (cd /tmp/jekt-smoke-ho && jekt build && jekt run --example basic && jekt test)
./target/debug/jekt new /tmp/jekt-smoke-c --template c-bin && (cd /tmp/jekt-smoke-c && jekt run)
./target/debug/jekt new /tmp/jekt-smoke-mixed --template mixed && (cd /tmp/jekt-smoke-mixed && jekt run && jekt test)
```

Also verify `compile_commands.json` symlink resolution and inspect `target/<profile>/build.ninja` when modifying Ninja rules or flag emission.

## 7. Possible Next Milestones (Only When Requested)

- Fix items 1–6 in Section 5 and add integration tests covering each template.
- Add `jekt clean`, `jekt install`, `jekt add`, `jekt remove`, and `Jekt.lock`.
- Support inline `#include "foo.moc"` detection and optional C++20 modules (`dyndep`).
- Modularize `src/main.rs` into `cli`, `manifest`, `scaffold`, `scanner`, `pkgconf`, and `ninja` modules.
