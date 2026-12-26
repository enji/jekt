# Limitations and Roadmap

Current verification status, known limitations for `v0.2.0`, and candidate directions for future work. For actionable fixes to common errors, see [Troubleshooting](07-troubleshooting.md).

## Verification Status (`v0.2.0`)

- **Arch Linux:** Local development environment with Qt 5.15.19 and Qt 6.12.1 (via `/usr/lib/qt6`). On `3bc4528`: 184 passed / 0 failed / 0 ignored (90 unit + 94 integration, no `SKIP`), with `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo check --target x86_64-pc-windows-gnu --locked --all-targets` passing. End-to-end dogfooding passed on a header-only C++23 project (`sprite-engine`: `generate`, `build`, `test`, `install`, `.pc` export, and `uninstall`).
- **Debian stable (`debian:stable-slim`, rootless Podman, `:ro` + `--network none`):** Qt 5.15.15 and Qt 6.8.2 side by side (`pkgconf 1.8.1`, `rustc 1.101.0`, `/usr/lib/qt6/libexec`). Full test suite and `cargo clippy --all-targets --locked -- -D warnings` pass on `3bc4528`; exact per-binary test counts are not recorded here.
- **Windows MSYS2 UCRT64 CI (`3bc4528`):** Passed with GCC 16.2.0, Rust 1.101.0 (`x86_64-pc-windows-gnu`), `ninja 1.13.2`, `pkgconf 3.0.11`, and Qt 6.12.1 (`Qt6Core`, `Qt6Widgets`, `Qt6Test`), including `tests/qt6_widgets.rs` offscreen with no `SKIP`. `moc.exe`, `uic.exe`, and `rcc.exe` are found under `libexecdir` (`.../ucrt64/share/qt6/bin`).
- **GitHub Actions CI:** Ubuntu Qt 5, Ubuntu Qt 6 Widgets, and Windows MSYS2 UCRT64 jobs pass on `3bc4528`.

## Qt Widgets and MOC Limitations

See [Qt Widgets Integration](06-qt-widgets.md) for full rules and examples.

