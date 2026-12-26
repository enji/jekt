# Projects and Builds

Jekt discovers sources and targets from directory conventions. Place `Jekt.toml` at the project root.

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

Discovery always ignores directories/components named `target`, `.git`, and `build`.

In addition, `[build].exclude` accepts project-relative POSIX path globs.

- `*` matches zero or more characters other than `/`.
- `?` matches one character other than `/`.
- `**/` matches zero or more directory levels (`src/**/wip.cc` matches both `src/wip.cc` and `src/a/b/wip.cc`).
- A standalone or trailing `**` matches any string including `/`.
- A trailing `/` marks a directory prefix and matches that directory and everything below it (wildcards such as `src/gen*/` are supported).
- Patterns without a trailing `/` match the entire project-relative path (`build` does not match `src/builder.cc`).
- Patterns and paths normalize `\` to `/` and remove repeated `/`, `.`, and leading `./`. Empty patterns and `.` are ignored.

See [Jekt.toml Reference](../reference/manifest.md#build) for `[build]` fields.

## Profiles

`jekt build` / `run` / `test` / `generate` select a profile and separate outputs under `target/<profile>/`.

- The default is `dev`.
- Use `--profile <name>` to select an arbitrary profile.
- `--release` selects the `release` profile. If `--release` and `--profile` are both given, `--release` takes precedence.
- `jekt install` defaults to `release`.

Defaults when `[profile.<name>]` is absent:

- `release`: `opt-level = 3`, `debug = false`, `defines = ["NDEBUG"]`
- Any other profile: `opt-level = 0`, `debug = true`

When `[profile.<name>]` exists, omitted fields use their zero defaults. Omitting `opt-level` produces `-O0`.

## Flags and Defines

```toml
[profile.release]
opt-level = 3
debug = false

[profile.dev]
opt-level = 0
debug = true
sanitizers = ["address"]
```

- `opt-level`: integer or string (such as `"s"`, `"z"`), producing `-O<value>`.
- `debug = true`: adds `-g`.
- `sanitizers`: adds `-fsanitize=<value>` to both compilation and linking for each value.
- `strip = true`: adds `-Wl,--strip-all`.
- `rpath = true`: adds `-Wl,-rpath,$ORIGIN`. In the Ninja file `$` is escaped and emitted as `'-Wl,-rpath,$$ORIGIN'`.
- `defines`: adds each item as `-D<item>`.
- `cflags` / `cxxflags` / `ldflags`: append to the corresponding global flags.

`[build]` fields `werror` / `pedantic` / `cflags` / `cxxflags` / `ldflags` / `defines` / `include-dirs` also apply globally.

## LTO and `ar` Selection

```toml
[profile.release]
lto = "thin"
```

- `false`, `"off"`, `"false"`: disabled.
- `true`: `-flto`.
- `"thin"`: `-flto=thin` with Clang. With GCC or an undetermined compiler it falls back to `-flto` and prints `warning: lto = "thin" is not supported by GCC; falling back to -flto` to stderr.
- `"auto"`: `-flto` with Clang, `-flto=auto` with GCC or an undetermined compiler.
- Any other string: `-flto`.

When C and C++ use different compiler families, the link-time LTO flag is the shared `-flto`.

Archiver selection when LTO is enabled:

- An explicit `[toolchain].ar` has highest priority.
- Otherwise, Clang-family builds search `$PATH` for `llvm-ar` then `gcc-ar`; GCC-family builds search for `gcc-ar` then `llvm-ar`.
- If neither is found, `ar` is used.

## Toolchain Settings

```toml
[toolchain]
cc = "clang"
cxx = "clang++"
ar = "llvm-ar"
linker = "lld"
```

- `cc` precedence: CLI `--cc` > `[toolchain].cc` > environment `$CC` > `gcc`
- `cxx` precedence: CLI `--cxx` > `[toolchain].cxx` > environment `$CXX` > `g++`
- `linker`: a value starting with `-` is passed through as a linker flag; otherwise it becomes `-fuse-ld=<value>`.
- `ar`: as described in “LTO and `ar` Selection” above.

## Build Outputs

All build-related artifacts are placed under `target/` (except `Jekt.lock` at the project root and the root `compile_commands.json` symlink).

```text
target/<profile>/
  build.ninja                  # generated Ninja graph
  compile_commands.json        # output of ninja -t compdb
  .build_state                 # fingerprint for regeneration checks
  obj/<package>/...            # object files and .d dependency files
  lib<name>.a                  # static library (kind = "static")
  lib<name>.so                 # shared library (kind = "shared")
  <bin-name>                   # binary target
  examples/<name>              # example target
  tests/<name>                 # test target
  pkgconfig/<name>.pc          # .pc output for a library
  qt/moc/moc_<flat_id>.cc      # header MOC (not inlined)
  qt/moc_inline/<source_flat_id>/<included>
  qt/ui/ui_<stem>.h            # UIC output for .ui
  qt/rcc/qrc_<flat_id>.cc      # RCC output for .qrc
