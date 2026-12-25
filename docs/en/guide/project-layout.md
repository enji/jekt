# Project Layout

Like Cargo, Jekt discovers sources and targets from directory conventions. Place `Jekt.toml` at the project root.

## Source Extensions

Extensions are case-sensitive.

- C: `c`
- C++: `cpp`, `cc`, `cxx`, `c++`, `C`
- Headers: `hpp`, `hh`, `hxx`, `h++`, `H`, `h`

## Directory Conventions

### `src/`

`src/` is scanned recursively.

- Sources directly under `src/` (outside `src/bin/`) become shared sources in `src_sources`.
- `src/main.*` becomes a default binary named `[package].name` when there is no explicit `[[bin]]`.
- The presence of `src/lib.*` enables a library target.
- Files directly under `src/bin/` become convention binaries named by their file stem.
- Sources nested deeper under `src/bin/`, such as `src/bin/sub/*.cpp`, belong to `src_sources` and are compiled as shared sources.
- Headers under `src/` are candidates for Qt Widgets header MOC.
- `.ui` and `.qrc` files under `src/` are recognized as Qt Widgets resources as well (`uic`/`rcc` inputs). No `.qml` files are discovered.

### `include/`

Headers under `include/` are scanned recursively and are candidates for Qt Widgets header MOC. Source files, `.ui`, `.qrc`, and `.qml` are not discovered here.

### `examples/`

Only the following forms are auto-discovered:

- `examples/<name>.<source-ext>` (single file)
- `examples/<name>/main.<source-ext>` (subdirectory)

Outputs are written to `target/<profile>/examples/<name>`. Nested files under `examples/<name>/` other than `main.*` are not scanned; use an explicit `[[example]]` entry to select them individually.

### `tests/`

Sources under `tests/` are scanned recursively, and each file stem becomes one test target. Outputs are written to `target/<profile>/tests/<stem>`. If multiple files in different directories share the same stem, the later one overwrites the target; keep test file names unique.

### `ui/` and `resources/`

`ui/` and `resources/` are scanned recursively, and `.ui` and `.qrc` files become Qt Widgets UIC/RCC generation inputs. `.qml` files are not scanned or compiled.

## Exclusion Rules

Discovery always ignores directories/components named:

- `target`
- `.git`
- `build`

In addition, `[build].exclude` accepts project-relative POSIX path globs.

- `*` matches zero or more characters other than `/`.
- `?` matches one character other than `/`.
- `**/` matches zero or more directory levels (`src/**/wip.cc` matches both `src/wip.cc` and `src/a/b/wip.cc`).
- A standalone or trailing `**` matches any string including `/`.
- A trailing `/` marks a directory prefix and matches that directory and everything below it (wildcards such as `src/gen*/` are supported).
- Patterns without a trailing `/` match the entire project-relative path (`build` does not match `src/builder.cc`).
- Patterns and paths normalize `\` to `/` and remove repeated `/`, `.`, and leading `./`. Empty patterns and `.` are ignored.

## Output Overview

```text
target/<profile>/
  build.ninja
  compile_commands.json
  .build_state
  obj/<package>/...
  lib<name>.a / lib<name>.so
  <bin-name>
  examples/<name>
  tests/<name>
  pkgconfig/<lib-name>.pc
  qt/moc/
  qt/moc_inline/<source_flat_id>/<included>
  qt/ui/
  qt/rcc/
```

See [Build Outputs](../reference/build-outputs.md) for details.
