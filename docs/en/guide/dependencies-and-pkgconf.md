# Dependencies and pkgconf

Jekt uses `.pc` files and `pkgconf` as the dependency-resolution contract. Dependencies are declared in four tables in `Jekt.toml`.

- `[dependencies]`: public dependencies. Reflected in compilation/linking and in `.pc` `Requires`.
- `[private-dependencies]`: private dependencies. Reflected in compilation/linking and in `.pc` `Requires.private`.
- `[dev-dependencies]`: dependencies for tests and examples (`examples/`, `tests/`). Resolved with static link flags and not exported in `.pc`.
- `[workspace-dependencies]`: dependencies on local Jekt projects with a `path`.

## Declaring Dependencies

Use either a simple version string or a detailed table.

```toml
[dependencies]
zlib = ">= 1.2"
fmt = { version = ">= 11.0", modules = ["fmt"] }
manual = { pkgconf = false, cflags = ["-DMANUAL=1"], libs = ["-lm"] }

[private-dependencies]
internal = "^2.0"

[dev-dependencies]
gtest = ">= 1.14"
```

The main fields of a detailed dependency table are:

- `version`: version requirement. Omitting it or using an empty string means unconstrained.
- `modules`: array of module names queried from `pkgconf`. If empty, the dependency key is used.
- `optional`: when `true`, the dependency remains disabled until enabled explicitly from `[features]`.
- `pkgconf`: when `false`, Jekt does not call `pkgconf` and uses only `cflags` / `libs`. This is for manually managed dependencies.
- `cflags` / `libs`: flags appended after `pkgconf` output (the only flags when `pkgconf = false`).
- `path`: relative path used by `[workspace-dependencies]`.

## Interpreting Version Requirements

Requirements are parsed as comma-separated clauses.

- `^1.2.3`: expands to `>= 1.2.3` and `< 2.0.0`. When the major version is 0, it becomes `>= 0.x.y` and `< 0.(y+1).0`.
- `>=`, `<=`, `>`, `<`, `=`: used directly as the comparison operator.
- Any other string: treated as `= <value>`. `"*"` is not special-cased and becomes `= *`.
- An empty string (or an omitted `version` in a detailed table) means no constraint.

Each clause is validated with `pkgconf --exists --print-errors "<target> <clause>"`.

## Features and Optional Dependencies

`[features]` maps feature names to string arrays.

```toml
[features]
default = ["extra"]
extra = ["zlib"]

[dependencies]
zlib = { version = ">= 1.2", optional = true }
```

- `default` is enabled automatically unless `--no-default-features` is passed.
- On the CLI, use comma-separated values such as `--features a,b`.
- Each item of an enabled feature expands as another feature if `[features]` contains a key with that name; otherwise it enables the same-named optional dependency in `[dependencies]` / `[private-dependencies]`.
- Each active feature defines `-DFEATURE_<normalized-name>=1`, where alphanumeric characters are uppercased and other characters become `_`.

## Workspace Dependencies

```toml
[workspace-dependencies]
mylib = { path = "../mylib" }
```

Entries with a `path` are generated recursively and included as `subninja` files. The workspace library output is an order-only dependency, and the key name is added as a public dependency. Cycles are errors, while diamond dependencies are cached. Entries without `path` are ignored.

## pkgconf Lookup and Flag Collection

- Build commands choose the `pkgconf` executable via `--pkgconf <BIN>` (default `pkgconf`).
- Read-only `pkg-*` commands resolve it in this order: `--pkgconf` -> valid `[toolchain].pkgconf` in a local `Jekt.toml` -> `pkgconf`.
- `--with-path <DIR>` is repeatable and prepends directories before inherited `PKG_CONFIG_PATH`. It changes only the child process environment, never the parent process.
- After version checks, Jekt collects flags with `--cflags` and `--libs [--static]` and tokenizes them with a shell-like tokenizer.
- Dependencies with `pkgconf = false` are never queried; their declared `cflags` / `libs` are used verbatim.

## Package Query Commands

```bash
jekt pkg-list
jekt pkg-list --names-only
jekt pkg-search zlib
jekt pkg-info zlib
jekt pkg-info zlib --static
jekt pkg-info zlib --with-path /usr/local/lib/pkgconfig --pkgconf pkgconf
```

- `pkg-list`: runs `pkgconf --list-all` once and lists packages in ascending name order with duplicates removed. `--names-only` prints just the names.
- `pkg-search <QUERY>`: case-insensitive substring search over names and descriptions. Empty or whitespace-only queries error; zero matches print `No packages matching '<query>'` to stderr and exit with code 0.
- `pkg-info <NAME>`: shows version, description, `.pc` path, Cflags, Libs, Requires, and Requires.private. `--static` retrieves Libs for static linking. Description and path are omitted if unavailable.
- All three commands work without `Jekt.toml` and never rewrite build artifacts or `Jekt.lock`.

## Dependency Editing Commands

```bash
jekt pkg-add fmt
jekt pkg-add 'fmt@>= 11.0'
jekt pkg-add libfoo --dev
jekt pkg-add libprivate --private
jekt pkg-add optdep --optional
jekt pkg-add --path ../mylib
jekt pkg-add foo --no-verify
jekt pkg-add foo --dry-run
jekt pkg-remove fmt
jekt pkg-rm fmt libfoo
```

- `pkg-add` / `pkg-remove` edit `Jekt.toml` with `toml_edit` while preserving comments, blank lines, and ordering. `pkg-remove` has the visible alias `pkg-rm`.
- In `<NAME>@<REQ>`, only the first `@` is treated as a separator. An empty name, whitespace in the name, or an empty requirement after `@` is an error.
- Without `@`, Jekt displays the version detected by `pkgconf --modversion`. Dotted numeric versions are stored as `>= <version>`. Epoch forms (`1:1.2.3`) and date forms (`20240501`) produce the unconstrained value `""` with a warning.
- If the same table already contains an identical entry, Jekt prints `Already up to date`; if the content changes, it prints `Updated`. A key with the same name in another dependency table errors and suggests `pkg-remove`.
- `--optional` writes `{ optional = true }`. `--dev`, `--private`, and `--path` are mutually exclusive.
- `--path <DIR>` is only for local Jekt projects that export `.pc`. It requires `<DIR>/Jekt.toml`, a library target with `export-pc` enabled, rejects self-dependencies, and cannot be combined with `@<REQ>` / `--dev` / `--private` / `--optional`. On success it writes `{ path = "../..." }` under `[workspace-dependencies]`. For plain `.pc` directories, use `PKG_CONFIG_PATH` or `--with-path`.
- `--no-verify` skips the `pkgconf` existence check. `--dry-run` only prints the planned changes.
- Adding a `Qt5<Module>` / `Qt6<Module>` name (for example `Qt6Widgets`) warns on stderr with a `[qt]` configuration example. Jekt never modifies `[qt]` automatically. Qt Quick / QML modules are not special-cased beyond this warning.
- `pkg-remove` can scope to one table with `--dev` / `--private` / `--workspace`; without a flag it removes from all four dependency tables. Missing names error before writing, and empty table headers are removed.

> **Note:** `.pc` / `pkgconf` is the only dependency contract. Jekt does not provide dedicated flags for CMake or Meson, or an interactive editor for manual `cflags` / `libs`. Edit `pkgconf = false` entries directly in `Jekt.toml`.
