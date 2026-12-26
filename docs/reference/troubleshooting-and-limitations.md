# Troubleshooting and Limitations

## Package Not Found by `pkgconf`

Typical errors:

```text
Package 'zlib' not found by pkgconf
Failed to resolve dependency 'zlib >= 1.2':
```

Checks and fixes:

1. Verify the package with `pkgconf --exists zlib` or `jekt pkg-info zlib`.
2. If the `.pc` file lives in a custom directory:

```bash
jekt pkg-info zlib --with-path /path/to/pkgconfig
jekt build --pkgconf pkg-config
```

3. Set the `PKG_CONFIG_PATH` environment variable before running `jekt build`.
4. `[toolchain].pkgconf` is also consulted by `pkg-*` commands, but builds use the CLI `--pkgconf` value (default `pkgconf`).

### `pkgconf` 2.5.x and 1-character module names

Some `pkgconf` versions, including `pkgconf 2.5.x`, silently return exit status 1 with empty output when queried for a 1-character `.pc` module name (for example `c.pc`). Use module names with 2 or more characters. When `pkgconf` fails with empty output for a 1-character target, Jekt adds a hint pointing this out.

## `Jekt.lock` Unresolved Dependency Errors

```text
Cannot update Jekt.lock: dependency resolution was incomplete.
Unqueryable pkgconf dependencies:
- alpha: Package 'alpha' not found by pkgconf
Jekt.lock was not written or updated.
```

- With `--locked` / `--update-lock`, any unresolved dependency errors without modifying `Jekt.lock`.
- Install the missing `.pc` file or fix `--pkgconf` / `PKG_CONFIG_PATH`, then run `jekt generate --update-lock`.
- In default mode, Jekt only warns. If no lockfile exists, it skips creating an incomplete file; if a lockfile exists, it prints drift and preserves the file.
- Adding epoch-style versions or date versions via `pkg-add` produces the unconstrained value `""`. Edit `Jekt.toml` directly if needed.

## `--locked` Fails

- If `Jekt.lock` is missing, create it with `jekt generate --update-lock`.
- If versions or `Requires` changed in `pkgconf`, inspect the changes and refresh with `jekt generate --update-lock`.
- Adding or removing dependencies changes `Jekt.lock` as well. `pkg-add` / `pkg-remove` sync an existing lockfile, but `--no-verify` and `--dry-run` do not update it.

## Header MOC Ambiguity, Duplicate, and Ownership Errors

```text
Ambiguous header MOC include "moc_widget.cpp" from src/other.cpp; candidates: src/a/widget.h, src/b/widget.h
Duplicate header MOC include for header src/widget.h: src/a.cpp and src/b.cpp both resolve "moc_widget.cpp"
Cannot include "moc_widget.cpp" from src/bin/tool.cpp: inlining a project header's moc_*.cpp is supported only from shared src/ implementation files, not binary entries, examples, or tests (header: src/widget.h)
```

- If multiple headers share a name, qualify the include with a directory, such as `#include "sub/moc_widget.cpp"`.
- Do not inline the same header's MOC from multiple shared `src/` files. Put it in a single representative implementation file.
- `examples/`, `tests/`, and actual binary entries (`[[bin]]` and direct `src/bin/*` convention binaries) cannot inline a header's `moc_<stem>.cpp`. Move it to a shared `src/` implementation file or use an inline `.moc` instead.
- Nested shared sources such as `src/bin/sub/widget.cpp` are allowed.

### Class Redefinition Error with Header MOC Inlining

The generated `moc_<stem>.cpp` includes the header itself. Without `#pragma once` or an include guard in the header, including the header directly and then including the MOC file redefines the class.

```cpp
#pragma once
#include <QObject>
// ...
```

## `moc` / `uic` / `rcc` Not Found (Qt Widgets)

```text
Could not find Qt5 'moc' (verify qt5-base or equivalent is installed)
Could not find Qt5 'uic'
Could not find Qt5 'rcc'
```

Checks and fixes:

