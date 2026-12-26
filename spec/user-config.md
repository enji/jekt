
# User Configuration Specification (`config.toml`)

- **Status:** Draft (targeted for `v0.2.0`; do not treat as implemented in `v0.1.0`)
- **Scope:** User-level defaults for `jekt new` and `jekt init` (`$XDG_CONFIG_HOME/jekt/config.toml`)
- **Non-goals:** Per-project manifest overrides (`Jekt.toml`), arbitrary shell hooks, or network downloads.

## 1. Config File Discovery & CLI Flags

### Lookup Precedence

1. `--config <PATH>` (explicit CLI path; **must exist and be readable**, otherwise error).
2. `$XDG_CONFIG_HOME/jekt/config.toml`, **only if** `XDG_CONFIG_HOME` is set, non-empty, and an absolute path (per the XDG Base Directory Specification).
3. `$HOME/.config/jekt/config.toml`, if `HOME` is set and non-empty.
4. No user config (use built-in defaults silently).

If `--no-user-config` is passed, steps 2–3 are skipped entirely.

### CLI Additions (`jekt new` and `jekt init`)

| Flag | Behavior |
| --- | --- |
| `--config <PATH>` | Load user config from `<PATH>` instead of the default XDG path. Conflicts with `--no-user-config`. |
| `--no-user-config` | Ignore user configuration files. Conflicts with `--config`. |
| `--test-framework <NAME>` | Override `[new].test_framework` for this scaffold run. |

### Parse & Validation Policy

- Format: TOML.
- Unknown tables or keys **must** be rejected (`#[serde(deny_unknown_fields)]`) so typos fail loudly.
- A missing default config file (steps 2–3) is not an error.
- An invalid or unreadable config file (including a missing `--config <PATH>`) **must** abort before creating or modifying any target project files.
- **No shell expansion:** `~/` expansion for paths inside `config.toml` must be implemented directly using `$HOME` (never via a shell).

## 2. Schema Overview

```toml
[new]
test_framework = "doctest" # "none" | "doctest" | "catch2" | "gtest" | "qt-test"

[new.main]
extension = "cc"            # optional; optional single leading '.' stripped
# content = '''...'''       # mutually exclusive with `source`
# source = "templates/main.cc"
interpolate = false         # default false; opt-in literal {{name}} replacement
# templates = ["bin"]       # valid: bin, c-bin, mixed, qt6-app, qt5-app

# Optional per-template overrides (same keys as [new.main] except `templates`)
[new.main.c-bin]
# extension = "c"
# content = '''...'''

[new.main.qt6-app]
# extension = "cc"

[[new.files]]
path = ".clang-format"
content = '''
BasedOnStyle: LLVM
IndentWidth: 2
ColumnLimit: 100
'''

[[new.files]]
path = "AGENTS.md"
source = "templates/AGENTS.md" # relative to config.toml's directory, ~/, or absolute
# templates = ["bin", "lib", "qt6-app"] # omitted = all 10 templates
# executable = false                    # default false
# when_exists = "error"                 # "error" | "skip"
# interpolate = false                   # default false
```

Valid template names (matching `src/scaffold.rs` as of `v0.1.0`):

- **Main-bearing C++ templates:** `bin`, `mixed`, `qt6-app`, `qt5-app`
- **Main-bearing C template:** `c-bin`
- **Library-only templates (no `main` file):** `lib`, `header-only`, `c-lib`, `qt6-lib`, `qt5-lib`

## 3. `[new.main]` — Main File Extension and Content

### Fields

