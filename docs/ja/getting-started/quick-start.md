# クイックスタート

## プロジェクトを作る

```bash
jekt new myapp
cd myapp
```

`jekt new` はディレクトリを作成し、テンプレートに応じた `Jekt.toml` とソースを生成します。既存のディレクトリで始める場合は `jekt init` を使います。

```bash
jekt init --name mylib --lib
```

主なテンプレートは `bin`、`lib`、`header-only`、`qt`、`c-bin`、`c-lib`、`mixed` です。`--template` / `-t` で指定できます。

## ビルド・実行・テスト

```bash
jekt build
jekt run
jekt test
```

- `jekt build` はライブラリとバイナリをビルドします（既定では `examples/` と `tests/` は対象外）。
- `jekt run` はバイナリまたは `--example` をビルドして実行します。
- `jekt test` は `tests/` と明示的な `[[test]]` をビルドして実行します。

```bash
jekt build --release
jekt build --example basic
jekt run --bin tool -- --flag value
jekt run --example basic
```

## ビルドグラフだけを生成する

```bash
jekt generate
```

`target/dev/build.ninja` と `target/dev/compile_commands.json`、およびプロジェクトルートの `compile_commands.json` シンボリックリンクが更新されます。

## エディタ連携

生成された `compile_commands.json` を clangd などの C/C++ 言語サーバーに渡します。ルートの `compile_commands.json` はアクティブなプロファイルの `target/<profile>/compile_commands.json` を指す相対シンボリックリンクです。

```bash
jekt generate
# ルートの compile_commands.json を利用する
```

## 依存関係を追加する

```bash
jekt pkg-add fmt
jekt pkg-add 'zlib@>= 1.2'
jekt pkg-add fmt --dev
jekt pkg-remove fmt
```

`pkg-add` / `pkg-remove` は `Jekt.toml` のコメントと書式を保ったまま編集します。`.pc` / `pkgconf` を契約とする依存関係が対象です。
