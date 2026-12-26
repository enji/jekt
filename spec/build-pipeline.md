# Jekt Build Pipeline

This document describes the behavior implemented across the `src/` modules for source discovery, exclusions, compilation/linking, flags, LTO, `pkgconf`, Qt, fingerprinting, regeneration, `compile_commands.json`, and target resolution. See [Manifest reference](manifest.md) for `Jekt.toml` fields and defaults.

## Directory conventions and extensions

Source extensions are matched case-sensitively:

- `C_EXTS`: `c`
- `CPP_EXTS`: `cpp`, `cc`, `cxx`, `c++`, `C`
- `SOURCE_EXTS`: `c`, `cpp`, `cc`, `cxx`, `c++`, `C`
- `HDR_EXTS`: `hpp`, `hh`, `hxx`, `h++`, `H`, `h`

Discovery conventions:

- `src/` is scanned recursively for sources and headers.
  - Direct children of `src/bin/` are convention binaries (`bin_convention_sources`), named by file stem.
  - Other `src/` sources are shared project sources (`src_sources`); `src/lib.*` enables a library target and `src/main.*` enables the default binary when no explicit `[[bin]]` exists.
  - Headers in `src/` are scanned for header MOC macros.
- `include/` is scanned recursively for headers for header MOC detection.
- `ui/` and `resources/` are scanned recursively for `.ui` and `.qrc`; `src/` is also scanned for `.ui`/`.qrc` files.
- `examples/` is scanned for direct source files `examples/<name>.<ext>` and directories `examples/<name>/main.<ext>`.
- `tests/` is scanned recursively; each source becomes a test target named by its file stem.
- Directories/components named `target`, `.git`, or `build` are ignored during scanning, in addition to `[build].exclude` matches.
- Generated layout under `target/<profile>/`:
  - Objects: `obj/<package>/...`
  - Library: `lib<name>.a` or `lib<name>.so`
  - Binaries: `<bin-name>`
  - Examples: `examples/<name>`
  - Tests: `tests/<name>`
  - `.pc` export: `pkgconfig/<lib-name>.pc`
  - Qt generated files: `qt/moc/`, `qt/moc_inline/<source_flat_id>/<included>`, `qt/ui/`, `qt/rcc/`

## Exclude matching

`[build].exclude` patterns match project-relative POSIX paths:

