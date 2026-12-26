# Windows MSYS2 UCRT64 Support Specification

- **Status:** Draft (targeted for `v0.2.0`; do not treat as implemented in `v0.1.0`)
- **Scope:** Running `jekt` from an MSYS2 **UCRT64** environment on Windows, building C/C++ binaries, static libraries, and Qt 6 Widgets projects with the MinGW-w64 UCRT toolchain.
- **Non-goals:** MSVC C++ ABI support, `vcpkg`, Qt WebEngine, Qt Quick / QML, automatic DLL bundling (`windeployqt`), `[lib] kind = "shared"` support in `v0.2.0`, and native non-MSYS2 shells as a first-class environment.

## 1. Environment and Toolchain Assumptions

- CI verification target: GitHub Actions `windows-latest` with `msys2/setup-msys2` (`msystem: UCRT64`, `update: true`, `path-type: inherit`) and Bash steps (`shell: msys2 {0}`).
- The UCRT64 `bin` directory (`/ucrt64/bin`) must precede other toolchains on `PATH`.
- Rust is installed with `rustup` as `stable-x86_64-pc-windows-gnu` (GNU ABI, matching MinGW-w64 UCRT64) with `rustfmt` and `clippy`. Cargo commands require no `--target` override in this job.
- Required MSYS2 UCRT64 packages: `mingw-w64-ucrt-x86_64-gcc`, `mingw-w64-ucrt-x86_64-ninja`, `mingw-w64-ucrt-x86_64-pkgconf`, `mingw-w64-ucrt-x86_64-qt6-base`.
- Qt 5 is **not** installed or tested on Windows CI for `v0.2.0`; Qt 5 tests must skip cleanly when Qt 5 tools are absent.
- Tool lookup:
  - `jekt` resolves executables (`moc`, `uic`, `rcc`, `gcc-ar`, `llvm-ar`, etc.) by trying the bare name and, on Windows, `<name>.exe` (via `std::env::consts::EXE_EXTENSION` / `EXE_SUFFIX`).
  - `find_in_path` accepts both `/` and `\` separators and `Path::is_absolute()` when a lookup name is a path.
  - Qt tool discovery checks `Qt<major>Core.pc` variables (`libexecdir`, `host_bins`, `bindir`) and then `PATH` (`<tool>-qt<major>`, `<tool>`), each with `.exe` fallback on Windows.

## 2. Paths, Escaping, and `compile_commands.json`

- `fs::canonicalize` results on Windows may carry verbatim prefixes (`\\?\C:\...`, `\\?\UNC\server\share`) and backslashes. Paths written into `build.ninja` and `.pc` files must normalize these to forward-slash paths without the verbatim prefix.
- Ninja escaping (`escape_ninja`) must escape `$` as `$$`, space as `$ `, and `:` as `$:` (drive-letter colons in `C:/...`), and use `/` separators.
- `PKG_CONFIG_PATH` is joined with `std::env::join_paths` (platform list separator), never a hardcoded `:`.
- `.pc` files written by `generate`/`install` emit normalized forward-slash paths.
- **`compile_commands.json` policy:**
  - Unix: unchanged — the project-root `compile_commands.json` is a symlink to `target/<profile>/compile_commands.json`.
  - Windows: the project-root `compile_commands.json` is a **copy** of `target/<profile>/compile_commands.json` (no symlink privileges required).
  - `jekt clean` on Windows removes the root `compile_commands.json` only when it is a regular file whose bytes match the `compile_commands.json` inside the directory being cleaned (a hand-edited or foreign root file is preserved).
  - `jekt clean` on Unix keeps the existing symlink-target check.
- Regeneration re-syncs the root `compile_commands.json` on Windows when it is missing or no longer matches the active profile's file.

## 3. Executable and Library Naming

- Built binaries, examples, and tests use the platform executable suffix (`<name>.exe` on Windows, `<name>` on Unix) consistently in:
  - `build.ninja` outputs and default targets,
  - `jekt run` / `jekt test` execution targets,
  - cache-hit target resolution fallbacks,
  - `jekt install` / `jekt uninstall` planning and artifact lookup,
  - `jekt test --test <name>` matching (matches the logical stem, independent of `.exe`).
- Static libraries keep `lib<name>.a` on both Unix and MinGW.
- `[lib] kind = "shared"` on Windows returns an explicit unsupported error in `v0.2.0` instead of emitting `.so` or a partial DLL layout. MinGW DLL naming and import libraries are deferred.

## 4. Compiler and Linker Flags

- `-Wl,-rpath,$ORIGIN` is ELF-only and is omitted on Windows.
- `-fPIC` is omitted on Windows for both Qt and shared-library paths.
- `-Wl,--strip-all` is kept on Windows (MinGW `ld` supports it; verify on CI).
- `-fsanitize=...` is left unchanged in code; sanitizers are generally unsupported by MinGW and are documented as a limitation rather than gated automatically.
- LTO/`ar` selection uses the existing `select_ar_tool` logic; `find_in_path` with `.exe` support must find `gcc-ar.exe` / `llvm-ar.exe` when present, otherwise it falls back to `ar.exe`.

## 5. Home, Config, and User-Facing Paths

- `jekt install` / `jekt uninstall` default prefix remains `$HOME/.jekt`; no `USERPROFILE` or `APPDATA` fallback is added in `v0.2.0`.
- User config discovery remains `--config` > absolute `$XDG_CONFIG_HOME/jekt/config.toml` > `$HOME/.config/jekt/config.toml`; no `APPDATA` fallback and no `~\` expansion in `v0.2.0`.
- Inside an MSYS2 Bash shell, `HOME` is set and behaves as expected. Outside MSYS2 shells (for example native PowerShell or `cmd.exe`), pass `--prefix <PATH>` to `install`/`uninstall` and `--config <PATH>` to `new`/`init`.
- `[[new.files]].executable` is a no-op on Windows (Unix mode bits do not apply).

## 6. Known Gaps and Verification Checkpoints

The following items are verified by the first live `windows-msys2-ucrt64` CI run and are intentionally **not** pre-emptively rewritten:

- **`pkgconf` path format:** whether MSYS2 `pkgconf` reports `/ucrt64/...` (POSIX) or `C:/msys64/ucrt64/...` (Windows) paths for `Qt6Core` variables, and that `jekt` resolves Qt tools from either form.
- **`ninja` command execution:** whether UCRT64 `ninja` runs commands through `sh.exe` (MSYS2) or `cmd.exe`; specifically `archive_static` (`rm -f`) and POSIX single-quote escaping emitted by `regenerate_ninja` (`--profile 'dev'`). Any failure here gets a targeted follow-up commit rather than an unverified rewrite.
- **`-Wl,--strip-all`** with MinGW `ld`.
- **Qt 6 packaging:** whether `mingw-w64-ucrt-x86_64-qt6-base` provides `moc.exe` / `uic.exe` / `rcc.exe` in the paths reported by `pkgconf --variable=libexecdir/bindir Qt6Core` and ships `Qt6Core.pc` / `Qt6Widgets.pc` / `Qt6Test.pc`.
- **Test gating:** shell-script fake-tool tests and Unix-symlink-only checks are gated with `#[cfg(unix)]`; live tests using real `pkgconf` / `ninja` / `gcc` / Qt 6 remain enabled on Windows.