1. Install the Qt development packages. Arch: `qt5-base` / `qt6-base`. Debian / Ubuntu: `qtbase5-dev`, `qtbase5-dev-tools`, `qt6-base-dev`, `qt6-base-dev-tools` (optional `qt5-qmake` when using `QT_SELECT=qt5`). See [Getting Started](../getting-started.md#system-packages).
2. Check that variables such as `pkgconf --variable=libexecdir Qt5Core` or `pkgconf --variable=bindir Qt6Core` return the tool directory.
3. Put `moc-qt5` / `uic-qt5` / `rcc-qt5` (or `moc-qt6` / `uic-qt6` / `rcc-qt6`) or `moc` / `uic` / `rcc` on `$PATH`. Jekt does not append `.exe`, which matters on Windows.
4. Ensure `[qt].version` matches the installed Qt version (default is `"6"`).

## Stale `build.ninja` Appears to Be Used

- Fingerprints cover discovery results (file lists and Qt detection results), not arbitrary file content. Changes to comments, strings, or `#if 0` regions do not necessarily trigger regeneration.
- Force regeneration when needed:

```bash
jekt generate --force
jekt build --force
```

- Qt's `moc` has no depfile. If transitive header changes are not reflected, use `jekt clean` or `--force`.
- `.build_state` is stored at `target/<profile>/.build_state`. Deleting it forces regeneration on the next run.

## `jekt` Fails Outside a Project / Might Delete the Wrong Directory

- Commands such as `jekt build`, `clean`, `install`, and `uninstall` require `Jekt.toml`. To avoid deleting an unrelated `target/`, `clean` errors when `Jekt.toml` is absent.
- Move to the correct project root before running the command.

## `pkg-add --path` Fails

- The `--path` target must contain `Jekt.toml` and have a library target with `export-pc = true`. Binary-only projects and `export-pc = false` are rejected.
- Self-dependencies and combining `--path` with `@<REQ>`, `--dev`, `--private`, or `--optional` are not allowed.
- To add a plain `.pc` directory instead, use `pkg-add <NAME> --with-path <DIR>`.

## Qt Widgets and MOC

- Jekt targets Qt Widgets (Qt 5 and Qt 6). Qt Quick / QML is not supported: `.qml` files are not discovered, `QML_ELEMENT` is not detected, and `qmltyperegistrar` / `qmlcachegen` are not invoked.
- Mixed Qt 5 / Qt 6 auto-detection: if `[qt]` is omitted and any dependency key starts with `Qt5`, `version = "5"` is selected; otherwise any `Qt5*` / `Qt6*` key selects `"6"`. Set an explicit `[qt]` table (for example `version = "6"`) to override auto-detection.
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
- Tool lookup does not append `.exe` and relies on `Qt<version>Core.pc` variables or `$PATH`.

## Lockfile Limitations

- Stage 1 `Jekt.lock` records only `name`, `source`, raw `version`, workspace `path`, and direct `requires`. It does not include hashes, `pc_path`, `cflags` / `libs`, `Requires.private`, or transitive resolution results for system dependencies.
- The lockfile does not pin installed versions and re-resolve; it detects drift against the current `pkgconf` resolution result.
- `[dev-dependencies]` are included in lockfile collection for every `generate` / `build` / `run` / `test` command, not only test-specific commands.
- `pkgconf` dependencies that cannot be resolved are warned about and skipped in default mode. `--locked` / `--update-lock` make them errors.
- `pkg-add --no-verify` and `--dry-run` do not update an existing `Jekt.lock`.

## Install / Uninstall Limitations

- `jekt install` does not recursively install workspace dependencies.
- Jekt does not rewrite `rpath` or run `ldconfig`.
- `jekt uninstall` is plan-based without an install manifest. Headers removed from source or binaries renamed after an earlier install cannot be tracked.
- Empty directory pruning occurs only strictly inside `<stage_prefix>/include`. `include/`, `bin/`, `lib/`, `lib/pkgconfig/`, and the prefix itself are preserved.

## Platform and Language Limitations

- Windows / MSVC and MSYS2 UCRT64 are not yet supported or verified (Linux-oriented POSIX paths, GCC/Clang flags, `.a` / `.so`, and privileged `compile_commands.json` symlinks are assumed). Qt tool lookup does not append `.exe`.
- C++20 modules (`dyndep`) are not supported.
- `jekt clean` cannot run in a directory without `Jekt.toml` (to protect unrelated `target/` directories).
- `jekt pkg-add --path` is only for Jekt projects that output `.pc`. Plain `.pc` directories are handled with `PKG_CONFIG_PATH` or `--with-path`.
- Manual dependencies with `pkgconf = false` are not included in `.pc` `Requires` / `Requires.private`.
