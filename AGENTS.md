# AGENTS.md — Jekt

Guidelines for AI coding agents working on **Jekt**, a Cargo-like C++ and C build system frontend written in Rust.

## 1. Project Identity & Scope

- **Project:** `jekt` (`Cargo.toml` package `jekt` v0.1.0, Edition 2024) | binary `jekt` | manifest `Jekt.toml`.
- **Target platform:** Linux-first (POSIX paths, UTF-8, FHS, GCC/Clang flags, `.a`/`.so`). Windows/MSVC support is optional and stays outside core abstractions.
- **Architecture:** Cargo-style meta-build frontend on top of **`pkgconf`** (dependency resolution and `.pc` export) and **Ninja** (`build.ninja` generation, `-MMD -MF`/`deps = gcc` header tracking, parallel builds, `compile_commands.json`).
- **Core invariant:** Never replace Ninja or `pkgconf` with a custom build executor or package manager unless explicitly instructed.
- **Docs:** [README](README.md) | [Manifest reference](spec/manifest.md) | [Build pipeline](spec/build-pipeline.md).

## 2. Repository Layout & Toolchain

```text
Cargo.toml                  # package "jekt" v0.1.0, edition = "2024"
src/cli.rs                  # clap derive CLI types (incl. CleanArgs/UninstallArgs/pkg query/edit args, LockArgs) + ResolvedBuildConfig
src/clean.rs                # clean profile validation, compile_commands symlink check, target removal
src/install.rs              # install/uninstall planning (InstallPlan/plan_install_targets), staging, copy/remove, .pc
src/lockfile.rs             # Stage 1 Jekt.lock schema, deterministic TOML render/parse, diffing, sync + unit tests
src/manifest.rs             # Jekt.toml schema, manifest loading, deps, version translation, effective_export_pc + LibConfig default, resolve_active_dependency_maps
src/scaffold.rs             # new/init templates and sanitize_ident
src/scanner.rs              # extensions, glob excludes, scanning, moc_header_includes, targets, fingerprint
src/pkg_edit.rs             # comment-preserving pkg-add/pkg-remove TOML editing, spec/version/Qt helpers, unit tests
src/pkgconf.rs              # pkgconf resolution, shell tokenizer, PATH/tool lookup, build/install .pc writers, pkg-* queries, query_modversion
src/qt.rs                   # raw-string/lexer Qt detection, inline .moc and header-MOC planning + unit tests
src/ninja.rs                # Ninja generation, LTO/ar, config/defines/includes/dev_includes, format_compile_deps, downstream edges, compdb sync
src/ninja_qt.rs             # Qt UIC/MOC/RCC rule & edge emission, plan_header_moc_inlines invocation, flat_id, emit_qt_rules/emit_qt_edges, QtNinjaArtifacts
src/main.rs                 # mod declarations, main/run orchestration
tests/clean.rs              # 8 integration tests for jekt clean
tests/export_pc.rs          # 4 integration tests for unified export-pc defaults
tests/install.rs            # 8 integration tests for jekt install
tests/items_7_9.rs          # 6 integration tests for items 7-9
tests/lockfile.rs           # 10 integration tests for Stage 1 Jekt.lock
tests/pkg_edit.rs           # 6 integration tests for pkg-add/pkg-remove
tests/pkg_query.rs          # 5 integration tests for pkg-list/pkg-search/pkg-info
tests/qt_inline_moc.rs      # 12 live Qt5 inline/header MOC integration tests
tests/section5_items.rs     # 7 integration tests (items 1-6, Clang ThinLTO)
tests/uninstall.rs          # 7 integration tests for jekt uninstall
AGENTS.md                   # agent guidelines
README.md                   # project overview and quickstart
spec/manifest.md            # Jekt.toml schema reference
spec/build-pipeline.md      # build/scanner/Qt/regeneration behavior
spec/user-config.md         # user config.toml specification for v0.2.0
spec/windows-msys2.md       # Windows MSYS2 UCRT64 scope and verification checkpoints
docs/                       # 30 mdBook-ready files (docs/en/ and docs/ja/, each SUMMARY.md + 14 pages; standalone per language tree)
```