- Jekt targets **Qt Widgets** (Qt 5 and Qt 6). Qt Quick / QML is not supported: `.qml` files are not discovered, `QML_ELEMENT` is not detected, and `qmltyperegistrar` / `qmlcachegen` are not invoked.
- Mixed Qt 5 / Qt 6 auto-detection: when `[qt]` is omitted and any dependency key starts with `Qt5`, `version = "5"` is selected; otherwise any `Qt5*` / `Qt6*` key selects `"6"`. Pin `[qt]` explicitly (for example, `version = "6"`) to override auto-detection.
- `qt_moc` does not receive `-std`.
- `qt_moc` has no depfile, so transitive header changes referenced by MOC are not tracked automatically. Use `--force` or `clean` when needed.
- No per-header extra `-I` is added.
- `[dev-dependencies]` include flags are not passed to `qt_moc`.
- `scan_cpp_source` does not evaluate `#if 0` / `#ifdef`; Qt macros and includes inside disabled preprocessor regions are still detected.
- `flat_id` strips the extension and replaces `/`, `\`, and `-` with `_`, so certain path and extension combinations can collide.
- `.ui` output `ui_<stem>.h` uses only the stem, so same-named `.ui` files in different directories can collide.
- `resolve_test_targets` keys tests under `tests/` by stem, so tests sharing a stem in different subdirectories overwrite one another.
- Inline `<stem>.moc` scanning covers `src/` (including direct `src/bin/*` and `src/main.*`), `examples/<name>.<ext>` / `examples/<name>/main.<ext>`, and recursive `tests/`. Explicit `[[bin]]` sources outside `src/`, and nested files under `examples/<name>/` other than `main.*`, are not scanned.
- `#include "moc_<stem>.cpp"` inlining is allowed only from shared `src/` implementation files. Actual binary entries, `examples/`, and `tests/` are errors (nested shared sources such as `src/bin/sub/*.cpp` are allowed). Generated header MOC includes the header itself, so headers require `#pragma once` or an include guard.
- `#include` detection handles only quoted `"..."` directives; `<...>` and macro-expanded includes are not supported.
- Tool lookup for Qt tools resolves `.exe` suffixes on Windows (MSYS2 UCRT64); on Linux it relies on `Qt<version>Core.pc` variables or `$PATH`.

## Lockfile Limitations

- Stage 1 `Jekt.lock` records only `name`, `source`, raw `version`, workspace `path`, and direct `requires`. It does not record hashes, `pc_path`, `cflags` / `libs`, `Requires.private`, or transitive resolution results for system dependencies.
- `Jekt.lock` does not pin installed versions or re-resolve older versions; it detects drift against the current `pkgconf` resolution result.
- `[dev-dependencies]` are included in lockfile collection for every `generate`, `build`, `run`, `test`, and `install` invocation, not only test-specific commands.
- Unresolvable `pkgconf` dependencies warn and are skipped in default mode; `--locked` and `--update-lock` treat them as errors.
- `pkg-add --no-verify` and `--dry-run` do not update an existing `Jekt.lock`; `install --dry-run` never writes `Jekt.lock`.

## Install / Uninstall Limitations

- `jekt install` does not recursively install workspace dependencies.
- Jekt does not rewrite `rpath` or invoke `ldconfig`.
- `jekt uninstall` is plan-based with no install manifest. Headers removed from source or binaries renamed after an earlier install cannot be tracked automatically.
- Empty directory pruning occurs strictly inside `<stage_prefix>/include`. `include/`, `bin/`, `lib/`, `lib/pkgconfig/`, and the prefix itself are preserved.

## Platform and Language Limitations

- **Windows (MSYS2 UCRT64):** Supported in `v0.2.0` for MSYS2 UCRT64 only and verified by the `windows-msys2-ucrt64` GitHub Actions job (GCC, `pkgconf`, Ninja, Qt 6 Widgets offscreen). See [Windows MSYS2 UCRT64](https://github.com/enji/jekt/blob/main/spec/windows-msys2.md).
  - **MSVC ABI, `vcpkg`, and Qt WebEngine** are not supported.
  - **Qt 5 on Windows CI** is not covered; Qt 5 tests skip when tools are absent.
  - **DLL bundling / `windeployqt`** is not performed; MinGW runtime DLLs must be available on `PATH`.
  - **`[lib] kind = "shared"` on Windows** returns an explicit unsupported error in `v0.2.0`; static and header-only libraries are supported.
  - **`-fsanitize=...`** flags are generally unsupported by the MinGW toolchain (Jekt does not change their emission).
  - **`compile_commands.json` on Windows** is copied to the project root rather than symlinked. `jekt clean` removes the root copy only when it is a regular file whose bytes match `<target>/<profile>/compile_commands.json`.
  - **`[[new.files]].executable`** is a no-op on Windows.
  - **Home/config lookup** uses `XDG_CONFIG_HOME` / `HOME` only (no `USERPROFILE` or `APPDATA` fallback, no `~\` expansion). Outside an MSYS2 shell, pass `--prefix` and `--config` explicitly.
  - **Stale static-archive members:** `ar rcs` on Windows does not remove members whose object files were deleted, so incremental Windows builds can leave stale members in an existing `lib<name>.a`.
  - **Header extension ordering:** `HDR_EXTS` checks `H` before `h`; on case-insensitive filesystems (NTFS, APFS) header lookup can report `.H` even when the file is `.h`.
  - **Clang ThinLTO on Windows:** the live test is skipped when `clang++` targets MSVC instead of the GNU toolchain.
- **Windows / MSVC** is not supported.
- C++20 modules (`dyndep`) are not supported.
- `jekt clean` cannot run outside a directory containing `Jekt.toml` (to protect unrelated `target/` directories).
- `jekt pkg-add --path` applies only to Jekt projects that export `.pc` metadata. Plain `.pc` directories use `PKG_CONFIG_PATH` or `--with-path`.
- Manual dependencies with `pkgconf = false` are excluded from `.pc` `Requires` and `Requires.private`.

## `[toolchain].pkgconf` Scope

`[toolchain].pkgconf` is read by `pkg-list`, `pkg-search`, `pkg-info`, and `pkg-add` only (`--pkgconf` > `[toolchain].pkgconf` > `pkgconf`). Build commands (`generate`, `build`, `run`, `test`, `install`) use the CLI `--pkgconf` value (default `pkgconf`) and do not read `[toolchain].pkgconf`.

## Roadmap

Out of scope for `v0.2.0`, with no committed release date:

- **Windows/MSVC adapter** and MinGW DLL / shared-library support (including import libraries and `windeployqt` integration).
- **Qt 5 on Windows CI** coverage.
- **Stale static-archive cleanup** on incremental Windows builds (`ar` member removal).
