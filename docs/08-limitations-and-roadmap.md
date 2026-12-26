# Limitations and Roadmap

Current verification status, known limitations for `v0.1.0`, and candidate directions for future work. For actionable fixes to common errors, see [Troubleshooting](07-troubleshooting.md).

## Verification Status (`v0.1.0`)

- **Arch Linux:** Local development environment with Qt 5.15.19 and Qt 6.12.1 (via `/usr/lib/qt6`). Current test suite: 63 unit + 85 integration = 148 tests passing. End-to-end dogfooding passed on a header-only C++23 project (`sprite-engine`: `generate`, `build`, `test`, `install`, `.pc` export, and `uninstall`).
- **Debian stable (`debian:stable-slim`, rootless Podman, read-only + offline):** Qt 5.15.15 only — the 127-test suite was verified before Qt 6 packages were added. With Qt 6.8.2 installed, `tests/qt6_widgets.rs` passes offscreen via `/usr/lib/qt6/libexec`; a full test-suite rerun with both Qt versions has not been recorded.
- **GitHub Actions CI:** Ubuntu Qt 5 CI passes (`pkgconf 2.5.1-4`); a dedicated Ubuntu `qt6-widgets` job is configured in `.github/workflows/ci.yml` and its first live run is pending.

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
- Tool lookup does not append `.exe` and relies on `Qt<version>Core.pc` variables or `$PATH`.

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

- Windows / MSVC and MSYS2 UCRT64 are not yet supported or verified (the implementation assumes Linux-style POSIX paths, GCC/Clang flags, `.a` / `.so` archives, and `compile_commands.json` symlinks). Qt tool lookup does not append `.exe`.
- C++20 modules (`dyndep`) are not supported.
- `jekt clean` cannot run outside a directory containing `Jekt.toml` (to protect unrelated `target/` directories).
- `jekt pkg-add --path` applies only to Jekt projects that export `.pc` metadata. Plain `.pc` directories use `PKG_CONFIG_PATH` or `--with-path`.
- Manual dependencies with `pkgconf = false` are excluded from `.pc` `Requires` and `Requires.private`.

## `[toolchain].pkgconf` Scope

`[toolchain].pkgconf` is read by `pkg-list`, `pkg-search`, `pkg-info`, and `pkg-add` only (`--pkgconf` > `[toolchain].pkgconf` > `pkgconf`). Build commands (`generate`, `build`, `run`, `test`, `install`) use the CLI `--pkgconf` value (default `pkgconf`) and do not read `[toolchain].pkgconf`.

## Roadmap (Unscheduled Candidates)

These items are out of scope for `v0.1.0` and have no committed release date:

- **Distribution channels:** Publishing through `crates.io`, AUR, and prebuilt GitHub Releases binaries in addition to building from source.
- **Windows support:** Evaluating MSYS2 UCRT64 (and `.exe` tool lookup / symlink alternatives).
- **Lockfile and install tracking:** Exploring richer lockfile metadata and an install manifest for more accurate `uninstall`.
- **CI consistency:** Completing the first live run of the Ubuntu `qt6-widgets` GitHub Actions job.
