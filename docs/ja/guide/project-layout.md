# プロジェクト構成

Jekt は Cargo と同様に、ディレクトリ規約からソースとターゲットを自動検出します。`Jekt.toml` はプロジェクトルートに置きます。

## ソース拡張子

拡張子は大文字小文字を区別します。

- C: `c`
- C++: `cpp`, `cc`, `cxx`, `c++`, `C`
- ヘッダー: `hpp`, `hh`, `hxx`, `h++`, `H`, `h`

## ディレクトリ規約

### `src/`

`src/` 配下は再帰的に探索されます。

- `src/` 直下（および `src/bin/` 以外）のソースは共有ソース `src_sources` になります。
- `src/main.*` は、明示的な `[[bin]]` がない場合に `[package].name` という名前の既定バイナリになります。
- `src/lib.*` が存在するとライブラリターゲットが有効になります。
- `src/bin/` の直下のファイルは、ファイル名（拡張子なし）をバイナリ名とする規約バイナリになります。
- `src/bin/sub/*.cpp` のように `src/bin/` の下にさらにディレクトリがあるソースは `src_sources` として共有コンパイルされます。
- `src/` 配下のヘッダーは Qt Widgets ヘッダー MOC の対象になります。
- `src/` 配下の `.ui` / `.qrc` も Qt Widgets のリソース（`uic` / `rcc` 入力）として認識されます。`.qml` は探索されません。

### `include/`

`include/` 配下のヘッダーは再帰的に探索され、Qt Widgets ヘッダー MOC の対象になります。ソースファイルや `.ui` / `.qrc` / `.qml` はここからは探索されません。

### `examples/`

次の形式だけが自動検出されます。

- `examples/<name>.<source-ext>`（単一ファイル）
- `examples/<name>/main.<source-ext>`（サブディレクトリ）

出力は `target/<profile>/examples/<name>` です。`examples/<name>/` の下にある `main.*` 以外のネストしたファイルは探索されません。明示的な `[[example]]` で個別指定できます。

### `tests/`

`tests/` 配下のソースは再帰的に探索され、拡張子を除いたファイル名（stem）ごとにテストターゲットになります。出力は `target/<profile>/tests/<stem>` です。同じ stem のテストを複数ディレクトリに置くと後勝ちで上書きされるため、テストファイル名は一意にしてください。

### `ui/` と `resources/`

`ui/` と `resources/` は再帰的に探索され、`.ui` と `.qrc` が Qt Widgets の UIC/RCC 生成対象になります。`.qml` は探索・コンパイルされません。

## 除外ルール

探索時は次の名前のディレクトリ／コンポーネントを常に無視します。

- `target`
- `.git`
- `build`

さらに `[build].exclude` にプロジェクト相対の POSIX パス向け glob を指定できます。

- `*` は `/` 以外の 0 文字以上に一致します。
- `?` は `/` 以外の 1 文字に一致します。
- `**/` は 0 個以上のディレクトリ階層に一致します（`src/**/wip.cc` は `src/wip.cc` と `src/a/b/wip.cc` に一致）。
- 単独／末尾の `**` は `/` を含む任意の文字列に一致します。
- 末尾 `/` はディレクトリ接頭辞として扱われ、そのディレクトリと配下すべてに一致します（`src/gen*/` のようなワイルドカードも可）。
- 末尾 `/` でないパターンはプロジェクト相対パス全体に一致します（`build` は `src/builder.cc` に一致しません）。
- パターンとパスは `\` を `/` に正規化し、重複した `/` と `.` / 先頭 `./` を除去します。空パターンと `.` は無視されます。

## 出力先の概要

```text
target/<profile>/
  build.ninja
  compile_commands.json
  .build_state
  obj/<package>/...
  lib<name>.a / lib<name>.so
  <bin-name>
  examples/<name>
  tests/<name>
  pkgconfig/<lib-name>.pc
  qt/moc/
  qt/moc_inline/<source_flat_id>/<included>
  qt/ui/
  qt/rcc/
```

詳細は [ビルド生成物](../reference/build-outputs.md) を参照してください。
