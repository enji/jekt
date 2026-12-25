# Jekt 概要

Jekt は、C および C++ プロジェクト向けの Cargo ライクなビルドシステムフロントエンドです。`Jekt.toml` を読み、規約に基づいてソースを探索し、`pkgconf` で依存関係を解決し、Ninja 用の `build.ninja` と `compile_commands.json` を生成します。コンパイルとリンクはシステムのコンパイラ（GCC/Clang など）に委ねます。

## Jekt が担当すること

- `Jekt.toml` の読み込みと検証
- `src/`、`include/`、`examples/`、`tests/`、`ui/`、`resources/` のソース探索
- `pkgconf` による `.pc` 依存関係の解決と静的/動的リンクフラグの収集
- `.ui` / `.qrc` / Qt ヘッダー / インライン `.moc` からの Qt Widgets コード生成ルール
- `target/<profile>/build.ninja` と `compile_commands.json` の生成
- フィンガープリントによる再生成の判定
- `install` / `uninstall`、`clean`、`Jekt.lock` の管理

## Jekt が担当しないこと

- Ninja の代わりに独自のビルド実行エンジンを持つこと
- `pkgconf` の代わりに独自のパッケージマネージャーを持つこと
- システムのコンパイラやリンカーを置き換えること
- Qt の `moc` / `uic` / `rcc` を再実装すること
- Qt Quick / QML への対応（`.qml` 探索、`QML_ELEMENT`、`qmltyperegistrar`、`qmlcachegen` なし）

## 基本ワークフロー

```bash
jekt new myapp
cd myapp
jekt build
jekt run
jekt test
```

`jekt generate` はビルドを実行せず、`build.ninja` と `compile_commands.json` だけを生成します。エディタ連携（clangd など）では `compile_commands.json` を利用できます。

## ドキュメントの読み方

- 初めて使う場合は [インストール](getting-started/installation.md) と [クイックスタート](getting-started/quick-start.md) から始めてください。
- プロジェクトの配置や依存関係、ロックファイル、Qt Widgets 連携は「ガイド」を参照してください。
- すべてのサブコマンドとフラグは [CLI リファレンス](reference/cli.md)、`Jekt.toml` の全項目は [Jekt.toml リファレンス](reference/manifest.md) にあります。
