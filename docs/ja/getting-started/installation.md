# インストール

## 必要なツール

Jekt をビルド・利用するには次の環境が必要です。

- Rust ツールチェイン（`cargo` と `rustc`、Edition 2024 対応）
- `ninja`
- C/C++ コンパイラ（`gcc`/`g++` または `clang`/`clang++`）
- `ar`（LTO 利用時は `gcc-ar` / `llvm-ar` を自動選択）
- `pkgconf`（または `--pkgconf pkg-config` で `pkg-config` を指定）

Qt Widgets プロジェクトでは追加で次が必要です。

- Qt5 または Qt6 の `moc`、`uic`、`rcc`
- 対応する `Qt5Core` / `Qt5Widgets` または `Qt6Core` / `Qt6Widgets` などの `.pc` ファイル

Qt Quick / QML には対応していません。

## ソースからビルドする

```bash
cargo build --release
./target/release/jekt --help
```

## Cargo の bin ディレクトリへインストールする

```bash
cargo install --path .
```

`jekt` は単一バイナリとして動作し、プロジェクトごとの設定は `Jekt.toml` に記述します。ビルド生成物はプロジェクト内の `target/<profile>/` に出力されます。

> **ヒント:** Jekt 自体は独自のコンパイラやパッケージマネージャーを持ちません。実行環境の `pkgconf`、Ninja、システムコンパイラをそのまま利用します。