- Paths outside the project root are never excluded.
- Both paths and patterns are normalized: `\` becomes `/`, duplicate `/` is collapsed, and `.`/leading `./` segments are removed.
- Empty patterns and patterns that normalize to empty or `.` are ignored.
- Wildcards:
  - `*` matches zero or more non-`/` characters.
  - `?` matches exactly one non-`/` character.
  - `**/` matches zero or more path segments (`src/**/wip.cc` matches `src/wip.cc` and `src/a/b/wip.cc`).
  - Standalone or trailing `**` matches any characters including `/` (`src/**` matches descendants).
- A trailing `/` makes the pattern a directory-prefix match: it matches the directory itself and any descendant, including wildcarded directory prefixes such as `src/gen*/` matching `src/generated/a.cc`.
- Non-trailing patterns are anchored to the full relative path: `build` does not match `src/builder.cc`, and `src/gen` does not match `src/generated/a.cc`.
- The same matcher is used by `scan_project_files`, `discover_example_targets`, `compute_state_fingerprint`, and cache-hit fallbacks in `run()`. `WalkDir::filter_entry` pruning still occurs when a directory itself matches.

## Compilation and linking

Ninja rules emitted in the root build file:

- `c_compile`: `$cc -MMD -MF $out.d $cflags $includes $defines -c $in -o $out` with `depfile = $out.d`, `deps = gcc`.
- `cxx_compile`: `$cxx -MMD -MF $out.d $cxxflags $includes $defines -c $in -o $out` with `depfile = $out.d`, `deps = gcc`.
- `archive_static`: `rm -f $out && $ar rcs $out $in` on Unix; `$ar rcs $out $in` on Windows (`archive_static_command()`), because Windows Ninja executes rule commands directly via `CreateProcess` without a shell, so `&&` chaining is not interpreted. Caveat: `ar rcs` does not remove members whose object files were deleted, so incremental Windows builds can leave stale members in an existing static archive.
- `link_c`: `$cc $in -o $out $ldflags $libs`.
- `link_cxx`: `$cxx $in -o $out $ldflags $libs`.

Compiler selection and flags:

- `.c` sources use `c_compile` with `-std=<package.c-std>`; C++ sources and generated Qt `.cc` files use `cxx_compile` with `-std=<package.std>`.
- Common compile flags: `-Wall`, `-Wextra`, `-O<opt-level>`, then optional `-Wpedantic`, `-Werror`, debug `-g`, shared `-fPIC`, and `-fsanitize=<value>` entries.
- Global `cflags`/`cxxflags` combine the language standard, common flags, LTO flags, `[build]` flags, and profile flags.
- Global `ldflags` combines optional `-fuse-ld=<linker>`, sanitizer flags, LTO link flag, `-Wl,--strip-all`, raw `-Wl,-rpath,$ORIGIN`, `[build].ldflags`, and profile `ldflags`.
- Global `defines` combines active feature defines (`-DFEATURE_<NORM>=1`), `[build].defines`, and profile `defines`, deduplicated preserving order.
- Global `includes` combines project `include/` if present, project `src/` if present, `[build].include-dirs`, Qt `qt/ui` when Qt is active and `.ui` files exist, and `pkgconf` public/private cflags, deduplicated preserving order.
- `[[bin]]` can override/merge `cflags`, `cxxflags`, and `ldflags`; examples and tests use `dev_includes`/`dev_libs` (global includes/libs plus `[dev-dependencies]` flags); shared libraries link with `-shared` plus public/private libs; binaries link with static-resolved dependency libs.

Linker selection (`link_c` vs `link_cxx`):

- C++ linking is used when the target is C++, Qt tooling is active, or any C++ workspace dependency is involved.
- Pure C targets with no Qt and no C++ workspace dependencies use `link_c` to avoid linking `libstdc++`.

## Flag tokenization and quoting

### `split_shell_flags`

`pkgconf --cflags` and `--libs` output is tokenized by a minimal POSIX-style character state machine:

- Unquoted whitespace separates tokens; extra whitespace is ignored.
- Empty quoted tokens (`""` and `''`) produce empty tokens; adjacent segments concatenate (`-I"/a b"` -> `-I/a b`, `foo'bar baz'` -> `foobar baz`).
- Unquoted `\` escapes the next character literally; a trailing `\` is an error.
- Single quotes take characters literally until `'`; an unclosed `'` is an error.
- Double quotes preserve content until `"`; `\` escapes `"`, `\`, `$`, and `` ` ``; for other escaped characters both `\` and the character are retained. An unclosed `"` or trailing `\` is an error.
- No shell expansion (`$VAR`, globbing, command substitution) is performed.
- Tokenizer errors propagate out of `PkgConfResolver::query` and fail the command with a clear message.

### Ninja/shell emission

`format_ninja_shell_flags` emits each token via `quote_ninja_shell_arg` for Ninja plus the platform rule runner (`/bin/sh` on Unix; direct `CreateProcess` argument parsing on Windows):

- Plain tokens remain unquoted (for example `-O3`, `-Wall`, `-std=c++23`, `-I/usr/include`).
- Tokens are quoted if empty or if they contain whitespace, `'`, `"`, `\`, `$`, or shell metacharacters `` ` ; & | < > ( ) * ? # ~ ! `` (same trigger set on both platforms).
- Unix: POSIX single-quoting applies `'` -> `'\''` and then escapes `$` as `$$` for Ninja; spaces inside single quotes are not converted to Ninja `$ `.
- Windows: `quote_windows_arg` applies `CommandLineToArgvW` / MSVCRT double-quoting: the value is wrapped in `"..."`; consecutive `\` are buffered and emitted as `2*n + 1` backslashes before a literal `"`, `n` backslashes before any other character, and `2*n` backslashes before the closing `"`; single quotes `'` are literal characters; `$` is escaped as `$$` for Ninja; no `cmd.exe` `^` escaping is applied because Ninja runs rule commands directly via `CreateProcess`.
- Applied to all global and per-target `cflags`, `cxxflags`, `ldflags`, `includes`, `defines`, and `libs`, and to the `regenerate_ninja` argument list.
- Build-edge file paths use `escape_ninja` (`$` -> `$$`, space -> `$ `, `:` -> `$:`).
- `rpath = true` stores raw `-Wl,-rpath,$ORIGIN`; on Unix emission produces `'-Wl,-rpath,$$ORIGIN'`, which preserves literal `$ORIGIN` through Ninja and `/bin/sh` (the flag is omitted on Windows as ELF-only).

## LTO and toolchain selection

- `compiler_is_clang(bin)` executes `<bin> --version` and checks lowercased stdout+stderr for `clang`; it is only called when LTO is enabled.
- `find_in_path(name)` searches `$PATH` in Rust, checks `is_file()` plus the Unix execute bit (`mode & 0o111`) via `PermissionsExt`, and returns the resolved executable path. No external `which` is used.
- `LtoSetting`:
  - `false`, `"off"`, `"false"`: no LTO flag.
  - `true`: `-flto`.
  - `"thin"`: Clang -> `-flto=thin`; GCC/unknown -> `-flto` plus one stderr line `warning: lto = "thin" is not supported by GCC; falling back to -flto`.
  - `"auto"`: Clang -> `-flto`; GCC/unknown -> `-flto=auto`.
  - Other strings: `-flto`.
