# CLI Reference

All subcommands use the form `jekt <subcommand>`. Run `jekt --help` for an overview and `jekt <subcommand> --help` for each subcommand's options.

## Common Build Options

Available on `build`, `run`, `test`, `generate`, and `install`.

| Flag | Notes |
|---|---|
| `--release` | Select the `release` profile (takes precedence over `--profile`). |
| `--profile <NAME>` | Profile to use (default `dev` for builds; `release` for `install`). |
| `--features <a,b>` | Comma-separated features to enable. |
| `--no-default-features` | Disable the `default` feature. |
| `--force` | Force regeneration of `build.ninja` and `compile_commands.json`. |
| `--pkgconf <BIN>` | `pkgconf` executable (default: `pkgconf`). |
| `--cc <BIN>` | C compiler (overrides `[toolchain].cc` and `$CC`). |
| `--cxx <BIN>` | C++ compiler (overrides `[toolchain].cxx` and `$CXX`). |

### Lockfile Options

Available only on `build`, `run`, `test`, and `generate` (not on `install`).

- `--locked`: error if `Jekt.lock` is missing or out of date
- `--update-lock`: update `Jekt.lock` as needed

`--locked` and `--update-lock` cannot be combined.

## Project Creation

### `jekt new <NAME> [scaffold options]`

Creates a new directory and project. The positional argument is both the directory name and the package name.

- `--template <TPL>` / `-t <TPL>`: `bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, `mixed`
- `--lib`: library template (mutually exclusive with `--header-only`)
- `--header-only`: header-only library (mutually exclusive with `--lib`)
- `--qt`: enable Qt Widgets application configuration
- `--c`: pure C project
- `--std <STD>`: C++ standard (default: `c++23`)
- `--c-std <STD>`: C standard (default: `c17`)

### `jekt init [--name <NAME>] [--force] [scaffold options]`

Initializes the current directory. If `--name` is omitted, the directory name is used. `--force` allows overwriting existing files. Scaffold options are the same as for `jekt new`.

## Build and Run

### `jekt build [common options] [lock options] [--example <NAME> | --examples]`

Builds libraries and binaries by default. `--example <NAME>` builds only the specified example, and `--examples` builds all examples (the two are mutually exclusive).

### `jekt run [common options] [lock options] [--bin <NAME> | --example <NAME>] [-- <args>...]`

Builds and runs a target. `--bin` and `--example` are mutually exclusive. Arguments after `--` are passed to the executed binary. If no target is specified, Jekt uses `default-run` or falls back to the first available binary.

### `jekt test [common options] [lock options]`

Builds and runs all auto-discovered tests under `tests/` plus explicit `[[test]]` entries.

### `jekt generate [common options] [lock options]`

Generates `build.ninja` and `compile_commands.json` without compiling with Ninja.

## Install, Clean, and Remove

### `jekt install [common options] [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`

The default profile is `release`.

- `--prefix <PATH>`: install prefix (default: `$HOME/.jekt`; relative paths resolve against cwd)
- `--destdir <PATH>`: staging directory (takes precedence over `DESTDIR`)
- `--bin <NAME>`: install only the named binary
- `--dry-run`: print the plan without building, generating, or writing

See [Install and Packaging](../guide/install-and-packaging.md) for destinations and uninstall behavior.

### `jekt clean [--release | --profile <NAME>] [--dry-run]`

Runs only in the current directory when `Jekt.toml` exists.

- No flag: remove the entire `target/` directory
- `--release`: remove only `target/release/`
- `--profile <NAME>`: remove only `target/<NAME>/` (mutually exclusive with `--release`)
- `--dry-run`: print planned removals only

Profile names are rejected if empty, `.`, or containing `..`, `/`, or `\`; names such as `v1.0` are allowed. Jekt also removes the root `compile_commands.json` symlink only when it points inside the directory being cleaned.

### `jekt uninstall [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`

Removes only existing files from the current project's install plan. Prefix/staging resolution matches `install`; there are no profile or build flags. `--bin` limits removal to the named binary. `--dry-run` performs no deletion.

## Package Queries (Read-Only)

All three commands work without `Jekt.toml` and never write files.

### `jekt pkg-list [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`

Lists packages known to `pkgconf` in ascending name order. `--with-path` is repeatable.

### `jekt pkg-search <QUERY> [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`

Case-insensitive substring search over names and descriptions. Empty or whitespace-only queries error. Zero matches print a notice to stderr and exit with code 0.

### `jekt pkg-info <NAME> [--pkgconf <BIN>] [--with-path <DIR>]... [--static]`

Shows version, description, `.pc` path, Cflags, Libs, Requires, and Requires.private. `--static` retrieves Libs for static linking.

## Dependency Editing

### `jekt pkg-add [<NAME>[@<REQ>]] [--path <DIR>] [--dev | --private] [--optional] [--pkgconf <BIN>] [--with-path <DIR>]... [--no-verify] [--dry-run]`

Adds or updates a dependency in `Jekt.toml`.

- `--dev`: add to `[dev-dependencies]` (mutually exclusive with `--private` and `--path`)
- `--private`: add to `[private-dependencies]` (mutually exclusive with `--dev` and `--path`)
- `--optional`: write as an optional dependency (mutually exclusive with `--path`)
- `--path <DIR>`: add a local `.pc`-exporting Jekt project to `[workspace-dependencies]`
- `--pkgconf <BIN>`: `pkgconf` executable to use
- `--with-path <DIR>`: additional `pkgconf` search path (repeatable)
- `--no-verify`: skip the `pkgconf` existence check
- `--dry-run`: print the plan only

`--path` cannot be combined with `@<REQ>`, `--dev`, `--private`, or `--optional`. `pkg-add` updates `Jekt.lock` only when the lockfile already exists and verification is enabled. See [Dependencies](../guide/dependencies.md#dependency-editing-commands) for details.

### `jekt pkg-remove <NAME>... [--dev | --private | --workspace] [--dry-run]`

Removes one or more dependency names.

- No flag: remove from all four dependency tables
- `--dev`: only `[dev-dependencies]`
- `--private`: only `[private-dependencies]`
- `--workspace`: only `[workspace-dependencies]`
- `--dry-run`: print the plan only

The three section flags are mutually exclusive. Unknown names error before writing, and empty table headers are removed. The visible alias is `pkg-rm` (there is no `jekt rm`).

## Examples

```bash
jekt new myapp
jekt new mylib --lib
jekt init --name mylib --template c-lib
jekt build --release --features foo,bar
jekt build --example basic
jekt run --bin tool -- --flag value
jekt generate --locked
jekt test --locked
jekt install --prefix /usr/local --destdir /tmp/stage
jekt clean --profile dev --dry-run
jekt uninstall --prefix /usr/local --bin tool
jekt pkg-add 'fmt@>= 11.0' --dev
jekt pkg-remove fmt libfoo
jekt pkg-search zlib --with-path /usr/local/lib/pkgconfig
```
