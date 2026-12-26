# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-27

### Added

- **Windows (MSYS2 UCRT64) support:** Build and test Jekt projects from an MSYS2 UCRT64 shell using GCC, `pkgconf`, Ninja, and Qt 6 Widgets (offscreen tested). Platform executable suffixes (`.exe`) for build outputs, examples, tests, install/uninstall, and tool lookup (`pkgconf`/Qt tools); platform-aware `PKG_CONFIG_PATH` joining (`std::env::join_paths`); forward-slash path normalization and Ninja `:` escaping; `compile_commands.json` copied to the project root on Windows (with byte-match cleanup in `jekt clean`); ELF-only `-Wl,-rpath,$ORIGIN` and `-fPIC` flags omitted on Windows; explicit unsupported error for `[lib] kind = "shared"` on Windows; unit/integration tests ported and Unix-only shell-fake tests gated. See `spec/windows-msys2.md`.
- **Windows CI and repository hygiene:** `.gitattributes` enforces LF line endings (`* text=auto eol=lf`); CI is split into `.github/workflows/ci.yml` (Linux) and `.github/workflows/windows.yml` (MSYS2 UCRT64) with `paths-ignore` for docs/spec/markdown and `[ci win]` commit-message triggers; the Windows job probes the toolchain and Qt 6 layout and runs Clippy and the full test suite.
- **User configuration (`$XDG_CONFIG_HOME/jekt/config.toml`):** Optional defaults for `jekt new` and `jekt init`: `[new].test_framework` (`none`, `doctest`, `catch2`, `gtest`, `qt-test`), `[new.main]` / `[new.main.<template>]` customization of the `src/main.<ext>` extension and content, and `[[new.files]]` extra initial files with path-safety checks, `executable` bits, `when_exists`, and opt-in `{{name}}` interpolation. New CLI flags on `new` and `init`: `--config <PATH>`, `--no-user-config`, and `--test-framework <NAME>`. Non-`none` test frameworks add a deterministic `[dev-dependencies]` entry (`doctest`, `catch2-with-main`, `gtest_main`, or `Qt6Test`/`Qt5Test` for Qt templates only) and fall back with a warning when incompatible with the selected template. See [`new` / `init`](docs/03-usage/01-new-init.md) and `spec/user-config.md`.

### Fixed