- **Tests:** 51 unit tests (`2` in `src/clean.rs`, `3` in `src/install.rs`, `7` in `src/lockfile.rs`, `2` in `src/manifest.rs`, `9` in `src/ninja.rs`, `0` in `src/ninja_qt.rs`, `6` in `src/pkg_edit.rs`, `7` in `src/pkgconf.rs`, `7` in `src/qt.rs`, `8` in `src/scanner.rs`; `src/main.rs`, `src/cli.rs`, and `src/scaffold.rs` have none) + 73 integration tests (`8` in `tests/clean.rs`, `4` in `tests/export_pc.rs`, `8` in `tests/install.rs`, `6` in `tests/items_7_9.rs`, `10` in `tests/lockfile.rs`, `6` in `tests/pkg_edit.rs`, `5` in `tests/pkg_query.rs`, `12` in `tests/qt_inline_moc.rs`, `7` in `tests/section5_items.rs`, `7` in `tests/uninstall.rs`).
- **Unit test listing:** `jekt` is a binary-only crate, so `cargo test --bin jekt -- --list` lists unit tests (`cargo test --lib` reports no library target).
- **Crates:** `clap` (4.5, `derive`), `serde` (1.0, `derive`), `toml` (0.8), `toml_edit` (0.25), `walkdir` (2.5). `toml_edit` is used only for comment-preserving `Jekt.toml` edits in `pkg-add` / `pkg-remove`.
- **Lockfile hygiene:** `Cargo.lock` is tracked for reproducible builds of this binary crate.
- **Runtime prerequisites:** `ninja`, `pkgconf` (or pass `--pkgconf pkg-config`), `gcc`/`g++` (or `clang`/`clang++`), `ar`; Qt5/Qt6 `moc`/`uic`/`rcc` for Qt projects.

## 3. Coding Conventions

- **Language:** All code, comments, CLI help, errors, logs, generated files, and docs are **English**.
- **Rust Edition 2024 rules:**
  - Do not use `gen` as an identifier (reserved keyword).
  - Avoid `ref` / `ref mut` patterns; use match ergonomics (`if let Some(project) = &generated`, `.as_ref()`).
  - Avoid `unsafe { std::env::set_var(...) }`; integration tests pass `Command::env("PATH", ...)` instead.
  - Use `snake_case` functions/variables, `PascalCase` types, `UPPER_SNAKE_CASE` constants.
  - Current error type across the modules is `Result<T, String>`; match this style rather than introducing `anyhow` unrequested.
- **Scaffolded C/C++ style:** C++ defaults to `c++23` with `.cc` / `.hh`; C defaults to `c17` with `.c` / `.h` and `extern "C"` guards.
- **Keep diffs minimal and focused.** Keep changes within the existing module boundaries (`cli`, `clean`, `install`, `lockfile`, `manifest`, `scaffold`, `scanner`, `pkg_edit`, `pkgconf`, `qt`, `ninja`, `ninja_qt`, `main`) and do not add crate dependencies unless the task calls for it.
- **Tests:** Use unique temp directories with `Drop` cleanup; skip external-tool-dependent checks cleanly with an explicit printed reason.
- **Cargo.lock:** Do not read `Cargo.lock` wholesale unless the task explicitly edits, updates, or audits Rust dependencies. Exclude `Cargo.lock` from routine git diffs and repo searches to save context tokens (e.g. `git diff -- ':!Cargo.lock'`, `git show -- ':!Cargo.lock'`, `rg --glob '!Cargo.lock'`).
- **Documentation:** Keep all documentation in English and concise.

## 4. Implemented Architecture & Key Mechanics

- **CLI (`clap` derive):**
  - `jekt new <name> [--template|-t <tpl>] [--std c++23] [--c-std c17]`
  - `jekt init [--name <name>] [--force] [scaffold options]`
  - `jekt build [--release] [--profile <name>] [--features a,b] [--no-default-features] [--force] [--pkgconf <bin>] [--cc <bin>] [--cxx <bin>] [--locked | --update-lock] [--example <name> | --examples]`
  - `jekt run [common build opts] [--locked | --update-lock] [--bin <name> | --example <name>] [-- <args>...]`
  - `jekt test [common build opts] [--locked | --update-lock]`
  - `jekt generate [common build opts] [--locked | --update-lock]`
  - `jekt install [common build opts] [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`
  - `jekt clean [--release | --profile <NAME>] [--dry-run]`
  - `jekt uninstall [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`
  - `jekt pkg-list [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`
  - `jekt pkg-search <QUERY> [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`
  - `jekt pkg-info <NAME> [--pkgconf <BIN>] [--with-path <DIR>]... [--static]`
  - `jekt pkg-add [<NAME>[@<REQ>]] [--path <DIR>] [--dev | --private] [--optional] [--pkgconf <BIN>] [--with-path <DIR>]... [--no-verify] [--dry-run]`
  - `jekt pkg-remove <NAME>... [--dev | --private | --workspace] [--dry-run]` (alias: `pkg-rm`)