- C and C++ compile flags are selected independently. The linker flag uses the common flag when they match, or plain `-flto` when they differ.
- Active profile is resolved before archive-tool selection. Archive tool priority:
  1. Explicit `[toolchain].ar`.
  2. When LTO is enabled: `llvm-ar` first when either compiler is Clang, otherwise `gcc-ar` first; the other is tried second; first executable found on `$PATH` wins.
  3. `ar` fallback (also used whenever LTO is disabled).

## pkgconf resolution and `.pc` export

- `PkgConfResolver` uses `--pkgconf` (default `pkgconf`) and prepends generated project/workspace `pkgconfig/` directories to `PKG_CONFIG_PATH`, keeping any existing environment value.
- For `pkgconf = true` dependencies:
  - Query targets are `modules` if non-empty, otherwise the dependency key.
  - Version requirements are translated to clauses and checked with `pkgconf --exists --print-errors "<target> <clause>"`.
  - Flags are read with `pkgconf --cflags <targets>` and `pkgconf --libs [--static] <targets>`, then tokenized with `split_shell_flags`.
  - Explicit dependency `cflags`/`libs` are appended after `pkgconf` output.
- For `pkgconf = false`, no query is run; explicit `cflags` and `libs` are returned.
- Public and private dependency flags contribute to project compilation; binary links use statically resolved public/private dependency flags; dev dependencies contribute only to example/test flags.
- Library projects with `export-pc = true` write `target/<profile>/pkgconfig/<lib-base-name>.pc`:
  - `Requires:` lists active public `pkgconf` dependencies; `Requires.private:` lists active private `pkgconf` dependencies, including translated version clauses.
  - `Cflags:` includes `-I<project>/include` when present plus manual cflags from public `pkgconf = false` dependencies.
  - `Libs:` includes `-L<target-dir> -l<lib-base-name>` for static/shared library outputs plus manual libs from public `pkgconf = false` dependencies.
  - Non-`pkgconf` dependencies are omitted from `Requires`.
- Workspace dependencies:
  - `[workspace-dependencies]` entries with `path` are recursively generated into subninjas and added as public dependencies under the entry key; their library outputs become order-only dependencies.
  - Recursive generation tracks the canonical active `workspace_stack` for cycle detection (error chain includes the cycle; stack pops on both success and error).
  - A canonical `workspace_cache` returns already-generated projects for diamond graphs; `included_subninjas` prevents duplicate `subninja` lines.

## Qt integration

- Enabled via `[qt]` or auto-detected from dependency names starting with `Qt5`/`Qt6`.
- Tool discovery (`resolve_qt_toolchain`):
  - Reads `libexecdir`, `host_bins`, and `bindir` from `pkgconf --variable=<var> Qt<ver>Core`.
  - Checks candidate directories with `is_executable_file`.
  - Falls back to pure-Rust `$PATH` lookup for `<tool>-qt<ver>`, then `<tool>`.
  - Resolves absolute executable paths for `moc`, `uic`, and `rcc`; no external `which`.
- Rules:
  - `qt_moc_<prefix>`: `<moc> $defines $includes $in -o $out`.
  - `qt_uic_<prefix>`: `<uic> $in -o $out`.
  - `qt_rcc_<prefix>`: `<rcc> $in -o $out`.
- Lexer-based scanning (`src/qt.rs`):
  - `scan_cpp_source` skips `//` comments, `/* ... */` comments, double-quoted strings, char literals, and C++ raw string literals (`R"`, `u8R"`, `uR"`, `UR"`, `LR"`).
  - Raw prefixes require a non-identifier character immediately before the prefix; delimiters are 0..=16 chars before `(` excluding whitespace, `\`, and `)`. Raw contents are blanked with spaces (preserving newlines) in both `include_code` and `macro_code`; malformed or unterminated raw strings degrade safely without panicking or looping.
  - `contains_qt_macro` reads a file, runs `scan_cpp_source`, and uses `has_qt_macro_in_code` to match exact identifiers `Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE`, and `Q_NAMESPACE_EXPORT`. This rejects substring, comment, string, and raw-string false positives; `#if 0` / `#ifdef` guards remain unevaluated.
  - `moc_headers` is sorted and deduplicated after scanning.
