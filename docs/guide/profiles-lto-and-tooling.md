# Profiles, LTO, and Toolchains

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

## `compile_commands.json`

Jekt generates `compile_commands.json` with `ninja -f target/<profile>/build.ninja -t compdb c_compile cxx_compile`.

- Per-profile file: `target/<profile>/compile_commands.json`
- Project root: relative symlink `compile_commands.json` pointing to the file above

It is refreshed on regeneration, when the per-profile compdb is missing, or when the root symlink is missing. Tools such as clangd can consume the root `compile_commands.json` directly.

For inline `.moc` and header-MOC inlining, source compilation edges receive `-I<source_moc_dir>`, so that flag appears in the compdb as well. Generated `.moc` files and inlined `moc_*.cpp` files are not emitted as independent compilation units.

## Fingerprinting and Regeneration

`target/<profile>/.build_state` stores a 16-hex-digit hash over:

- CLI-resolved profile, features, `no_default_features`, `--cc`, `--cxx`, and `--pkgconf`
- Per-project canonical paths, raw `Jekt.toml` text, and discovered file lists (`src_sources`, `bin_convention_sources`, `moc_headers`, `moc_header_includes`, `moc_inline`, `ui_files`, `qrc_files`, `example_sources`, `test_sources`)
- Workspace dependency trees (with canonical paths to avoid cycles)

`build.ninja` is regenerated when `--force` is passed, when it is missing, or when the hash changes. Even if `build.ninja` exists, the compdb is refreshed when `compile_commands.json` or the root symlink is missing.
