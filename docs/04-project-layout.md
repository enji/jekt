# Project Layout and Outputs

Jekt uses a convention-based layout similar to Cargo, keeping `Jekt.toml` small at the cost of fewer custom directory layouts.

## Source Layout

```text
my-project/
├── Jekt.toml
├── Jekt.lock
├── compile_commands.json   # symlink to the active profile
├── src/
├── include/
│   └── my_project/
├── examples/
├── tests/
└── target/
    ├── dev/
    └── release/
```

| Path | Purpose |
| --- | --- |
| `Jekt.toml` | Project manifest (Cargo equivalent: `Cargo.toml`). See [Manifest Reference](05-manifest.md). |
| `Jekt.lock` | Lockfile recording resolved `pkgconf` and workspace dependencies (Cargo equivalent: `Cargo.lock`). |
| `src/` | Entry points and implementation files for binaries and libraries. |
| `include/` | Public headers (typically under `include/<name>/`). |
| `examples/` | Standalone example targets built with `--examples` / `--example` or run with `run --example`. |
| `tests/` | Test targets built and executed by `jekt test` (optionally filtered with `--test <NAME>`). |
| `target/` | Generated Ninja files, compilation databases, intermediate artifacts, and built binaries/libraries. |
| `compile_commands.json` | Symlink pointing to the active profile's compilation database for editor/LSP tooling. |

- **Source extensions:** C++ templates use `.cc` and `.hh`; pure C and mixed templates also use C sources/headers. User configuration (`config.toml`) can change the `src/main.<ext>` extension and add extra initial files (`[[new.files]]`); see [`new` / `init`](03-usage/01-new-init.md#user-configuration-configtoml).
- **Exclusions:** Discovery always ignores components named `target`, `.git`, and `build`. `[build].exclude` adds project-relative POSIX globs:
  - `*` matches zero or more characters other than `/`; `?` matches one such character.
  - `**/` matches zero or more directory levels; a standalone or trailing `**` matches any string including `/`.
  - A trailing `/` matches a directory prefix and everything below it (`src/gen*/`).
  - Patterns without a trailing `/` match the whole project-relative path (`build` does not match `src/builder.cc`).
  - `\` is normalized to `/`; repeated `/`, `.`, and leading `./` are removed; empty patterns and `.` are ignored.
- **Qt Widgets assets:** Header `moc`, inline `.moc`, `.ui`, and `.qrc` rules are covered in [Qt Widgets Integration](06-qt-widgets.md).

## Build Outputs

Each profile builds into its own directory under `target/<profile>/`, with the generated Ninja file at `target/<profile>/build.ninja`.

- **`dev` (default):** Used by `generate`, `build`, `run`, and `test` unless `--release` or `--profile <PROFILE>` is given (analogous to Cargo's `target/debug/`).
- **`release`:** Used with `--release`, and by default for `jekt install` regardless of the chosen `--prefix`.
- **Custom profiles:** Created under `target/<profile>/` when selected via `--profile <PROFILE>`.

Key behaviors:

- **Generated files:** Each active profile directory holds `build.ninja`, `compile_commands.json`, `.build_state`, compiled artifacts, and (for exportable libraries) generated `pkgconfig/<name>.pc` metadata. Workspace dependencies are included as `subninja` entries without duplicating diamond dependencies.
- **`compile_commands.json` symlink:** Updating or switching profiles refreshes the root symlink. If you replace it with a regular file, `jekt clean` leaves that regular file untouched (see [`test` / `clean`](03-usage/03-test-clean.md)).
- **State fingerprinting:** Jekt caches project state (including inline and header `moc` graphs) so unchanged warm caches skip regeneration. Pass `--force` to regenerate unconditionally (see [`generate` / `build` / `run`](03-usage/02-generate-build-run.md)).

## Lockfile (`Jekt.lock`)

`Jekt.lock` records resolved `pkgconf` dependencies and workspace path dependencies in a deterministic sorted order. Manual dependencies are omitted from the lockfile.

| Command / Mode | Behavior with `Jekt.lock` |
| --- | --- |
| Default `generate` / `build` / `run` / `test` / `install` | Creates or updates `Jekt.lock` when dependencies are queryable. If a dependency cannot be queried, skips creation (or warns and keeps an existing lockfile). |
| `--locked` | Fails before generation/build/install if `Jekt.lock` is missing, out of date (`.pc` drift), or contains unqueryable dependencies. |
| `--update-lock` | Refreshes `Jekt.lock` to match current `.pc` metadata; fails without writing if a dependency cannot be queried. |
| `install --dry-run` | Leaves `Jekt.lock` untouched; with `--locked`, validates it read-only without writing. |
| `pkg-add` / `pkg-remove` | Keep an existing `Jekt.lock` in sync (see [`pkg-add` / `pkg-remove`](03-usage/05-pkg-add-remove.md)). |
| Read-only commands, `clean`, and `uninstall` | Leave `Jekt.lock` untouched. |

Workspace dependencies are locked before their first build.

## Install Layout and Downstream Usage

Running `jekt install` populates `<PREFIX>` (default: `$HOME/.jekt`, optionally staged under `--destdir`; see [`install` / `uninstall`](03-usage/06-install-uninstall.md)):

| Subdirectory | Installed artifacts |
| --- | --- |
| `<PREFIX>/bin/` | Built binary targets |
| `<PREFIX>/lib/` | Built library archives |
| `<PREFIX>/include/` | Public project headers |
| `<PREFIX>/lib/pkgconfig/` | Generated `<name>.pc` file (when `.pc` export is enabled, including header-only libraries) |

- **`.pc` export rules:** Library and hybrid projects generate and install a `.pc` file by default. Binary-only projects produce no `.pc` file. Setting `export-pc = false` under `[lib]` disables `.pc` generation, installation, and workspace path consumption.
- **Header-only libraries:** Installed headers and `.pc` metadata work without a compiled archive; the `.pc` file still goes to `<PREFIX>/lib/pkgconfig/<name>.pc`.
- **Uninstall hygiene:** `jekt uninstall` removes installed artifacts and empty header subdirectories while keeping the base directory skeleton and any unrelated files in non-empty subdirectories.

To consume an installed library from another Jekt project or `pkgconf`, add its `pkgconfig` directory to `PKG_CONFIG_PATH`:

```sh
export PKG_CONFIG_PATH="$HOME/.jekt/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
```
