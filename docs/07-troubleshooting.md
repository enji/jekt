
# Troubleshooting

Common errors, warnings, and diagnostic checks when working with Jekt. For structural constraints and unimplemented features, see [Limitations and Roadmap](08-limitations-and-roadmap.md).

## Package Not Found by `pkgconf`

Typical errors:

```text
Package 'zlib' not found by pkgconf
Failed to resolve dependency 'zlib >= 1.2':
```

Checks and fixes:

1. Verify the package directly with `pkgconf --exists zlib` or `jekt pkg-info zlib`.
2. If the `.pc` file lives in a custom directory, pass `--with-path` or specify a different executable with `--pkgconf`:

```sh
jekt pkg-info zlib --with-path /path/to/pkgconfig
jekt build --pkgconf pkg-config
```

3. Set `PKG_CONFIG_PATH` in the environment before running `jekt build`.
4. For `pkg-*` commands (`pkg-list`, `pkg-search`, `pkg-info`, `pkg-add`), Jekt resolves the executable as CLI `--pkgconf` > `[toolchain].pkgconf` in `Jekt.toml` > `pkgconf`. Build commands (`generate`, `build`, `run`, `test`, `install`) use only the CLI `--pkgconf` value (default `pkgconf`) and do not read `[toolchain].pkgconf`.

### 1-Character Module Names

Some versions of `pkgconf` fail silently (exit status 1 with empty output) when querying a 1-character `.pc` module name (for example, `c.pc`). Use module names with 2 or more characters. When `pkgconf` fails with empty output for a 1-character target, Jekt prints a hint pointing this out.

## `Jekt.lock` Unresolved Dependency Errors

```text
Cannot update Jekt.lock: dependency resolution was incomplete.
Unqueryable pkgconf dependencies:
- alpha: Package 'alpha' not found by pkgconf
Jekt.lock was not written or updated.
```

- Under `--locked` or `--update-lock`, any unresolved dependency fails without modifying `Jekt.lock`.
- Install the missing `.pc` file or fix `--pkgconf` / `PKG_CONFIG_PATH`, then run `jekt generate --update-lock`.
- In default mode, Jekt only warns: if no lockfile exists, it skips creating an incomplete file; if a lockfile exists, it prints drift and preserves the existing file.
- Adding epoch-style or date-based versions via `pkg-add` writes an unconstrained requirement (`""`). Edit `Jekt.toml` directly if needed.

## `--locked` Fails

- If `Jekt.lock` is missing, create it with `jekt generate --update-lock`.
- If versions or `Requires` changed in `pkgconf`, inspect the changes and refresh with `jekt generate --update-lock`.
- Adding or removing dependencies changes `Jekt.lock` as well. `pkg-add` and `pkg-remove` sync an existing lockfile, but `--no-verify` and `--dry-run` do not update it (see [`pkg-add` / `pkg-remove`](03-usage/05-pkg-add-remove.md)).

## Header MOC Ambiguity, Duplicate, and Ownership Errors

```text
Ambiguous header MOC include "moc_widget.cpp" from src/other.cpp; candidates: src/a/widget.h, src/b/widget.h
Duplicate header MOC include for header src/widget.h: src/a.cpp and src/b.cpp both resolve "moc_widget.cpp"
Cannot include "moc_widget.cpp" from src/bin/tool.cpp: inlining a project header's moc_*.cpp is supported only from shared src/ implementation files, not binary entries, examples, or tests (header: src/widget.h)
```

- If multiple headers share a name, qualify the include with a directory (for example, `#include "sub/moc_widget.cpp"`).
- Do not inline the same header's MOC from multiple shared `src/` files; place it in a single representative implementation file.
- `examples/`, `tests/`, and actual binary entries (`[[bin]]` and direct `src/bin/*` convention binaries) cannot inline a header's `moc_<stem>.cpp`. Move it to a shared `src/` implementation file or use an inline `<stem>.moc` instead.
- Nested shared sources such as `src/bin/sub/widget.cpp` are allowed.