| Key | Type | Required | Default | Notes |
| --- | --- | --- | --- | --- |
| `extension` | string | no | template default | Single leading `.` accepted and stripped. Reject empty strings, path separators (`/`, `\`), whitespace, `..`, or extra dots. Must be in the language's supported source extensions verified against `src/scanner.rs` (case-sensitive): C: `c`; C++: `cpp`, `cc`, `cxx`, `c++`, `C`. |
| `content` | string | no | — | Inline UTF-8 content for `src/main.<ext>`. Mutually exclusive with `source`. |
| `source` | string | no | — | Path to a regular file supplying `src/main.<ext>`. Relative paths resolve against **the directory containing `config.toml`** (not `cwd`). Leading `~/` expands to `$HOME`. Mutually exclusive with `content`. |
| `interpolate` | bool | no | `false` | When `true`, replace literal `{{name}}` with the resolved project name (UTF-8 required). When `false`, copy raw bytes verbatim so `${{ ... }}` and brace syntax are untouched. |
| `templates` | array of strings | no | see scoping table | Only valid on top-level `[new.main]`. Must be a subset of main-bearing templates (`bin`, `c-bin`, `mixed`, `qt6-app`, `qt5-app`); reject library-only templates with a validation error. |

### Default Scoping When `templates` Is Omitted

| Setting in `[new.main]` | Applies to | Rationale |
| --- | --- | --- |
| `extension` (C++ ext, e.g. `"cc"`) | `bin`, `mixed`, `qt6-app`, `qt5-app` | On `c-bin`, emit a warning to `stderr` and keep `.c`. |
| `extension` (`"c"`) | `c-bin` | On C++ main templates, emit a warning to `stderr` and keep the template's default extension. |
| `content` / `source` | `bin` only | Avoids accidentally overwriting `QApplication` (`qt6-app`/`qt5-app`), `mixed`, or C (`c-bin`) entry files with a generic console snippet. |

If `templates` **is** explicitly provided, both `extension` and `content`/`source` apply to that list; a language-extension mismatch inside an explicit `templates` list is a validation error.

### Per-Template Overrides (`[new.main.<template>]`)

- Allowed sub-table names: `bin`, `c-bin`, `mixed`, `qt6-app`, `qt5-app` (unknown names and library-only names are validation errors).
- Supports `extension`, `content`, `source`, `interpolate` (cannot contain `templates`).
- Field-level precedence: `[new.main.<template>]` overrides `[new.main]`, which overrides built-in template defaults.
- Setting `content` in `[new.main.<template>]` overrides a `source` inherited from `[new.main]`, and vice versa (mutual exclusivity applies within each table and resolves cleanly to the override's chosen input).
- An explicit language-extension mismatch inside a per-template sub-table (e.g., `extension = "cc"` under `[new.main.c-bin]`, or `extension = "c"` under `[new.main.bin]`) is a validation error.

### Template & `init` Behavior

- On library-only templates (`lib`, `header-only`, `c-lib`, `qt6-lib`, `qt5-lib`), `[new.main]` is silently ignored.
- On `jekt init`, if any `src/main.*` already exists in the destination directory, keep `init` non-destructive: do not overwrite or rename it, and emit an informational notice if `[new.main]` was skipped.
- Built-in template output for `src/main.<ext>` must keep `std::cout` by default (do not switch the built-in default to `std::println`/`<print>` for broader toolchain compatibility); users opting into `std::println` can set `[new.main].content` or `source`.

## 4. `[[new.files]]` — Extra Initial Files

### Fields

| Key | Type | Required | Default | Notes |
| --- | --- | --- | --- | --- |
| `path` | string | yes | — | Destination path relative to the new project root. Normalized with POSIX `/` separators. |
| `content` | string | one of | — | Inline UTF-8 file content. Mutually exclusive with `source`. |
| `source` | string | one of | — | Source file path (relative to `config.toml`'s directory, `~/...`, or absolute). Must resolve to a regular file (symlinks followed to target; reject directories/special files). Mutually exclusive with `content`. |
| `templates` | array of strings | no | all 10 templates | Restricts emission to listed template names (validated against the 10 known templates). |
| `executable` | bool | no | `false` | On Unix, sets executable permission bits on the written file (e.g., `0o755`). |
| `when_exists` | string | no | `"error"` (`new`) / `"skip"` (`init`) | Allowed values: `"error"`, `"skip"`. Controls collision handling with existing or built-in generated files. |
| `interpolate` | bool | no | `false` | When `true`, replace literal `{{name}}` with the project name (requires valid UTF-8). When `false`, preserve raw bytes (allows non-UTF-8/binary `source` files). |

### Path Safety & Collision Rules

1. Reject `path` if empty, absolute (leading `/` or Windows drive prefix), contains `..` or `\0`, ends with `/`, or targets `.git` or anything under `.git/`.
2. Reject duplicate normalized `path` entries within `[[new.files]]` that could both apply to the same template (or reject all duplicates unconditionally for simplicity).
3. Create missing parent directories under the project root automatically (e.g., `.github/workflows/ci.yml`).
4. Check collisions against all built-in scaffold outputs for the selected template — including `Jekt.toml`, the **resolved** `src/main.<ext>`, and generated test files:
   - `"error"`: abort before writing any files to the project directory.
   - `"skip"`: keep the existing / built-in file unchanged and print a brief notice to `stderr`.
5. Note: `interpolate` defaults to `false` to prevent collisions with GitHub Actions `${{ ... }}`, C++, and template-syntax files.

## 5. `[new].test_framework` — Default Test Suite Selection

### Precedence

```text
--test-framework <NAME> (CLI)  >  [new].test_framework (config.toml)  >  "none"
```

### Supported Values

| Value | Target Language | Status / Notes |
| --- | --- | --- |
| `"none"` | C / C++ | Built-in minimal test scaffold (current `v0.1.0` default). `qt6-app` and `qt5-app` emit no test file under `"none"`. |
| `"doctest"` | C++ | Generates a doctest entry under `tests/`. |
| `"catch2"` | C++ | Generates a Catch2 entry under `tests/`. |
| `"gtest"` | C++ | Generates a GoogleTest entry under `tests/`. |
| `"qt-test"` | C++ (Qt 5 / Qt 6) | Generates a `QTest` scaffold under `tests/`. |

Unknown framework names **must** fail validation with the list of valid names.

#### Finalized Wiring (v0.2.0)

- Deterministic: `new`/`init` never probe `pkgconf --exists` for test frameworks.
- Non-`"none"` frameworks add a single `[dev-dependencies]` entry with an unconstrained requirement (`""`), and print a one-line note to `stderr`:
  - `doctest` -> `doctest = ""` (source: `#define DOCTEST_CONFIG_IMPLEMENT_WITH_MAIN` + `#include <doctest/doctest.h>` + minimal `TEST_CASE`). Users on distros without `doctest.pc` can vendor `doctest.h` via `[[new.files]]` with `test_framework = "none"`.
  - `catch2` -> `catch2-with-main = ""` (Catch2 v3 splits `catch2` and `catch2-with-main`; source: `#include <catch2/catch_test_macros.hpp>` + minimal `TEST_CASE`).
  - `gtest` -> `gtest_main = ""` (source: `#include <gtest/gtest.h>` + minimal `TEST`; `gtest_main` pulls `gtest` via the `.pc` `Requires`).
  - `qt-test` -> `Qt6Test = ""` (`qt6-app` / `qt6-lib`) or `Qt5Test = ""` (`qt5-app` / `qt5-lib`). `Test` is **not** added to `[qt].modules`, so production binaries do not link `QtTest`. Source: `#include <QtTest/QtTest>`, a minimal `QObject` subclass with `Q_OBJECT` and `private slots:`, `QTEST_APPLESS_MAIN(...)`, and `#include "basic_test.moc"` (inline MOC under `tests/`).
- Compatible non-`"none"` frameworks emit `tests/basic_test.cc` (or the template's C test file name on C templates, which always fall back to `"none"`). On `qt6-app` / `qt5-app`, a compatible framework emits `tests/basic_test.cc`; `"none"` emits no test file.

### Language & Template Fallback Rules

- **C-only templates (`c-bin`, `c-lib`):** If a C++-only framework (`doctest`, `catch2`, `gtest`, `qt-test`) is active — whether from `[new].test_framework` or CLI `--test-framework` — **emit a warning to `stderr` and fall back to `"none"`** (the built-in minimal C test). Do not write C++ headers or syntax into a C template.
- **Non-Qt C++ templates (`bin`, `lib`, `header-only`, `mixed`):** If `qt-test` is selected, emit a warning to `stderr` and fall back to `"none"` (consistent with the C fallback), since those templates do not configure Qt `Test` modules.
- **`header-only` and `mixed`:** Eligible for `doctest`, `catch2`, and `gtest` because test targets compile as C++.
- On `jekt init`, do not overwrite existing files under `tests/`.

## 6. Atomicity & Error Handling

1. Resolve CLI flags and load/validate `config.toml`.
2. Resolve the active template, `[new.main]`, `test_framework` (including fallback warnings), and filtered `[[new.files]]`.
3. Read/validate all referenced `source` files (existence, regular file, UTF-8 when `interpolate = true`) and check all `path` safety and collision rules **in memory before touching the destination directory**.
4. Only after validation succeeds, write scaffold files (for `new`, avoid leaving a partial directory if an I/O error occurs mid-write).

## 7. Security Considerations

- Strictly declarative: no command execution, script hooks, or shell interpolation.
- Prevent path traversal outside the project root and writes into `.git/`.
- No network access.
- Only follow `source` paths configured by the user (local files); verify regular file type before reading.

## 8. Implementation Plan & Test Matrix

### Proposed Touchpoints

- **New module:** `src/user_config.rs` (`serde` + `toml` structs with `deny_unknown_fields`, XDG lookup, `~/` expansion, path/extension validation, resolution helpers).
- **CLI / wiring:** `src/cli.rs` (`--config`, `--no-user-config`, `--test-framework` on `new`/`init`), `src/main.rs`, `src/scaffold.rs`.
- **Audit before coding:** Verify exact supported C/C++ source extensions in `src/scanner.rs`, confirm `src/qt.rs` handles renamed `src/main.<ext>` on `qt6-app`/`qt5-app`, and check `src/scaffold.rs` for any hardcoded `src/main.cpp` assumptions.
  - Verified: C extensions are `c`; C++ extensions are `cpp`, `cc`, `cxx`, `c++`, `C` (case-sensitive). Built-in defaults are `main.cc` for `bin`, `mixed`, `qt6-app`, `qt5-app` and `main.c` for `c-bin`. `src/qt.rs` keys inline/header MOC on `file_stem()`/normalized paths and does not assume `main.cpp`.
- **Existing tests isolation:** Update `tests/scaffold_templates.rs` and `tests/section5_items.rs` to isolate user configuration (`--no-user-config` or an isolated `XDG_CONFIG_HOME` temp dir) so host user configs never affect CI or local test runs.
- **Unit test command:** `jekt` is a binary-only crate, so unit tests run with `cargo test --locked --bin jekt`.

### Required Tests

1. **Unit (`src/user_config.rs`):**
   - XDG resolution: absolute `XDG_CONFIG_HOME`, relative/empty `XDG_CONFIG_HOME` fallback to `$HOME/.config`, missing default file = no-op, missing `--config` = error, unknown key rejected. - `[[new.files]]`: `content`/`source` mutual exclusion, relative `source` anchored at config dir (not `cwd`), `~/` expansion, reject `..`/absolute/`.git/`/duplicates, `interpolate = false` preserves `${{ ... }}`, `interpolate = true` replaces `{{name}}`.
   - `[new.main]`: extension normalization (`.cc` -> `cc`), invalid extension rejection, default `content` scope = `["bin"]` only, global C++ extension on `c-bin` warns and keeps `.c`, per-template override precedence and mismatch rejection, library-only template silently ignored.
   - `test_framework`: CLI > config > `"none"`, unknown name rejected, C template fallback + warning for `doctest`/`catch2`/`gtest`/`qt-test`, non-Qt template fallback + warning for `qt-test`.
2. **Integration (`tests/user_config.rs`):**
   - `jekt new` with `--config` creates `[[new.files]]` (including nested dirs and `executable` bit on Unix) and applies `[new.main]` extension + content; generated project passes `jekt build` / `jekt run` where toolchain is present.
   - `jekt new -t qt6-app` is NOT broken by global `[new.main].content` (keeps Qt `QApplication` main).
   - `jekt new -t c-bin` with `test_framework = "doctest"` logs warning to `stderr`, falls back to minimal C test, and builds/runs cleanly.
   - `jekt init` respects `when_exists = "skip"` and does not overwrite existing `src/main.*` or `tests/*`.
   - `--no-user-config` ignores a populated `XDG_CONFIG_HOME/jekt/config.toml`; `--config` conflicts with `--no-user-config`.
   - Collision with `when_exists = "error"` leaves no partial project directory behind; a pre-existing empty destination directory is preserved on `new` failure.
   - `jekt new -t qt6-app` / `-t qt5-app` emit `tests/basic_test.cc` only when a non-`"none"` compatible framework is selected.

### Documentation Updates Upon Implementation

- `docs/03-usage/01-new-init.md` — document `--config`, `--no-user-config`, `--test-framework`, and user config summary.
- `docs/04-project-layout.md` — note configurable `src/main.<ext>` and extra `[[new.files]]`.
- `CHANGELOG.md` — record under `0.2.0`.
- `AGENTS.md` — add a single-line pointer referencing `spec/user-config.md`.
