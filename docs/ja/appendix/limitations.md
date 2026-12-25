# 制限事項

現在の実装で確認されている制約です。将来の変更で解消される可能性があります。

## Qt Widgets / MOC

- Jekt の対象は Qt Widgets（Qt 5 / Qt 6）です。Qt Quick / QML には対応していません（`.qml` 探索、`QML_ELEMENT` 検出、`qmltyperegistrar`、`qmlcachegen` なし）。
- `qt_moc` に `-std` は渡されません。
- `qt_moc` に depfile はなく、MOC 入力が参照する推移的なヘッダー変更は自動追跡されません。必要に応じて `--force` や `clean` を使ってください。
- ヘッダーごとの追加 `-I` は付与されません。
- `[dev-dependencies]` のインクルードフラグは `qt_moc` に渡されません。
- `scan_cpp_source` は `#if 0` / `#ifdef` を評価しません。無効化されたプリプロセッサ領域内の Qt マクロやインクルードも検出対象になります。
- `flat_id` は拡張子を除いて `/`・`\`・`-` を `_` に置換するため、パスや拡張子の組み合わせによっては衝突し得ます。
- `.ui` の出力 `ui_<stem>.h` は stem だけを使うため、異なるディレクトリにある同名 `.ui` が衝突し得ます。
- `resolve_test_targets` は `tests/` 配下のファイルを stem でキーにするため、サブディレクトリを含めて同じ stem のテストは一方が上書きされます。
- インライン `<stem>.moc` の走査対象は `src/`（`src/bin/*` 直下と `src/main.*` を含む）、`examples/<name>.<ext>` / `examples/<name>/main.<ext>`、`tests/` の再帰です。明示的な `[[bin]]` のうち `src/` 外にあるソースと、`examples/<name>/` 配下の `main.*` 以外のネストしたファイルは対象外です。
- `#include "moc_<stem>.cpp"` のインライン化は共有 `src/` 実装ファイルからのみ許可されます。実際のバイナリエントリ、`examples/`、`tests/` からはエラーです（`src/bin/sub/*.cpp` のようなネストした共有ソースは許可）。生成されたヘッダー MOC はヘッダー自身をインクルードするため、ヘッダーには `#pragma once` またはインクルードガードが必要です。
- `#include` の検出は引用符付き `"..."` のみで、`<...>` やマクロ展開されたインクルードには対応しません。

## ロックファイル

- Stage 1 の `Jekt.lock` は `name`, `source`, 生の `version`, workspace 用の `path`, 直接 `requires` だけを記録します。ハッシュ、`pc_path`、`cflags` / `libs`、`Requires.private`、システム依存の推移的な解決結果は含みません。
- ロックファイルはインストール済みバージョンを固定して解決し直すものではなく、現在の `pkgconf` 解決結果との差分検出に使われます。
- `[dev-dependencies]` は `generate` / `build` / `run` / `test` のすべてでロックファイル収集に含まれます（テスト専用コマンドだけに限定されません）。
- `pkgconf` で解決できない依存は、既定モードでは警告してスキップされます。`--locked` / `--update-lock` ではエラーになります。
- `pkg-add --no-verify` と `--dry-run` は既存の `Jekt.lock` を更新しません。

## インストール / アンインストール

- `jekt install` は再帰的なワークスペースインストールを行いません。
- `rpath` の書き換えや `ldconfig` は行いません。
- `jekt uninstall` はインストールマニフェストを持たない計画ベースです。過去にインストールした後に削除されたヘッダーや改名されたバイナリは追跡できません。
- 空ディレクトリの削除は `<stage_prefix>/include` の内側だけです。`include/`、`bin/`、`lib/`、`lib/pkgconfig/`、プレフィックス自体は残します。

## その他

- C++20 モジュール（`dyndep`）は未対応です。
- Windows / MSVC および MSYS2 UCRT64 は未対応・未検証です（Linux 向けの POSIX パス、GCC/Clang フラグ、`.a` / `.so`、権限を必要とする `compile_commands.json` シンボリックリンクが前提）。Qt のツール探索は `.exe` を付加しません。
- `jekt clean` は `Jekt.toml` のないディレクトリでは実行できません（無関係な `target/` を保護するため）。
- `jekt pkg-add --path` は `.pc` を出力する Jekt プロジェクト専用です。単なる `.pc` ディレクトリは `PKG_CONFIG_PATH` や `--with-path` で扱います。
- `pkgconf = false` の手動依存は `.pc` の `Requires` / `Requires.private` に含まれません。
