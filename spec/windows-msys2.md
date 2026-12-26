# Windows MSYS2 UCRT64 Support Specification

- **Status:** Draft (targeted for `v0.2.0`; do not treat as implemented in `v0.1.0`)
- **Scope:** Running `jekt` from an MSYS2 **UCRT64** environment on Windows, building C/C++ binaries, static libraries, and Qt 6 Widgets projects with the MinGW-w64 UCRT toolchain.
- **Non-goals:** MSVC C++ ABI support, `vcpkg`, Qt WebEngine, Qt Quick / QML, automatic DLL bundling (`windeployqt`), `[lib] kind = "shared"` support in `v0.2.0`, and native non-MSYS2 shells as a first-class environment.

## 1. Environment and Toolchain Assumptions

- CI verification target: GitHub Actions `windows-latest` with `msys2/setup-msys2` (`msystem: UCRT64`, `update: true`, `path-type: inherit`) and Bash steps (`shell: msys2 {0}`).
- The UCRT64 `bin` directory (`/ucrt64/bin`) must precede other toolchains on `PATH`.
- Rust is installed with `rustup` as `stable-x86_64-pc-windows-gnu` (GNU ABI, matching MinGW-w64 UCRT64) with `clippy` (formatting is checked in the Ubuntu CI job). Cargo commands require no `--target` override in this job.
- Required MSYS2 UCRT64 packages: `mingw-w64-ucrt-x86_64-gcc`, `mingw-w64-ucrt-x86_64-ninja`, `mingw-w64-ucrt-x86_64-pkgconf`, `mingw-w64-ucrt-x86_64-qt6-base`.
- Qt 5 is **not** installed or tested on Windows CI for `v0.2.0`; Qt 5 tests must skip cleanly when Qt 5 tools are absent.
- Tool lookup:
  - `jekt` resolves executables (`moc`, `uic`, `rcc`, `gcc-ar`, `llvm-ar`, etc.) by trying the bare name and, on Windows, `<name>.exe` (via `std::env::consts::EXE_EXTENSION` / `EXE_SUFFIX`).
  - `find_in_path` accepts both `/` and `\` separators and `Path::is_absolute()` when a lookup name is a path.
  - Qt tool discovery checks `Qt<major>Core.pc` variables (`libexecdir`, `host_bins`, `bindir`) and then `PATH` (`<tool>-qt<major>`, `<tool>`), each with `.exe` fallback on Windows.
- Verified CI probe layout (MSYS2 UCRT64, Qt 6.12.1): `pkgconf` returns Windows drive-letter paths, `libexecdir=D:/.../msys64/ucrt64/share/qt6/bin`, `host_bins=` (empty), `bindir=D:/.../msys64/ucrt64/bin`, and `moc.exe` / `uic.exe` / `rcc.exe` are found under `libexecdir`.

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
- `-Wl,--strip-all` is kept on Windows; verified with MinGW `ld` in CI.
- `-fsanitize=...` is left unchanged in code; sanitizers are generally unsupported by MinGW and are documented as a limitation rather than gated automatically.
- `archive_static` uses `$ar rcs $out $in` on Windows (no `rm -f $out && ...` shell chaining, because Windows Ninja executes rule commands directly via `CreateProcess`); Unix keeps `rm -f $out && $ar rcs $out $in`.
- `quote_ninja_shell_arg` uses POSIX single-quoting on Unix and `CommandLineToArgvW` / MSVCRT double-quoting (`quote_windows_arg`) on Windows for `regenerate_ninja` and `format_ninja_shell_flags` (no `cmd.exe` `^` escaping).
- LTO/`ar` selection uses the existing `select_ar_tool` logic; `find_in_path` with `.exe` support finds `gcc-ar.exe` / `llvm-ar.exe` when present, otherwise falls back to `ar.exe`.

## 5. Home, Config, and User-Facing Paths

- `jekt install` / `jekt uninstall` default prefix remains `$HOME/.jekt`; no `USERPROFILE` or `APPDATA` fallback is added in `v0.2.0`.
- User config discovery remains `--config` > absolute `$XDG_CONFIG_HOME/jekt/config.toml` > `$HOME/.config/jekt/config.toml`; no `APPDATA` fallback and no `~\` expansion in `v0.2.0`.
- Inside an MSYS2 Bash shell, `HOME` is set and behaves as expected. Outside MSYS2 shells (for example native PowerShell or `cmd.exe`), pass `--prefix <PATH>` to `install`/`uninstall` and `--config <PATH>` to `new`/`init`.
- `[[new.files]].executable` is a no-op on Windows (Unix mode bits do not apply).

## 6. Verification Record, Resolved Checkpoints, and Known Limitations

### Verification on commit `3bc4528`

All checks passed on Ubuntu CI, Windows MSYS2 UCRT64 CI, local Arch Linux, and Debian stable (Podman).

- **Arch Linux (local):** 184 passed / 0 failed / 0 ignored (90 unit + 94 integration, no `SKIP`).
- **Windows MSYS2 UCRT64 CI toolchain:** GCC 16.2.0, Rust 1.101.0 (`x86_64-pc-windows-gnu`), `ninja 1.13.2`, `pkgconf 3.0.11`, Qt 6.12.1 (`Qt6Core`, `Qt6Widgets`, `Qt6Test`).
- **Windows Qt 6 layout:** `libexecdir=D:/.../msys64/ucrt64/share/qt6/bin`, `host_bins=` (empty), `bindir=D:/.../msys64/ucrt64/bin`; `moc.exe`, `uic.exe`, `rcc.exe` under `libexecdir`; `pkgconf` reports Windows drive-letter paths.
- **Windows MSYS2 UCRT64 CI, Debian stable (Podman), and Ubuntu CI:** passed on `3bc4528`. Exact per-binary test totals and CI run IDs were not supplied for these environments and are not recorded here.

### Resolved porting checkpoints

- LF line endings enforced via `.gitattributes` (`* text=auto eol=lf`); split `ci.yml` / `windows.yml`; duplicate Windows `cargo fmt --check` skipped (`b291f9b`).
- Windows `needless_bool` Clippy errors resolved (`076b96e`).
- Unit tests made portable across path and filesystem differences (`7041b24`).
- Windows `archive_static` rule no longer relies on `rm -f &&` shell chaining (`0962138`).
- Verbatim `\\?\` prefixes stripped for `pkgconf`, `.pc` files, and `ninja -f` test paths (`8c3e14d`, `d0a825d`).
- Ninja `$:` escaping matched in test assertions (`5760a30`).
- Clang ThinLTO test skipped when `clang++` targets MSVC (`c41bef6`).
- Windows `CommandLineToArgvW` double-quoting for the `regenerate_ninja` command (`3bc4528`).
- Test gating: shell-script fake-tool tests and Unix-symlink-only checks are gated with `#[cfg(unix)]`; live tests using real `pkgconf` / `ninja` / `gcc` / Qt 6 remain enabled on Windows.

### Known limitations and deferred follow-ups

- **Stale static-archive members:** `ar rcs` on Windows does not remove members whose object files were deleted, so incremental Windows builds can leave stale members in an existing `lib<name>.a`.
- **`HDR_EXTS` ordering:** `H` is checked before `h`; on case-insensitive filesystems (NTFS, APFS) header lookup can report `.H` even when the file is `.h`.
- **Qt 5 on Windows:** not installed or covered in Windows CI; Qt 5 tests skip when tools are absent.
- **Clang ThinLTO on Windows:** skipped when `clang++` targets MSVC instead of the GNU toolchain.
- **Shared libraries and DLL bundling:** `[lib] kind = "shared"` returns an unsupported error in `v0.2.0`; MinGW DLL/import-library naming and `windeployqt` are out of scope.