- Header MOC:
  - Headers under `src/` and `include/` with a Qt macro become `moc_headers`.
  - Each non-inlined header generates `target/<profile>/qt/moc/moc_<flat_id>.cc`, compiled to `target/<profile>/obj/<package>/qt_moc/moc_<flat_id>.o` and linked via extra Qt objects.
- UIC/RCC:
  - `.ui` files generate `target/<profile>/qt/ui/ui_<stem>.h`; that directory is added to `-I` when Qt and UI files exist.
  - `.qrc` files generate `target/<profile>/qt/rcc/qrc_<flat_id>.cc` and compile to `target/<profile>/obj/<package>/qt_rcc/qrc_<flat_id>.o`.
  - Generated UI headers are attached to affected compile edges as order-only deps `|| ui_*.h`; generated header MOC/RCC compile edges also use that order dependency.
- Source-local inline `.moc` includes:
  - Scans non-header C++ sources under `src/` (including `src/bin/*` and `src/main.*`), `examples/` (`examples/<name>.<ext>` and `examples/<name>/main.<ext>`), and `tests/` (recursive `test_sources`) with ignore/exclude filters applied. Explicit `[[bin]]` sources outside `src/` and non-`main` nested files under `examples/<name>/` are not scanned; `.c` files are excluded.
  - Detects quoted `#include "<stem>.moc"` (optional whitespace after `#` and around `include`) where `<stem>` matches the source file stem. Registers an inline entry only when both a recognized Qt macro and the matching include are present; entries are sorted and deduplicated by source path in `ProjectFiles.moc_inline`.
  - When Qt tools are active, emits a `qt_moc` edge from the source itself to `target/<profile>/qt/moc_inline/<source_flat_id>/<stem>.moc`. No standalone compile edge or `.o` is emitted for the generated `.moc`.
  - Source compile edges receive implicit deps `| <moc_out>` (sorted/deduped through `format_compile_deps`) strictly before order-only UI deps `|| <ui_headers>`, plus one deduplicated per-source `-I<source_moc_dir>` override. `src_sources`/binaries merge into `includes`; `examples/` and `tests/` merge into `dev_includes`; global `includes`/`dev_includes` stay clean.
