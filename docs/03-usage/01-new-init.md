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