### Class Redefinition Error with Header MOC Inlining

Generated `moc_<stem>.cpp` files include the header itself. Without `#pragma once` or an include guard in the header, including the header and then including the MOC file redefines the class:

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

1. Install the Qt development packages for your distribution (Arch: `qt5-base` / `qt6-base`; Debian / Ubuntu: `qtbase5-dev`, `qtbase5-dev-tools`, `qt6-base-dev`, `qt6-base-dev-tools`, optionally `qt5-qmake` when using `QT_SELECT=qt5`). See [Qt Widgets Integration](06-qt-widgets.md).
2. Confirm that `pkgconf --variable=libexecdir Qt5Core` or `pkgconf --variable=bindir Qt6Core` returns the tool directory.
3. Put `moc-qt5` / `uic-qt5` / `rcc-qt5` (or `moc-qt6` / `uic-qt6` / `rcc-qt6`) or `moc` / `uic` / `rcc` on `$PATH`. Windows (MSYS2 UCRT64) resolves `<tool>.exe` as well; see [Limitations and Roadmap](08-limitations-and-roadmap.md) for Windows notes.
4. Check that `[qt].version` matches the installed Qt version (default: `"6"`).

## Stale `build.ninja` Appears to Be Used

- Fingerprints cover discovery results (file lists and Qt detection results), not arbitrary file content. Changes inside comments, strings, or `#if 0` regions do not necessarily trigger regeneration.
- Force regeneration when needed:

```sh
jekt generate --force
jekt build --force
```

- Qt's `moc` has no depfile. If transitive header changes are not reflected, run `jekt clean` or pass `--force`.
- `.build_state` is stored at `target/<profile>/.build_state`. Deleting it forces regeneration on the next run.

## `jekt` Fails Outside a Project

- Commands such as `jekt build`, `clean`, `install`, and `uninstall` require `Jekt.toml`. To avoid deleting an unrelated `target/` directory, `clean` errors when `Jekt.toml` is absent.
- Change into the project root before running the command.

## `pkg-add --path` Fails

- The `--path` target must contain `Jekt.toml` and define a library target with `export-pc = true`. Binary-only projects and `export-pc = false` are rejected.
- Self-dependencies and combining `--path` with `@<REQ>`, `--dev`, `--private`, or `--optional` are not allowed.
- To reference a plain `.pc` directory instead, use `jekt pkg-add <NAME> --with-path <DIR>`.

## GCC `lto = "thin"` Warning

When using GCC with `lto = "thin"` in `[profile.<name>]`, Jekt emits a warning and falls back to `-flto` (see [Manifest Reference](05-manifest.md)). Use `lto = "auto"` or `lto = true` on GCC to avoid the warning, or build with Clang for `-flto=thin`.

Note: a partial `[profile.release]` table inherits built-in defaults for omitted fields, so `[profile.release]` with only `lto = true` keeps `-O3`, no `-g`, and `-DNDEBUG`.

## Invalid Profile Name on `jekt clean --profile`

`jekt clean --profile <PROFILE>` rejects profile names that are empty, `.`, or contain `..`, `/`, or `\` (names with single dots such as `v1.0` are allowed). See [`test` / `clean`](03-usage/03-test-clean.md).

## `jekt install` Fails or Warns About `PATH`

- `jekt install --locked` fails before building or installing if `Jekt.lock` is missing or out of date; run `jekt generate --update-lock` (or `jekt install --update-lock`) to refresh it first.
- `jekt install --dry-run` does not write `Jekt.lock`; `--locked` still validates the existing lockfile read-only.
- After installing a binary, when no destdir is used and not in dry-run mode, Jekt warns if `<prefix>/bin` is not in `PATH`. Add it to your shell `PATH` or pass an explicit `--prefix` already on `PATH` to suppress the warning (see [`install` / `uninstall`](03-usage/06-install-uninstall.md)).