- **Windows portability fixes:** `archive_static` uses `$ar rcs $out $in` on Windows instead of `rm -f $out && $ar rcs $out $in` (Windows Ninja executes rule commands directly via `CreateProcess`, without a shell); `quote_ninja_shell_arg` uses `CommandLineToArgvW` / MSVCRT double-quoting on Windows for Ninja rule commands and flag variables; verbatim `\\?\` prefixes are stripped from `pkgconf`/`.pc` paths and `ninja -f` test paths; non-Unix `needless_bool` Clippy errors are resolved; unit tests are portable across path and filesystem differences.

### Verified Environments

- **Arch Linux (local, `3bc4528`):** 184 passed / 0 failed / 0 ignored (90 unit + 94 integration, no `SKIP`); `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo check --target x86_64-pc-windows-gnu --locked --all-targets` passing.
- **Debian stable (`debian:stable-slim`, rootless Podman, `:ro` + `--network none`, `3bc4528`):** full test suite and `cargo clippy --all-targets --locked -- -D warnings` passing; exact per-binary test counts are not recorded here.
- **Ubuntu CI (`3bc4528`):** passed.
- **Windows MSYS2 UCRT64 CI (`3bc4528`):** passed with GCC 16.2.0, Rust 1.101.0 (`x86_64-pc-windows-gnu`), `ninja 1.13.2`, `pkgconf 3.0.11`, and Qt 6.12.1 (`Qt6Core`, `Qt6Widgets`, `Qt6Test`), including `tests/qt6_widgets.rs` offscreen with no `SKIP`. `moc.exe`, `uic.exe`, and `rcc.exe` are found under `libexecdir` (`.../ucrt64/share/qt6/bin`).

### Known Limitations

- **Windows stale static-archive members:** `ar rcs` does not remove members whose object files were deleted, so incremental Windows builds can leave stale members in an existing `lib<name>.a`.
- **Header extension ordering:** `HDR_EXTS` checks `H` before `h`; on case-insensitive filesystems (NTFS, APFS) header lookup can report `.H` even when the file is `.h`.
- **Clang ThinLTO on Windows:** the live Clang ThinLTO test is skipped when `clang++` targets MSVC instead of the GNU toolchain.
- **Windows scope:** MSYS2 UCRT64 only; Windows / MSVC, `vcpkg`, Qt WebEngine, Qt 5 on Windows CI, `[lib] kind = "shared"`, and DLL bundling / `windeployqt` are not supported in `v0.2.0`.
- **Qt Quick / QML is not supported** (no `.qml` discovery, `QML_ELEMENT`, `qmltyperegistrar`, or `qmlcachegen`).

## [0.1.0] - 2026-12-26

Initial public release of **Jekt**, a Rust-based Ninja build generator and CLI for C/C++ and Qt Widgets projects on Linux. Dual-licensed under **MIT OR Apache-2.0**.

### Added

- **Manifest & CLI:** Declarative `Jekt.toml` configuration with `generate`, `build`, `test`, `clean`, `install`, `uninstall`, `new` / `init` with templates (`bin`, `lib`, `header-only`, `qt6-app`, `qt6-lib`, `qt5-app`, `qt5-lib`, `c-bin`, `c-lib`, `mixed`), and `pkg` inspection/editing subcommands. `install` supports `--locked` / `--update-lock`; `build` supports `--bin`; `test` supports `--test` and trailing `-- <ARGS>` forwarding; `pkg-*` commands resolve `--pkgconf` > `[toolchain].pkgconf` > `pkgconf`.
- **Ninja & toolchain integration:** `build.ninja` and `compile_commands.json` (symlink) generation, static/shared/header-only library targets, glob excludes, quoted `pkgconf` flags, `$ORIGIN` rpath escaping, and GCC/Clang LTO with `gcc-ar`/`llvm-ar` selection.
- **Dependencies & workspaces:** `Jekt.lock` lockfile support (`--locked`, drift detection, unqueryable-dependency handling), workspace path dependencies with cycle detection and diamond `subninja` deduplication, and `.pc` export (`export-pc = false` to opt out).
- **Install & uninstall staging:** `--prefix`, `--destdir`, `--dry-run`, `--bin` filtering, header-only install/uninstall, `PATH` warnings, unrelated-file preservation, and idempotent `uninstall`.
- **Qt Widgets support (Qt 5 & Qt 6):**
  - `qt_moc_<prefix>` rules with lexer-aware `Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE`, and `Q_NAMESPACE_EXPORT` detection, plus inline `moc` for sources, headers, examples, and tests.
  - Tool lookup via `Qt{major}Core` variables (`libexecdir`, `host_bins`, `bindir`) before falling back to `PATH`.
  - `.ui` / `uic`: `qt_uic_<prefix>` generates `ui_<stem>.h` under `qt/ui/`, adds `-I<qt/ui>`, and wires order-only `|| ui_*.h` dependencies.
  - `.qrc` / `rcc`: `qt_rcc_<prefix>` generates `qt/rcc/qrc_<flat_id>.cc` and compiles it to `obj/<package>/qt_rcc/qrc_<flat_id>.o` (passed verbatim to `rcc`, with no `.qml` scanning or processing).
- **Diagnostics:** Helpful hint when `pkgconf` exits non-zero with empty output for a 1-character module name (observed with some versions of `pkgconf`).
- **CI & docs:** GitHub Actions Ubuntu workflows for Qt 5 (`ci`) and Qt 6 Widgets (`qt6-widgets`), plus an English-only numbered mdBook-ready manual under `docs/`.

### Verified Environments

- **Arch Linux (x86_64):** 63 unit + 85 integration tests passing (Qt 5.15.19 and Qt 6.12.1 via `/usr/lib/qt6`), `cargo fmt --check` (zero warnings), `cargo clippy --all-targets --locked -- -D warnings`, and end-to-end dogfooding on an existing C++23 header-only library.
- **Debian stable (`debian:stable-slim`, rootless Podman, `:ro` + `--network none`):** Qt 5.15.15 and Qt 6.8.2 side by side (`pkgconf 1.8.1`, `rustc 1.101.0`, `/usr/lib/qt6/libexec`); full 148-test suite (63 unit + 85 integration) and `cargo clippy --all-targets --locked -- -D warnings` passing (verified on `6a95628`, including `tests/qt6_widgets.rs` and `tests/qt_inline_moc.rs` offscreen with no `SKIP`).
- **Ubuntu 26.04.1 (GitHub Actions):** Qt 5 job verified passing (`pkgconf 2.5.1-4`). The `qt6-widgets` CI job is configured and awaiting confirmation of its first live run.

### Fixed

- Partial `[profile.<name>]` tables now inherit built-in defaults for omitted fields (`release`: `-O3`, no `-g`, `-DNDEBUG`; other profiles: `-O0`, `-g`), so `[profile.release]` with only `lto = true` no longer drops optimization or `NDEBUG`. Explicit values such as `defines = []` or `opt-level = 0` still override the defaults.

### Known Limitations

- **Qt Quick / QML is not supported** (no `.qml` discovery, `QML_ELEMENT`, `qmltyperegistrar`, or `qmlcachegen`).
- **Windows is not supported or verified** (neither Windows/MSVC nor MSYS2 UCRT64); known gaps include `PKG_CONFIG_PATH` separator handling, `.exe`/`PATHEXT` lookup, Windows artifact naming, Ninja escaping/shell quoting, Linux-only linker flags, `compile_commands.json` symlink privileges, and `HOME`-only install prefix handling.
