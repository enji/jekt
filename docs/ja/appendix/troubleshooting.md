# トラブルシューティング

## `pkgconf` でパッケージが見つからない

典型的なエラー:

```text
Package 'zlib' not found by pkgconf
Failed to resolve dependency 'zlib >= 1.2':
```

確認と対処:

1. `pkgconf --exists zlib` や `jekt pkg-info zlib` でパッケージを確認します。
2. `.pc` が独自ディレクトリにある場合:

```bash
jekt pkg-info zlib --with-path /path/to/pkgconfig
jekt build --pkgconf pkg-config
```

3. 環境変数 `PKG_CONFIG_PATH` を設定してから `jekt build` を実行します。
4. `[toolchain].pkgconf` は `pkg-*` 系コマンドの探索でも使われますが、ビルドでは CLI の `--pkgconf`（既定 `pkgconf`）が使われます。

## `Jekt.lock` の未解決依存エラー

```text
Cannot update Jekt.lock: dependency resolution was incomplete.
Unqueryable pkgconf dependencies:
- alpha: Package 'alpha' not found by pkgconf
Jekt.lock was not written or updated.
```

- `--locked` / `--update-lock` は、解決できない依存があると `Jekt.lock` を変更せずエラーになります。
- 対象の `.pc` を配置するか、`--pkgconf` / `PKG_CONFIG_PATH` を直してから `jekt generate --update-lock` を実行します。
- 既定モードでは警告のみで、ロックファイルがない場合は不完全なファイルを作らずスキップします。既存ファイルがある場合は差分を表示して保持します。
- エポック付きバージョンや日付形式を `pkg-add` で追加すると無制約 `""` になります。必要なら `Jekt.toml` を直接編集してください。

## ヘッダー MOC の曖昧・重複・所有権エラー

```text
Ambiguous header MOC include "moc_widget.cpp" from src/other.cpp; candidates: src/a/widget.h, src/b/widget.h
Duplicate header MOC include for header src/widget.h: src/a.cpp and src/b.cpp both resolve "moc_widget.cpp"
Cannot include "moc_widget.cpp" from src/bin/tool.cpp: inlining a project header's moc_*.cpp is supported only from shared src/ implementation files, not binary entries, examples, or tests (header: src/widget.h)
```

- 同名ヘッダーが複数ある場合は `#include "sub/moc_widget.cpp"` のようにディレクトリを付けて一意にします。
- 同じヘッダーの MOC を複数の共有 `src/` ファイルからインライン化しないでください。代表となる 1 つの実装ファイルにだけ書きます。
- `examples/`、`tests/`、実際のバイナリエントリ（`[[bin]]` や `src/bin/*` の直下）では、ヘッダーの `moc_<stem>.cpp` をインライン化できません。共有 `src/` 実装ファイルへ移すか、インライン `.moc` を使ってください。
- `src/bin/sub/widget.cpp` のようなネストした共有ソースは許可されます。

## `moc` / `uic` / `rcc` が見つからない（Qt Widgets）

```text
Could not find Qt5 'moc' (verify qt5-base or equivalent is installed)
Could not find Qt5 'uic'
Could not find Qt5 'rcc'
```

確認と対処:

1. Qt 開発パッケージ（例: `qt5-base` / `qtbase5-dev`、`qt6-base` / `qt6-base-dev`）をインストールします。
2. `pkgconf --variable=libexecdir Qt5Core` や `pkgconf --variable=bindir Qt6Core` などの変数でツールディレクトリが取得できるか確認します。
3. `$PATH` に `moc-qt5` / `uic-qt5` / `rcc-qt5`（または `moc-qt6` / `uic-qt6` / `rcc-qt6`）、または `moc` / `uic` / `rcc` を通します。Jekt は `.exe` を付加しないため、Windows では注意が必要です。
4. `[qt].version` が実際の Qt と一致していることを確認します（既定は `"6"`）。

## ヘッダー MOC インライン化でクラス再定義エラーになる

生成された `moc_<stem>.cpp` はヘッダー自身をインクルードします。ヘッダーに `#pragma once` またはインクルードガードがないと、ソースが直接ヘッダーをインクルードした後に MOC ファイルもインクルードした際、クラスが再定義されます。

```cpp
#pragma once
#include <QObject>
// ...
```

## 古い `build.ninja` が使われているように見える

- フィンガープリントは探索結果（ファイル一覧や Qt 検出結果）を対象にします。コメントや文字列、`#if 0` 内の変更など、生成ルールに影響しない内容変更では再生成されないことがあります。
- 強制的に再生成する場合:

```bash
jekt generate --force
jekt build --force
```

- Qt の `moc` には depfile がないため、推移的なヘッダー変更が反映されない場合は `jekt clean` または `--force` を使ってください。
- `.build_state` は `target/<profile>/.build_state` にあります。削除すると次回再生成されます。

## `--locked` が失敗する

- `Jekt.lock` がない場合は `jekt generate --update-lock` で作成します。
- `pkgconf` でバージョンや `Requires` が変わった場合は、変更内容を確認してから `jekt generate --update-lock` で更新します。
- 依存関係そのものを追加・削除した場合は `Jekt.lock` も変わります。`pkg-add` / `pkg-remove` は既存ロックファイルを同期しますが、`--no-verify` や `--dry-run` では更新しません。

## `jekt` がプロジェクト外で失敗する / 誤ったディレクトリを消しそうになる

- `jekt build` / `clean` / `install` / `uninstall` などは `Jekt.toml` を必要とします。`clean` は `Jekt.toml` がないディレクトリでは、無関係な `target/` を削除しないようエラーになります。
- 正しいプロジェクトルートへ移動してから実行してください。

## `pkg-add --path` が失敗する

- `--path` の対象には `Jekt.toml` があり、ライブラリターゲットと `export-pc = true` が必要です。バイナリのみのプロジェクトや `export-pc = false` は拒否されます。
- 自分自身への依存、`@<REQ>`、`--dev`、`--private`、`--optional` との併用はできません。
- 単なる `.pc` ファイルのディレクトリを追加したい場合は、`pkg-add <NAME> --with-path <DIR>` を使います。
