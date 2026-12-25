# Troubleshooting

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

## `moc` / `uic` / `rcc` Not Found (Qt Widgets)

```text
Could not find Qt5 'moc' (verify qt5-base or equivalent is installed)
Could not find Qt5 'uic'
Could not find Qt5 'rcc'
```

Checks and fixes:

1. Install the Qt development packages (such as `qt5-base` / `qtbase5-dev` or `qt6-base` / `qt6-base-dev`).
2. Check that variables such as `pkgconf --variable=libexecdir Qt5Core` or `pkgconf --variable=bindir Qt6Core` return the tool directory.
3. Put `moc-qt5` / `uic-qt5` / `rcc-qt5` (or `moc-qt6` / `uic-qt6` / `rcc-qt6`) or `moc` / `uic` / `rcc` on `$PATH`. Jekt does not append `.exe`, which matters on Windows.
4. Ensure `[qt].version` matches the installed Qt version (default is `"6"`).

## Class Redefinition Error with Header MOC Inlining

The generated `moc_<stem>.cpp` includes the header itself. Without `#pragma once` or an include guard in the header, including the header directly and then including the MOC file redefines the class.

```cpp
#pragma once
#include <QObject>
// ...
```

## Stale `build.ninja` Appears to Be Used

- Fingerprints cover discovery results (file lists and Qt detection results), not arbitrary file content. Changes to comments, strings, or `#if 0` regions do not necessarily trigger regeneration.
- Force regeneration when needed:

```bash
jekt generate --force
jekt build --force
```

- Qt's `moc` has no depfile. If transitive header changes are not reflected, use `jekt clean` or `--force`.
- `.build_state` is stored at `target/<profile>/.build_state`. Deleting it forces regeneration on the next run.

## `--locked` Fails

- If `Jekt.lock` is missing, create it with `jekt generate --update-lock`.
- If versions or `Requires` changed in `pkgconf`, inspect the changes and refresh with `jekt generate --update-lock`.
- Adding or removing dependencies changes `Jekt.lock` as well. `pkg-add` / `pkg-remove` sync an existing lockfile, but `--no-verify` and `--dry-run` do not update it.

## `jekt` Fails Outside a Project / Might Delete the Wrong Directory

- Commands such as `jekt build`, `clean`, `install`, and `uninstall` require `Jekt.toml`. To avoid deleting an unrelated `target/`, `clean` errors when `Jekt.toml` is absent.
- Move to the correct project root before running the command.

## `pkg-add --path` Fails

- The `--path` target must contain `Jekt.toml` and have a library target with `export-pc = true`. Binary-only projects and `export-pc = false` are rejected.
- Self-dependencies and combining `--path` with `@<REQ>`, `--dev`, `--private`, or `--optional` are not allowed.
- To add a plain `.pc` directory instead, use `pkg-add <NAME> --with-path <DIR>`.
