# `new` / `init`

Create a new Jekt project in a new directory (`new`), or initialize one in an existing directory (`init`).

## Basic Usage

Create a new project (defaults to the `bin` template):

```sh
jekt new sample1
```

Select a template explicitly with `-t` / `--template`:

```sh
jekt new my-lib -t lib
jekt new my-app -t qt6-app
jekt new my-qt-lib -t qt6-lib
```

Initialize a project in the current directory:

```sh
jekt init
jekt init --name my-lib -t lib
```

## Arguments

### `<NAME>` (`new` only)

Project directory and package name.

## Options

Unless marked otherwise, options apply to both `jekt new` and `jekt init`.

### `--name <NAME>` (`init` only)

Sets the package name. Defaults to the current directory name.

### `--force` (`init` only)

Overwrites existing files if present.

### `-t, --template <TEMPLATE>`

Selects the project template to generate.

| Value | Description |
| --- | --- |
| `bin` | C++ executable project (default) |
| `lib` | C++ library project |
| `header-only` | Header-only C++ library project |
| `qt6-app` | Qt 6 Widgets C++ desktop application |
| `qt6-lib` | Qt 6 Widgets C++ static library with `.pc` export |
| `qt5-app` | Qt 5 Widgets C++ desktop application |
| `qt5-lib` | Qt 5 Widgets C++ static library with `.pc` export |
| `c-bin` | Pure C executable project |
| `c-lib` | Pure C library project |
| `mixed` | Mixed C and C++ project |

Qt Widgets templates set `[qt]` with `enabled = true`, an explicit `version` (`"6"` or `"5"`), and `modules = ["Widgets", "Gui", "Core"]`. See the [Qt Widgets guide](https://github.com/enji/jekt/blob/main/docs/06-qt-widgets.md) for details on `moc`, `uic`, and `rcc`.

### `--std <STD>`

Sets the C++ language standard (for example, `c++20`, `c++23`). Default: `c++23`.

### `--c-std <C_STD>`

Sets the C language standard (for example, `c11`, `c17`, `c23`). Default: `c17`.

### `--config <PATH>`

Loads user configuration from `<PATH>` instead of the default XDG path. The file must exist and be readable; a missing or invalid file aborts before any project files are created. Conflicts with `--no-user-config`.

### `--no-user-config`

Ignores user configuration files entirely. Conflicts with `--config`.

### `--test-framework <NAME>`

Overrides `[new].test_framework` for this scaffold run. Valid values: `none`, `doctest`, `catch2`, `gtest`, `qt-test`. Precedence: `--test-framework` > `[new].test_framework` > `"none"`.

## User Configuration (`config.toml`)

`jekt new` and `jekt init` read optional user defaults from the first existing source:

1. `--config <PATH>`
2. `$XDG_CONFIG_HOME/jekt/config.toml` (only when `XDG_CONFIG_HOME` is set, non-empty, and absolute)
3. `$HOME/.config/jekt/config.toml`
4. No user config (built-in defaults)

`--no-user-config` skips steps 2–3. A missing default file is silent; unknown tables/keys, invalid values, and unreadable `source` files abort before any files are written. `~/` in paths is expanded from `$HOME` without invoking a shell, and relative `source` paths resolve against the directory containing `config.toml` (not the current working directory).

### `[new.main]` — Main File Customization

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `extension` | string | template default | One optional leading `.` is stripped. Supported: C `c`; C++ `cpp`, `cc`, `cxx`, `c++`, `C` (case-sensitive). |
| `content` | string | — | Inline `src/main.<ext>` content; mutually exclusive with `source`. |
| `source` | string | — | Regular file supplying `src/main.<ext>`; relative to the config directory, `~/`, or absolute. |
| `interpolate` | bool | `false` | When `true`, replaces literal `{{name}}` with the project name (UTF-8 required). When `false`, bytes are copied verbatim. |
| `templates` | array | see scoping | Restricts to main-bearing templates (`bin`, `c-bin`, `mixed`, `qt6-app`, `qt5-app`). |

Without `templates`, `extension` applies to C++ main templates (`bin`, `mixed`, `qt6-app`, `qt5-app`) and warns while keeping `.c` on `c-bin`; content/source applies to `bin` only (so `qt6-app`/`qt5-app` keep `QApplication`). Explicit per-template tables (`[new.main.bin]`, `[new.main.c-bin]`, `[new.main.mixed]`, `[new.main.qt6-app]`, `[new.main.qt5-app]`) support `extension`, `content`, `source`, and `interpolate` and override `[new.main]`. Library-only templates silently ignore `[new.main]`.

On `jekt init`, if any `src/main.*` already exists it is preserved (with an informational notice when `[new.main]` was customized). `--force` enables overwriting.

### `[[new.files]]` — Extra Initial Files

| Key | Type | Default | Notes |
| --- | --- | --- | --- |
| `path` | string | required | Project-relative POSIX path; nested directories are created. Rejects absolute paths, `..`, `\0`, trailing `/`, and `.git`. |
| `content` | string | one of | Inline UTF-8 content; mutually exclusive with `source`. |
| `source` | string | one of | Regular file relative to the config directory, `~/`, or absolute. |
| `templates` | array | all 10 templates | Restricts emission to listed template names. |
| `executable` | bool | `false` | Sets executable permissions (e.g., `0o755`) on Unix. |
| `when_exists` | string | `error` (`new`) / `skip` (`init`) | `error` aborts before writing; `skip` keeps the existing or built-in file and prints a notice. |
| `interpolate` | bool | `false` | Replace literal `{{name}}` when `true`; raw bytes preserved when `false`. |

Duplicate paths, built-in scaffold collisions (including `Jekt.toml`, the resolved `src/main.<ext>`, and generated test files), and path-safety violations are rejected before the destination is touched. A failed `jekt new` removes only a directory it created; a pre-existing empty destination directory is preserved.

### `[new].test_framework`

| Value | Emits | `[dev-dependencies]` | Notes |
| --- | --- | --- | --- |
| `none` | Built-in minimal test (`qt6-app`/`qt5-app` emit none) | — | Default |
| `doctest` | `tests/basic_test.cc` (doctest) | `doctest = ""` | Users without `doctest.pc` can vendor `doctest.h` via `[[new.files]]` and set `test_framework = "none"`. |
| `catch2` | `tests/basic_test.cc` (Catch2) | `catch2-with-main = ""` | Catch2 v3 splits `catch2` and `catch2-with-main`. |
| `gtest` | `tests/basic_test.cc` (GoogleTest) | `gtest_main = ""` | Pulls `gtest` through `.pc` `Requires`. |
| `qt-test` | `tests/basic_test.cc` (`QTest`) | `Qt6Test = ""` or `Qt5Test = ""` | Qt templates only; `Test` is not added to `[qt].modules`, so production binaries do not link QtTest. |

A one-line note is printed to `stderr` describing the added `[dev-dependencies]` entry. C templates (`c-bin`, `c-lib`) warn and fall back to `none` for any C++ framework; non-Qt C++ templates (`bin`, `lib`, `header-only`, `mixed`) warn and fall back to `none` for `qt-test`. On `jekt init`, existing files under `tests/` are not overwritten.