```

- The project-root `compile_commands.json` is a relative symlink to `target/<profile>/compile_commands.json` for the active profile.
- Object paths preserve the `src/`-relative structure. For example: `src/widget.cpp` -> `target/dev/obj/<package>/src/widget.o`.
- `<source_flat_id>` under `qt/moc_inline` is the source's project-relative path without extension, with `/`, `\`, and `-` replaced by `_`.
- Header MOC and QRC `<flat_id>` use the same transformation. `.ui` output uses only the stem (directories are not preserved).

## `compile_commands.json`

Jekt generates `compile_commands.json` with `ninja -f target/<profile>/build.ninja -t compdb c_compile cxx_compile`.

- Per-profile file: `target/<profile>/compile_commands.json`
- Project root: relative symlink `compile_commands.json` pointing to the file above

It is refreshed on regeneration, when the per-profile compdb is missing, or when the root symlink is missing. Tools such as clangd can consume the root `compile_commands.json` directly.

For Qt inline `.moc` and header-MOC inlining, source compilation edges receive `-I<source_moc_dir>`, so that flag appears in the compdb as well. Generated `.moc` files and inlined `moc_*.cpp` files are not emitted as independent compilation units.

## Fingerprinting and Regeneration

`target/<profile>/.build_state` stores a 16-hex-digit hash over:

- CLI-resolved profile, features, `no_default_features`, `--cc`, `--cxx`, and `--pkgconf`
- Per-project canonical paths, raw `Jekt.toml` text, and discovered file lists (`src_sources`, `bin_convention_sources`, `moc_headers`, `moc_header_includes`, `moc_inline`, `ui_files`, `qrc_files`, `example_sources`, `test_sources`)
- Workspace dependency trees (with canonical paths to avoid cycles)

`build.ninja` is regenerated when `--force` is passed, when it is missing, or when the hash changes. Even if `build.ninja` exists, the compdb is refreshed when `compile_commands.json` or the root symlink is missing. Changes to Qt macros in headers or to includes (`<stem>.moc` / `moc_<stem>.cpp`) in scanned sources also change the corresponding lists and trigger regeneration.

## Cleaning

`jekt clean` works only when `Jekt.toml` exists in the current directory.

- No arguments: remove the entire `target/` directory.
- `--release`: remove only `target/release/`.
- `--profile <NAME>`: remove only `target/<NAME>/`. Profile names that are empty, `.`, or contain `..`, `/`, or `\` are rejected.
- If the root `compile_commands.json` is a symlink whose target points inside the directory being cleaned, remove that symlink as well. Regular files and symlinks pointing elsewhere are preserved.
- `--dry-run` only prints `[dry-run] remove ...` without deleting anything.
- If there is nothing to remove, print `Nothing to clean` and exit with code 0.

`clean` does not update fingerprints, run Ninja, or regenerate `compile_commands.json`. It also leaves `Jekt.lock` unchanged.