- **Install:** defaults to the `release` profile and `$HOME/.jekt`; `--prefix` overrides the prefix, `--destdir`/`DESTDIR` stages under a destdir, `--bin` installs only one binary, and `--dry-run` prints `[dry-run]` plans. A `PATH` warning is printed when installed binaries' `<prefix>/bin` is not in `PATH`.
- **Clean/uninstall:** `jekt clean` removes full `target/` or one validated profile directory; `jekt uninstall` removes plan-based installed artifacts from the resolved prefix/destdir without Ninja, pkgconf, or fingerprinting. Neither runs build-tree generation.
- **Read-only pkg queries:** flat `pkg-*` commands work outside a `Jekt.toml` project and never fingerprint, generate Ninja/compdb, invoke Ninja, or write files. Lookup order is `--pkgconf` -> valid local `[toolchain].pkgconf` -> `pkgconf`; `--with-path` prepends to inherited `PKG_CONFIG_PATH`; `pkg-search`/`pkg-list` share `--names-only`, and `pkg-info` supports `--static`.
- **Manifest package editing:** `pkg-add`/`pkg-remove` (`pkg-rm`) edit `Jekt.toml` with `toml_edit` while preserving comments/formatting; `.pc`/`pkgconf` is the only dependency contract, and manual `pkgconf = false` entries stay hand-edited. `--path` adds `.pc`-exporting local Jekt projects under `[workspace-dependencies]`; neither command runs fingerprinting, Ninja, or build generation. When `Jekt.lock` already exists, verified `pkg-add` and `pkg-remove` update it incrementally; `--dry-run` and `--no-verify` leave it untouched.
- **Jekt.lock (Stage 1):** tracks `version = 1` plus sorted `[[package]]` entries with `name`, `source` (`pkgconf` or `workspace`), raw `version`, workspace-only relative `path`, and sorted operator-stripped direct `requires`; no `pc_path`, hashes, `cflags`/`libs`, or `Requires.private`, and `pkgconf = false` dependencies are excluded. Serialization is a deterministic hand-written TOML renderer with proper escaping, paired with the existing `toml`/`serde` parser (zero new crates). Default mode creates a missing lockfile and warns on drift without overwriting; `--locked` fails before `build.ninja`/Ninja on missing or drifted locks; `--update-lock` refreshes when missing/different and skips identical rewrites. Sync runs before fingerprint regeneration so explicit lock checks also execute on warm-cache builds. Unqueryable `pkgconf` dependencies are collected in `LockCollection.unqueryable`: `--locked` and `--update-lock` fail without modifying `Jekt.lock`, while Default mode warns and skips creating an incomplete lockfile (or preserves an existing one with a drift diff). `[dev-dependencies]` are included unconditionally across `generate`, `build`, `run`, and `test`; `resolve_active_dependency_maps` covers only `[dependencies]` and `[private-dependencies]` with feature activation, and is reused by `ninja`, `install`, and `lockfile`.
- **Qt / MOC:** `src/qt.rs` provides lexer-based scanning (comments, strings, char literals, and C++ raw strings `R"`/`u8R"`/`uR"`/`UR"`/`LR"` with identifier-boundary and delimiter validation), exact macro detection (`Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE`, `Q_NAMESPACE_EXPORT`), source-local `#include "<stem>.moc"` detection for `src/`, `examples/`, and `tests/`, and `plan_header_moc_inlines` for `#include "<optional_dir>/moc_<stem>.cpp"`. `ProjectFiles.moc_header_includes` and `moc_inline` are fingerprinted. `src/ninja_qt.rs` owns Qt UIC/MOC/RCC rule and edge emission (`emit_qt_rules`, `emit_qt_edges`, `QtRuleSpec`, `QtEdgeInput`, `QtNinjaArtifacts`), invokes `plan_header_moc_inlines`, constructs `flat_id`, suppresses standalone header MOC rules/objects for inlined headers, and emits header-inlined outputs under `qt/moc_inline/<source_flat_id>/`. `src/ninja.rs` retains Qt config resolution/auto-detection, global `defines`/`includes`/`dev_includes`, `format_compile_deps` (sorted/deduped implicit MOC outputs `|` before order-only UI deps `||`), `escape_ninja`, per-source `-I<moc_dir>` merging with `includes` for shared/bin targets and `dev_includes` for examples/tests, downstream lib/bin/example/test edges, `GeneratedProject`, and compdb sync. Header-MOC inlining is restricted to shared `src/` implementation files with ambiguity/duplicate/ownership diagnostics and non-fatal non-Qt-header warnings; ownership follows `bin_entry_set`, `example_sources`, and `test_sources` with relative/canonical path normalization, so nested shared `src/bin/sub/*.cpp` sources not in `bin_entry_set` are allowed while actual binary entries remain rejected. Generated header MOC includes the header itself, so headers need include guards or `#pragma once`.
- **Templates:** (`new` / `init`, selected strictly via `-t, --template <TEMPLATE>`; `--lib`, `--header-only`, `--qt`, and `--c` shortcuts were removed): `bin`, `lib`, `header-only`, `c-bin`, `c-lib`, `mixed`, `qt6-app`, `qt6-lib`, `qt5-app`, `qt5-lib`.
- **Manifest schema and defaults:** see [spec/manifest.md](spec/manifest.md).
- **Discovery, excludes, compilation, linking, flag quoting, LTO/ar, pkgconf, workspace graph, Qt MOC/UIC/RCC (including inline `.moc`), fingerprinting, regeneration, `compile_commands.json`, and cache-hit target resolution:** see [spec/build-pipeline.md](spec/build-pipeline.md).

