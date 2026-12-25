# ビルド生成物

ビルドに関する生成物はすべて `target/` 配下に置かれます（`Jekt.lock` はプロジェクトルート、`compile_commands.json` はルートのシンボリックリンクを除く）。

## ディレクトリ構成

```text
target/<profile>/
  build.ninja                  # 生成された Ninja グラフ
  compile_commands.json        # ninja -t compdb の出力
  .build_state                 # 再生成判定用フィンガープリント
  obj/<package>/...            # オブジェクトと .d 依存ファイル
  lib<name>.a                  # 静的ライブラリ（kind = "static"）
  lib<name>.so                 # 共有ライブラリ（kind = "shared"）
  <bin-name>                   # バイナリターゲット
  examples/<name>              # サンプルターゲット
  tests/<name>                 # テストターゲット
  pkgconfig/<name>.pc          # ライブラリの .pc 出力
  qt/moc/moc_<flat_id>.cc      # ヘッダー MOC（インライン化されていないもの）
  qt/moc_inline/<source_flat_id>/<included>
  qt/ui/ui_<stem>.h            # .ui の UIC 出力
  qt/rcc/qrc_<flat_id>.cc      # .qrc の RCC 出力
```

- プロジェクトルートの `compile_commands.json` は、アクティブなプロファイルの `target/<profile>/compile_commands.json` を指す相対シンボリックリンクです。
- オブジェクトのパスは `src/` 相対の構造を保ちます。例: `src/widget.cpp` → `target/dev/obj/<package>/src/widget.o`。
- `qt/moc_inline` の `<source_flat_id>` は、ソースのプロジェクト相対パスから拡張子を除き、`/`・`\`・`-` を `_` に置換した名前です。
- ヘッダー MOC や QRC の `<flat_id>` も同じ変換規則を使います。`.ui` の出力は stem のみを使います（ディレクトリは保持しません）。

## 再生成とフィンガープリント

`target/<profile>/.build_state` は次の入力から作られます。

- 解決済みのプロファイル、`--features`、`--no-default-features`、`--cc`、`--cxx`、`--pkgconf`
- プロジェクトの正規化パス、`Jekt.toml` の生テキスト
- 探索されたファイル一覧: `src_sources`, `bin_convention_sources`, `moc_headers`, `moc_header_includes`, `moc_inline`, `ui_files`, `qrc_files`, `example_sources`, `test_sources`
- ワークスペース依存のツリー（正規化パスで循環防止）

`build.ninja` は `--force`、`build.ninja` の欠落、またはフィンガープリントの差分がある場合に再生成されます。ヘッダーの Qt マクロが変わった場合や、スキャン対象ソースのインクルード（`<stem>.moc` / `moc_<stem>.cpp`）が変わった場合も、対応する一覧が変化するため再生成対象になります。

`compile_commands.json` は再生成時、プロファイル側ファイルの欠落時、またはルートのシンボリックリンク欠落時に更新されます。`compile_commands.json` は `ninja -f <target>/build.ninja -t compdb c_compile cxx_compile` で生成されます。

## `jekt clean` の範囲

`jekt clean` はカレントディレクトリに `Jekt.toml` がある場合だけ動作します。

- 引数なし: `target/` 全体を削除します。
- `--release`: `target/release/` のみ削除します。
- `--profile <NAME>`: `target/<NAME>/` のみ削除します。プロファイル名が空、`.`、`..`、`/`、`\` を含む場合は拒否されます。
- ルートの `compile_commands.json` がシンボリックリンクで、そのリンク先が削除対象ディレクトリ内を指す場合だけ、そのリンクも削除します。通常ファイルや別の場所を指すシンボリックリンクは残します。
- `--dry-run` は `[dry-run] remove ...` を表示するだけで削除しません。
- 削除対象が何もなければ `Nothing to clean` と表示し、終了コード 0 で終わります。

`clean` はフィンガープリント更新、Ninja 実行、`compile_commands.json` の再生成を行いません。`Jekt.lock` も変更しません。