- Header-MOC inlining (`#include "<optional_dir>/moc_<stem>.cpp"`):
  - `detect_header_moc_includes` accepts quoted `"..."` only (angle brackets ignored), normalizes `\` to `/`, collapses `.`/`..` safely, rejects paths escaping the project root or containing empty segments, and accepts only final filenames matching `moc_<non-empty-stem>.cpp` (rejecting `moc_.cpp`, `my_moc_foo.cpp`, `moc_foo.cc`). Returned includes are sorted and deduplicated.
  - `plan_header_moc_inlines` resolves each include against sorted/deduped `moc_headers`: path-qualified includes try `<includer_dir>/<dir>/<stem>`, `src/<dir>/<stem>`, `include/<dir>/<stem>`, and project-root `<dir>/<stem>`; unqualified includes prefer a same-directory match, then fall back to matching header stems across all `moc_headers`.
  - Error diagnostics: ambiguity when 2+ headers match (listing candidates), duplicate header MOC include across distinct shared `src/` sources (naming header and both sources), and ownership errors for binary entries (`bin_entry_set`, covering explicit `[[bin]]`, default `src/main.*`, and direct `src/bin/*` convention binaries), `examples/`, or `tests/` sources. Path matching uses consistent relative/canonical normalization; nested shared sources such as `src/bin/sub/*.cpp` that are not in `bin_entry_set` are allowed, while actual binary entries (including explicit `[[bin]]` under `src/bin/sub/*`) remain rejected.
  - Non-fatal warnings: when no `moc_headers` match exists but a matching non-Qt-macro header file exists under `src/` or `include/`, Jekt prints a warning and leaves the include to the compiler. If no matching header exists at all, the include is silently passed through to the compiler.
  - For resolved headers, standalone `moc_<flat_id>.cc` generation and `extra_qt_objs` inclusion are suppressed. Each assignment emits `build target/<profile>/qt/moc_inline/<source_flat_id>/<included>: qt_moc_<prefix> <header>`; the owning source compile edge receives sorted/deduped implicit `|` deps for all assigned outputs (and `|| ui_*` when applicable) plus one deduplicated `-I<source_moc_dir>` override. Inlined `moc_*.cpp` files are omitted from `compile_commands.json` as standalone translation units while their `-I` path is present on the including source entry.
- Current `qt_moc` limitations: no `-std`, no MOC depfiles, no per-header `-I`, and `dev-dependencies` include flags are not passed to `qt_moc`. Generated header MOC files include the header itself, so headers should use `#pragma once` or an include guard to avoid redefinition in a TU that also includes the header directly.

## State, regeneration, compile_commands, and targets

### `.build_state` fingerprinting

`target/<profile>/.build_state` stores a 16-hex-digit `DefaultHasher` fingerprint over:

- CLI-resolved profile, features, `no_default_features`, `--cc`, `--cxx`, and `--pkgconf`.
- Recursively per project: canonical project path, raw `Jekt.toml` text, and discovered file lists (`src_sources`, `bin_convention_sources`, `moc_headers`, `moc_header_includes`, `moc_inline`, `ui_files`, `qrc_files`, `example_sources`, `test_sources`).
- Workspace dependency trees recursively (with a canonical `visited` set to avoid cycles).

`build.ninja` is regenerated when `--force` is passed, `build.ninja` is missing, or the current fingerprint differs from `.build_state`. Adding/removing a Qt macro in a header (changing `moc_headers`) or `#include "<stem>.moc"` / `#include "moc_<stem>.cpp"` in a scanned source (changing `moc_inline` or `moc_header_includes`) triggers regeneration even when the source path list is unchanged.

### `regenerate_ninja` rule

The root build graph emits a generator rule whose command forwards the resolved configuration:

```text
$self_exe generate --profile '<profile>' --force --pkgconf '<bin>'
  [--features '<a,b,...>'] [--no-default-features]
  [--cc '<cc>'] [--cxx '<cxx>']
```

Arguments are quoted with `quote_ninja_shell_arg` and `$` is escaped as `$$` for Ninja: POSIX single-quoted on Unix (`--profile 'dev'`) and `CommandLineToArgvW` double-quoted on Windows (`--profile "dev"`, with `'` treated as a literal character). The rule has `generator = 1`, takes `Jekt.toml` as input, and outputs `build.ninja`.

### `compile_commands.json`

- `sync_compile_commands` runs `ninja -f <target>/build.ninja -t compdb c_compile cxx_compile`.
- The JSON output is written to `target/<profile>/compile_commands.json`.
- The project-root `compile_commands.json` is a relative symlink to `target/<profile>/compile_commands.json` on Unix; on Windows it is a byte copy (see [Windows MSYS2 UCRT64 support](windows-msys2.md)).
- Refresh occurs when regeneration happened, the profile compdb is missing, or the root symlink is missing.
- Inline `.moc` files and header-inlined `moc_*.cpp` files are included by source compile edges, so `compile_commands.json` carries per-source `-I` overrides on those entries and contains no compile entry for the generated `.moc` / inlined `moc_*.cpp`; non-inlined header-generated MOC `.cc` files continue to appear as normal `cxx_compile` entries.

### Unified target resolution and cache-hit behavior

- `resolve_bin_targets`: starts with explicit `[[bin]]`; if none, auto-adds `src/main.*` as `[package].name`; always appends direct `src/bin/*` convention binaries.
- `resolve_example_targets`: combines auto-discovered examples with explicit `[[example]]` entries (explicit overrides by name).
- `resolve_test_targets`: combines `tests/**/*` stem targets with explicit `[[test]]` entries (explicit overrides by name).
- Generation and `need_regen == false` fallbacks in `run()` share these resolvers, preserving `default-run`, `src/bin/*`, explicit examples, and explicit tests.
- Default `jekt build` targets are the library and binaries; examples and tests are excluded. Empty default target sets emit `build all: phony` and `default all`.
- `jekt run` selects `--example`, `--bin`, `default-run`, or the first available binary; `jekt test` builds and runs all resolved tests; `jekt build --example`/`--examples` builds selected examples.

## Installation (`jekt install`)

- **Profile and build flow:** `jekt install` defaults to the `release` profile (`--release`/`--profile` override it). Non-dry-run installs run the normal fingerprint/regeneration, `compile_commands.json` sync, and Ninja build flow, building only the selected binary when `--bin` is given or default Ninja targets otherwise; header-only projects build the existing `all` phony cleanly before install.
- **Prefix and staging:** `--prefix <PATH>` wins (relative paths are made absolute against the current directory without requiring existence); otherwise the prefix is `$HOME/.jekt` (missing or empty `HOME` is an error). `--destdir <PATH>` wins over a non-empty `DESTDIR` environment variable. `join_destdir` strips root/leading `/` from the prefix before prepending the destdir, so `destdir=/tmp/stage` + `prefix=/usr/local` installs under `/tmp/stage/usr/local`.
- **Destination layout and permissions:**
  - Binaries: `target/<profile>/<name>` -> `<stage_prefix>/bin/<name>` (`0o755`).
  - Static library: `lib<lib_base_name>.a` -> `<stage_prefix>/lib/lib<lib_base_name>.a` (`0o644`).
  - Shared library: `lib<lib_base_name>.so` -> `<stage_prefix>/lib/lib<lib_base_name>.so` (`0o755`).
  - Header-only libraries install no archive/shared library.
  - Public headers: when the project has a library target and `include/` exists, regular files under `include/` (respecting `[build].exclude` globs and ignoring `.git`/`target`/`build`) are copied to `<stage_prefix>/include/<rel>` (`0o644`).
  - `.pc` files: when the project has a library target and `export-pc = true`, write `<stage_prefix>/lib/pkgconfig/<lib_base_name>.pc` (`0o644`). Examples, tests, and workspace dependencies are not installed.
- **Installed `.pc` rewriting:** The installed file uses the un-staged `prefix=<prefix>`, `libdir=${prefix}/lib`, and `includedir=${prefix}/include`. `Cflags` includes `-I${includedir}` when `include/` exists plus manual cflags from active public `pkgconf = false` deps; `Libs` includes `-L${libdir} -l<lib_base_name>` only for `static`/`shared` plus manual libs. `Requires`/`Requires.private` include only active `pkgconf` deps (`use_pkgconf`); the build-tree `.pc` writer shares the same rendering helper and remains unchanged.
- **`--bin`:** installs only the named binary and skips libraries, headers, and `.pc` files; an unknown name returns a clear `Binary target '<name>' not found` error. If no binaries and no library target exist, install returns a clear error.
- **`--dry-run`:** bypasses fingerprinting, `build.ninja`/`.build_state`/`compile_commands.json` generation, Ninja, and all filesystem writes; it prints `[dry-run]` planned lines for each binary/library/header/`.pc` action.
- **`PATH` warning:** after installing at least one binary, when no destdir is used and not in dry-run mode, `<prefix>/bin` is checked against `PATH` (lexical comparison with canonical-path fallback); if absent, stderr prints: `warning: <prefix>/bin is not in PATH; add it to run installed binaries directly (e.g. export PATH="<prefix>/bin:$PATH")`.
- **Out of scope:** no recursive workspace install and no `rpath` rewriting/`ldconfig`; uninstall is plan-based without install-manifest tracking.

## Cleaning (`jekt clean`)

- **Project requirement:** `Jekt.toml` must exist in the current directory; otherwise clean fails without touching an unrelated `target/`.
- **Targets:** no profile flags remove the entire `target/` directory; `--release` removes only `target/release/`; `--profile <NAME>` removes only `target/<NAME>/`. Profile names are rejected when empty, `.`, or containing `/`, `\`, or `..`.
- **Root `compile_commands.json`:** checked via `fs::symlink_metadata`; only symlinks whose target resolves inside the cleaned directory (relative targets resolved against the link parent, absolute targets under `target/...`, lexical `.`/`..` normalization) are removed. Regular files and symlinks pointing elsewhere are preserved.
- **Modes:** `--dry-run` prints `[dry-run] remove ...` without deleting; already-absent targets print `Nothing to clean` and exit 0. Clean never runs fingerprinting, Ninja, or `compile_commands.json` generation.

## Uninstallation (`jekt uninstall`)

- **Shared planning:** install and uninstall share `InstallPlan` / `plan_install_targets` to derive binary destinations, the optional library destination, public header destinations (respecting `[build].exclude`), and the optional `.pc` path. Uninstall has no build-profile/compiler/feature/pkgconf flags and never runs Ninja, pkgconf, fingerprinting, or `build.ninja` generation.
- **Prefix/staging:** `--prefix` (relative paths made absolute against cwd) or `$HOME/.jekt` with missing/empty `HOME` as an error; `--destdir` wins over a non-empty `DESTDIR`; `join_destdir` strips prefix root/leading `/` before staging.
- **Removal:** removes each planned existing destination file idempotently (missing files are skipped), printing removed paths or `Nothing to uninstall` when none exist. `--bin <NAME>` targets only that binary (skipping library/headers/`.pc`) and errors if the name is unknown; projects with neither binaries nor a lib target error clearly.
- **`--dry-run`:** prints `[dry-run] remove ...` only for existing planned files and deletes nothing.
- **Header pruning:** after removing planned headers, empty parent directories strictly inside `<stage_prefix>/include` are pruned bottom-up; `<stage_prefix>/include`, `bin/`, `lib/`, `lib/pkgconfig/`, and the stage prefix itself are never removed.
- **Tracking limit:** uninstall has no install manifest, so headers removed from the source tree or binaries renamed/deleted since an earlier install are not discovered or removed.

## Read-Only Package Queries (`pkg-list`, `pkg-search`, `pkg-info`)

- **Binary lookup order:** explicit non-empty `--pkgconf <BIN>` wins; otherwise a readable, parseable local `Jekt.toml` with non-empty `[toolchain].pkgconf` is used; otherwise `pkgconf`. Missing or invalid `Jekt.toml` is ignored, so all three commands work outside a Jekt project.
- **`--with-path`:** repeatable directory options are prepended before inherited `PKG_CONFIG_PATH` entries using `std::env::join_paths` (empty segments skipped); the child `pkgconf` receives the combined variable via `Command::env`, and the parent process environment is never mutated.
- **`pkg-list`:** runs a single `pkgconf --list-all` (no per-package `--modversion` calls). Blank lines are skipped; each line is split on the first ASCII whitespace run into name and trimmed description; duplicate names keep the first non-empty description, and output is sorted ascending by name. `--names-only` prints one name per line; otherwise names are aligned with two spaces before non-empty descriptions, or printed bare when the description is empty. Zero packages prints nothing and exits 0.
- **`pkg-search`:** uses the same sorted/deduplicated list with case-insensitive substring matching against name or description. Empty/whitespace-only queries fail with a clear error. Zero matches print `No packages matching '<query>'` to stderr, nothing to stdout, and exit 0. `--names-only` shares the list formatting.
- **`pkg-info`:** validates a non-empty name, checks presence via `--modversion <name>` first (errors include pkgconf stderr), then queries `--cflags`, `--libs` (with `--static` when requested), `--print-requires`, and `--print-requires-private`. `--path <name>` is best-effort and falls back to omitting `Path`; description is best-effort from `--list-all` (list failure omits it rather than failing info). Output shows `Name`, `Version`, optional `Description`/`Path`, `Cflags`/`Libs` (`(none)` when blank), and comma-joined `Requires`/`Requires.private` (`(none)` when empty). Descriptions are shown as returned by `--list-all`; some pkgconf versions include a `name - ` prefix.
- **Read-only guarantee:** these commands never require `Jekt.toml`, run fingerprinting, generate `build.ninja`/`compile_commands.json`, invoke Ninja, or write to disk.

## Manifest Package Editing (`pkg-add`, `pkg-remove`)

- **Contract and TOML preservation:** `.pc` / `pkgconf` is the only dependency contract; no CMake/Meson/manual-flag shortcuts are added, and `pkgconf = false` entries remain hand-edited. Edits use `toml_edit`, preserving comments, blank lines, and unrelated ordering; special names such as `gtk+-3.0` and `libfoo.2` become single-quoted keys (`'gtk+-3.0'`) rather than dotted tables.
- **Spec parsing (`pkg-add`):** `<NAME>` or `<NAME>@<REQ>` splits on the first `@`; empty names, whitespace in names, and empty requirements after `@` are rejected. Explicit `<REQ>` is validated against `translate_version_req` and kept verbatim; without `--no-verify`, package presence is checked with `--modversion` and the detected version is printed.
- **Auto version and non-SemVer handling:** without `@<REQ>`, `pkgconf --modversion` is queried (`--pkgconf` -> valid `[toolchain].pkgconf` -> `pkgconf`, with `--with-path` prepended to `PKG_CONFIG_PATH`). Dotted numeric/SemVer-like versions (`11.0.2`, `6.8`, `3.0p1`, `1.2.3-rc1`) write `>= <version>`; epoch/date or otherwise unsupported forms (`1:1.2.3`, `20240501`, whitespace) fall back to the unconstrained representation `""` (and omit `version` in optional detail tables) with a stderr warning showing the raw version. `"*"` is not unconstrained (`translate_version_req` emits `= *`).
- **Tables and conflicts:** `pkg-add` targets `[dependencies]`, `[dev-dependencies]`, or `[private-dependencies]`; `--optional` is supported (`DepDetail.optional`) and writes a detail table (`{ optional = true }` plus `version` when constrained). Same-table unchanged keys print `Already up to date`; changed keys update in place and print `Updated`; a key in another dependency table is an error naming that table and suggesting `jekt pkg-remove` (see exact message in code).
- **Workspace path (`--path <DIR>`):** requires an existing directory with a valid `Jekt.toml` (otherwise errors that `pkg-add --path` accepts `.pc`-exporting Jekt projects only and suggests `PKG_CONFIG_PATH` / `--with-path` for standalone `.pc` dirs); rejects self-dependency, missing library target, `export-pc = false`, name mismatch against the target `.pc`/package name, and combination with `--dev`/`--private`/`--optional`/`@<REQ>`. Writes a clean forward-slash relative path as `{ path = "../..." }` under `[workspace-dependencies]`; transitive workspace cycles are caught by build-time generation.
- **Qt modules:** `Qt5<Module>`/`Qt6<Module>` (uppercase module start, ASCII alphanumeric rest) still add the dependency but warn on stderr with a `[qt]` snippet (`moc`/`uic`/`rcc`), or warn about duplication if `[qt]` already configures that version/module. `pkg-remove` never mutates `[qt]`; removing a Qt name absent from dependency tables fails with a hint pointing to `[qt].modules` when it matches configured modules.
- **Removal (`pkg-remove`, alias `pkg-rm`):** `--dev`/`--private`/`--workspace` scope to one table; without flags all four dependency tables are inspected and every matching key is removed and reported. Missing requested names fail atomically before writing; a table header is pruned only when it becomes completely empty.
- **`--dry-run`:** both commands print `[dry-run]` planned additions/updates/removals (and prune lines for removals) without modifying `Jekt.toml`; neither command runs fingerprinting, Ninja, `build.ninja`, or `compile_commands.json` sync.

## Lockfile (`Jekt.lock`, Stage 1)

- **Schema and rendering:** `version = 1` followed by sorted `[[package]]` blocks with `name`, `source` (`pkgconf` or `workspace`), raw `version` (for example `6.8`, `1:1.2.3`, `20240501`), workspace-only relative `path`, and sorted, deduplicated, operator-stripped direct `requires`. Stage 1 does not record `pc_path`, SHA-256 hashes, `cflags`/`libs`, or `Requires.private`, does not transitively crawl system `pkgconf` `Requires`, and excludes manual `pkgconf = false` dependencies. Serialization uses a deterministic hand-written TOML renderer with string escaping; parsing reuses the existing `toml`/`serde` crates (zero new dependencies). Unknown schema versions, workspace entries without `path`, and `pkgconf` entries with `path` are rejected with clear errors.
- **Collection:** active `[dependencies]`, `[private-dependencies]`, `[dev-dependencies]`, and feature-activated optional dependencies are collected for the lockfile. `resolve_active_dependency_maps` covers `[dependencies]` and `[private-dependencies]` (with feature activation) and is reused by `ninja`, `install`, and `lockfile`; `collect_lockfile` independently parses `manifest.dev_dependencies` and includes `[dev-dependencies]` unconditionally across `generate`, `build`, `run`, and `test`. Workspace dependencies are collected recursively from their `Jekt.toml` `package.version`, relative path from the root project, and active dependencies; cycles are guarded by a canonical visited set. `pkgconf` dependencies query raw `--modversion` and direct `--print-requires`; workspace entries never query `pkgconf`, so locking works before a workspace library has built or emitted `.pc`.
- **Unqueryable packages:** `collect_lockfile` returns `LockCollection { lockfile, unqueryable }`; query failures are recorded as `UnqueryableDep` entries sorted by name, with no stderr side effects during collection. `unqueryable_action` applies mode-specific handling:
  - `--update-lock`: fails non-zero listing every unqueryable dependency without creating or overwriting `Jekt.lock`.
  - `--locked`: fails non-zero before diffing, `build.ninja` generation, or Ninja whenever any active dependency is unqueryable, both when `Jekt.lock` is missing and when it exists (preventing misleading `-` removal diffs and catching newly added unqueryable dependencies).
  - `Default` with missing `Jekt.lock`: warns on stderr and exits `0` without writing an incomplete `Jekt.lock`.
  - `Default` with existing `Jekt.lock`: warns on stderr with unqueryable details, then shows any drift diff (explaining why omitted entries appear as removals), leaves existing bytes untouched, and exits `0`.
- **Modes and execution order:** lock sync runs in `generate`, `build`, `test`, and `run` before fingerprint regeneration and before writing `build.ninja` or invoking Ninja, so explicit lock checks also run on warm-cache builds. `Default` creates a missing lockfile, compares an existing one, prints a stderr warning diff on drift, and continues without overwriting; `--locked` fails when the lockfile is missing or differs, including before `build.ninja`/Ninja; `--update-lock` writes when missing or different and skips rewriting byte-identical files.
- **Incremental edits:** when `Jekt.lock` exists, verified `pkg-add` inserts/updates the package entry (raw resolved version plus direct requires, or workspace target version, relative path, and dependency names for `--path`); `pkg-remove` / `pkg-rm` removes deleted names and canonicalizes the file. `--dry-run` leaves the lockfile untouched, `--no-verify` skips the update and prints a note when a lockfile exists, and `pkg-add` never creates a lockfile. An unparseable existing lockfile prints a warning and is preserved rather than failing the `Jekt.toml` edit.
- **Untouched commands:** `clean`, `install`, `uninstall`, `pkg-list`, `pkg-search`, and `pkg-info` do not read or modify `Jekt.lock`.