## 5. Known Limitations / Out of Scope

- Core reliability work is complete: LTO/`ar` handling, `$ORIGIN` escaping, `regenerate_ninja` forwarding, cache-hit target fallbacks, workspace cycle/diamond handling, flag tokenization/quoting and glob excludes, inline Qt `.moc` support, pure-Rust Qt tool lookup, and automated unit/integration tests.
- Qt inline `.moc` expansion is complete: support covers `src/` (including `src/bin/*` and `src/main.*`), `examples/` (`examples/<name>.<ext>` / `examples/<name>/main.<ext>`), and `tests/` (recursive), with shared `src/` `#include "<optional_dir>/moc_<stem>.cpp"` header-MOC inlining and suppression. Explicit `[[bin]]` sources outside `src/` and nested non-`main` example files remain unscanned for inline `.moc`. Qt Ninja rule/edge emission extraction into `src/ninja_qt.rs` is complete.
- `jekt install`/`jekt uninstall` use plan-based uninstall without an install manifest, so removed headers or renamed binaries from earlier installs are not tracked; no recursive workspace install and no `rpath` rewriting/`ldconfig`.
- Stage 1 `Jekt.lock` is implemented (`--locked` / `--update-lock`, deterministic renderer/parser, workspace and pkgconf entries, incremental `pkg-add`/`pkg-remove` sync, mode-specific unqueryable dependency handling).
- Optional future work: `src/ninja.rs` non-Qt modularization; `[dev-dependencies]` lockfile scoping decision; `qt_moc` depfiles/`-std`/per-header `-I`; `flat_id`/`ui_<stem>.h` collision hardening and `resolve_test_targets` stem-keying; Stage 2 `Jekt.lock` (`.pc` SHA-256 hashes and transitive locking); C++20 modules (`dyndep`); Windows/MSVC adapter.
- Clippy: `cargo clippy --all-targets -- -D warnings` must pass with zero warnings.

## 6. Verification Commands

Run these after modifying Jekt:

```bash
cargo fmt --check
cargo test
cargo check
cargo clippy --all-targets -- -D warnings
cargo build
```

### Maintainer / Agent Workflow: Smoke Tests

For code-generation, scaffold, or flag changes, maintainers and agents can smoke-test in a temporary directory (`/tmp/jekt-smoke-*`) and clean it up afterward:

```bash
./target/debug/jekt new /tmp/jekt-smoke-cpp && (cd /tmp/jekt-smoke-cpp && jekt run && jekt test && jekt build --release)
./target/debug/jekt new /tmp/jekt-smoke-ho -t header-only && (cd /tmp/jekt-smoke-ho && jekt build && jekt run --example basic && jekt test)
./target/debug/jekt new /tmp/jekt-smoke-c --template c-bin && (cd /tmp/jekt-smoke-c && jekt run)
./target/debug/jekt new /tmp/jekt-smoke-mixed --template mixed && (cd /tmp/jekt-smoke-mixed && jekt run && jekt test)
```

Also verify `compile_commands.json` symlink resolution and inspect `target/<profile>/build.ninja` when modifying Ninja rules or flag emission.

## Stopping & Hand-off Policy

- **Stop on environment limits:** If root cause or behavior depends on a target/environment you cannot execute locally (e.g., Windows / MSYS2 UCRT64, remote CI), do NOT apply speculative fixes. Stop once you have inspected the relevant code paths.
- **Retry cap:** Max 2 hypotheses or 2 failed edit-and-verify cycles for the same symptom. On the 2nd failure (or if the cause is still unconfirmed), stop and hand off to the user.
- **No broad fishing:** Do not repeatedly re-read files or refactor unrelated code while guessing.
- **Hand-off format (when stopping):**
  1. `Confirmed` — facts observed directly from files/logs (`path:line`).
  2. `Unverified` — at most 2–3 ranked hypotheses (one line each).
  3. `Ask user to run` — exact copy-pasteable command(s) or a minimal diagnostic probe needed to break the tie.
  4. `State` — files touched (`none` or list), whether any commit was made.
