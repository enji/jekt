# Limitations

These constraints are present in the current implementation and may be removed in future changes.

## Qt Widgets / MOC

- Jekt targets Qt Widgets (Qt 5 and Qt 6). Qt Quick / QML is not supported: `.qml` files are not discovered, `QML_ELEMENT` is not detected, and `qmltyperegistrar` / `qmlcachegen` are not invoked.
- `qt_moc` does not receive `-std`.
- `qt_moc` has no depfile, so transitive header changes referenced by MOC are not tracked automatically. Use `--force` or `clean` when needed.
- No per-header extra `-I` is added.
- `[dev-dependencies]` include flags are not passed to `qt_moc`.
- `scan_cpp_source` does not evaluate `#if 0` / `#ifdef`. Qt macros and includes inside disabled preprocessor regions are still detected.
- `flat_id` removes the extension and replaces `/`, `\`, and `-` with `_`, so certain path and extension combinations can collide.
- `.ui` output `ui_<stem>.h` uses only the stem, so same-named `.ui` files in different directories can collide.
- `resolve_test_targets` keys tests under `tests/` by stem, so tests with the same stem in different subdirectories overwrite one another.
- Inline `<stem>.moc` scanning covers `src/` (including direct `src/bin/*` and `src/main.*`), `examples/<name>.<ext>` / `examples/<name>/main.<ext>`, and recursive `tests/`. Explicit `[[bin]]` sources outside `src/`, and nested files under `examples/<name>/` other than `main.*`, are not scanned.
- `#include "moc_<stem>.cpp"` inlining is allowed only from shared `src/` implementation files. Actual binary entries, `examples/`, and `tests/` are errors (nested shared sources such as `src/bin/sub/*.cpp` are allowed). Generated header MOC includes the header itself, so headers need `#pragma once` or an include guard.
- `#include` detection only handles quoted `"..."`; `<...>` and macro-expanded includes are not supported.

## Lockfile

- Stage 1 `Jekt.lock` records only `name`, `source`, raw `version`, workspace `path`, and direct `requires`. It does not include hashes, `pc_path`, `cflags` / `libs`, `Requires.private`, or transitive resolution results for system dependencies.
- The lockfile does not pin installed versions and re-resolve; it detects drift against the current `pkgconf` resolution result.
- `[dev-dependencies]` are included in lockfile collection for every `generate` / `build` / `run` / `test` command, not only test-specific commands.
- `pkgconf` dependencies that cannot be resolved are warned about and skipped in default mode. `--locked` / `--update-lock` make them errors.
- `pkg-add --no-verify` and `--dry-run` do not update an existing `Jekt.lock`.

## Install / Uninstall

- `jekt install` does not recursively install workspace dependencies.
- Jekt does not rewrite `rpath` or run `ldconfig`.
- `jekt uninstall` is plan-based without an install manifest. Headers removed from source or binaries renamed after an earlier install cannot be tracked.
- Empty directory pruning occurs only strictly inside `<stage_prefix>/include`. `include/`, `bin/`, `lib/`, `lib/pkgconfig/`, and the prefix itself are preserved.

## Other

- C++20 modules (`dyndep`) are not supported.
- Windows / MSVC and MSYS2 UCRT64 are not yet supported or verified (Linux-oriented POSIX paths, GCC/Clang flags, `.a` / `.so`, and privileged `compile_commands.json` symlinks are assumed). Qt tool lookup does not append `.exe`.
- `jekt clean` cannot run in a directory without `Jekt.toml` (to protect unrelated `target/` directories).
- `jekt pkg-add --path` is only for Jekt projects that output `.pc`. Plain `.pc` directories are handled with `PKG_CONFIG_PATH` or `--with-path`.
- Manual dependencies with `pkgconf = false` are not included in `.pc` `Requires` / `Requires.private`.
