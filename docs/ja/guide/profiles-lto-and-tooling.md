# プロファイル・LTO・ツールチェイン

## プロファイル

`jekt build` / `run` / `test` / `generate` はプロファイルを選び、出力先を `target/<profile>/` に分けます。

- 既定は `dev` です。
- `--profile <name>` で任意のプロファイルを選びます。
- `--release` は `release` プロファイルを選びます。`--release` と `--profile` を同時に指定した場合は `--release` が優先されます。
- `jekt install` は既定で `release` を使います。

`[profile.<name>]` がない場合の既定値:

- `release`: `opt-level = 3`、`debug = false`、`defines = ["NDEBUG"]`
- その他: `opt-level = 0`、`debug = true`

`[profile.<name>]` が存在する場合、省略した項目はゼロ既定になります。`opt-level` を省略すると `-O0` です。

## フラグと定義

```toml
[profile.release]
opt-level = 3
debug = false

[profile.dev]
opt-level = 0
debug = true
sanitizers = ["address"]
```

- `opt-level`: 整数または文字列（`"s"`, `"z"` など）。`-O<value>` になります。
- `debug = true`: `-g` を追加します。
- `sanitizers`: 各値について `-fsanitize=<value>` をコンパイルとリンクの両方に追加します。
- `strip = true`: `-Wl,--strip-all` を追加します。
- `rpath = true`: `-Wl,-rpath,$ORIGIN` を追加します。Ninja ファイル内では `$` がエスケープされ、`'-Wl,-rpath,$$ORIGIN'` として出力されます。
- `defines`: 各項目を `-D<item>` として追加します。
- `cflags` / `cxxflags` / `ldflags`: 対応するグローバルフラグへ追加します。

`[build]` の `werror` / `pedantic` / `cflags` / `cxxflags` / `ldflags` / `defines` / `include-dirs` もビルド全体に反映されます。

## LTO と `ar` の選択

```toml
[profile.release]
lto = "thin"
```

- `false`, `"off"`, `"false"`: 無効。
- `true`: `-flto`。
- `"thin"`: Clang では `-flto=thin`。GCC/未判定では `-flto` にフォールバックし、stderr に `warning: lto = "thin" is not supported by GCC; falling back to -flto` を出します。
- `"auto"`: Clang では `-flto`、GCC/未判定では `-flto=auto`。
- その他の文字列: `-flto`。

C と C++ のコンパイラ種別が異なる場合、リンク時の LTO フラグは共通の `-flto` になります。

LTO が有効な場合のアーカイバ選択:

- 明示的な `[toolchain].ar` が最優先。
- それ以外は Clang 系なら `llvm-ar` → `gcc-ar`、GCC 系なら `gcc-ar` → `llvm-ar` の順で `$PATH` から探します。
- どちらも見つからなければ `ar` を使います。

## ツールチェイン設定

```toml
[toolchain]
cc = "clang"
cxx = "clang++"
ar = "llvm-ar"
linker = "lld"
```

- `cc` の優先順位: CLI `--cc` > `[toolchain].cc` > 環境変数 `$CC` > `gcc`
- `cxx` の優先順位: CLI `--cxx` > `[toolchain].cxx` > 環境変数 `$CXX` > `g++`
- `linker`: `-` で始まる値はそのままリンカフラグとして渡し、それ以外は `-fuse-ld=<value>` になります。
- `ar`: 上記「LTO と `ar` の選択」のとおりです。

## `compile_commands.json`

Jekt は `ninja -f target/<profile>/build.ninja -t compdb c_compile cxx_compile` で `compile_commands.json` を生成します。

- プロファイル側: `target/<profile>/compile_commands.json`
- プロジェクトルート: 上記を指す相対シンボリックリンク `compile_commands.json`

再生成時、プロファイル側の compdb がないとき、またはルートのシンボリックリンクがないときに更新されます。clangd などはルートの `compile_commands.json` をそのまま利用できます。

インライン `.moc` とヘッダー MOC インライン化では、ソースコンパイルエッジに `-I<source_moc_dir>` が追加されるため、compdb にもその指定が現れます。生成された `.moc` やインライン化した `moc_*.cpp` は独立したコンパイル単位としては出力されません。

## フィンガープリントと再生成

`target/<profile>/.build_state` に 16 桁のハッシュを保存します。対象は次のとおりです。

- CLI 解決済みのプロファイル、features、`no_default_features`、`--cc`、`--cxx`、`--pkgconf`
- プロジェクトごとの正規化パス、`Jekt.toml` の生テキスト、探索されたファイル一覧（`src_sources`, `bin_convention_sources`, `moc_headers`, `moc_header_includes`, `moc_inline`, `ui_files`, `qrc_files`, `example_sources`, `test_sources`）
- ワークスペース依存のツリー（正規化パスで循環を防止）

`build.ninja` は `--force`、ファイル欠落、またはハッシュ変更時に再生成されます。`build.ninja` がある場合でも `compile_commands.json` やルートリンクが欠落していれば compdb は更新されます。
