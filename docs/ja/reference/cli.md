# CLI リファレンス

すべてのサブコマンドは `jekt <subcommand>` の形式です。`jekt --help` で概要、`jekt <subcommand> --help` で各オプションを確認できます。

## 共通ビルドオプション

`build`、`run`、`test`、`generate`、`install` で利用できます。

- `--release`: `release` プロファイルを選択（`--profile` より優先）
- `--profile <NAME>`: 使用するプロファイル（既定は `dev`、`install` は `release`）
- `--features <a,b>`: カンマ区切りで有効化する feature
- `--no-default-features`: `default` feature を無効化
- `--force`: `build.ninja` と `compile_commands.json` を強制再生成
- `--pkgconf <BIN>`: `pkgconf` 実行ファイル（既定: `pkgconf`）
- `--cc <BIN>`: C コンパイラ（`[toolchain].cc` と `$CC` より優先）
- `--cxx <BIN>`: C++ コンパイラ（`[toolchain].cxx` と `$CXX` より優先）

### ロックファイルオプション

`build`、`run`、`test`、`generate` でのみ利用できます（`install` にはありません）。

- `--locked`: `Jekt.lock` が欠落または差分ありならエラーにする
- `--update-lock`: 必要に応じて `Jekt.lock` を更新する

`--locked` と `--update-lock` は同時指定できません。

## プロジェクト作成

### `jekt new <NAME> [scaffold options]`

新しいディレクトリとプロジェクトを作成します。位置引数はディレクトリ名およびパッケージ名です。

- `--template <TPL>` / `-t <TPL>`: `bin`, `lib`, `header-only`, `qt`, `c-bin`, `c-lib`, `mixed`
- `--lib`: ライブラリテンプレート（`--header-only` と排他）
- `--header-only`: ヘッダーオンリーライブラリ（`--lib` と排他）
- `--qt`: Qt Widgets アプリケーション設定を有効化
- `--c`: 純粋な C プロジェクト
- `--std <STD>`: C++ 標準（既定: `c++23`）
- `--c-std <STD>`: C 標準（既定: `c17`）

### `jekt init [--name <NAME>] [--force] [scaffold options]`

現在のディレクトリを初期化します。`--name` を省略するとディレクトリ名を使います。`--force` は既存ファイルの上書きを許可します。scaffold options は `jekt new` と同じです。

## ビルドと実行

### `jekt build [common options] [lock options] [--example <NAME> | --examples]`

既定ではライブラリとバイナリをビルドします。`--example <NAME>` は指定サンプルだけ、`--examples` は全サンプルをビルドします（二者は排他）。

### `jekt run [common options] [lock options] [--bin <NAME> | --example <NAME>] [-- <args>...]`

対象をビルドして実行します。`--bin` と `--example` は排他です。`--` 以降の引数は実行バイナリへ渡されます。指定がない場合は `default-run`、なければ利用可能な最初のバイナリを選びます。

### `jekt test [common options] [lock options]`

`tests/` 配下の自動検出テストと明示的な `[[test]]` をビルドし、すべて実行します。

### `jekt generate [common options] [lock options]`

`build.ninja` と `compile_commands.json` を生成します。Ninja によるコンパイルは行いません。

## インストールと削除

### `jekt install [common options] [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`

既定プロファイルは `release` です。

- `--prefix <PATH>`: インストール先（既定: `$HOME/.jekt`、相対パスは cwd 基準）
- `--destdir <PATH>`: ステージングディレクトリ（`DESTDIR` より優先）
- `--bin <NAME>`: 指定バイナリのみインストール
- `--dry-run`: ビルド・生成・書き込みを行わず計画を表示

### `jekt clean [--release | --profile <NAME>] [--dry-run]`

`Jekt.toml` があるカレントディレクトリでのみ実行できます。

- 指定なし: `target/` 全体を削除
- `--release`: `target/release/` のみ削除
- `--profile <NAME>`: `target/<NAME>/` のみ削除（`--release` と排他）
- `--dry-run`: 削除予定だけ表示

プロファイル名は空、`.`、`..`、`/`、`\` を含む場合に拒否されます。削除対象内を指すルートの `compile_commands.json` シンボリックリンクだけを一緒に削除します。

### `jekt uninstall [--prefix <PATH>] [--destdir <PATH>] [--bin <NAME>] [--dry-run]`

現在のプロジェクトのインストール計画から既存ファイルだけを削除します。プレフィックス／ステージング解決は `install` と同じで、プロファイルやビルド用フラグはありません。`--bin` は指定バイナリだけを対象にします。`--dry-run` は削除しません。

## パッケージ照会（読み取り専用）

3 コマンドとも `Jekt.toml` は不要で、ファイルを書き込みません。

### `jekt pkg-list [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`

`pkgconf` が認識するパッケージを名前昇順で表示します。`--with-path` は繰り返し指定可能です。

### `jekt pkg-search <QUERY> [--pkgconf <BIN>] [--with-path <DIR>]... [--names-only]`

名前と説明への大文字小文字を無視した部分一致検索です。空／空白のみのクエリはエラーです。0 件時は stderr に通知して終了コード 0 で終わります。

### `jekt pkg-info <NAME> [--pkgconf <BIN>] [--with-path <DIR>]... [--static]`

バージョン、説明、`.pc` パス、Cflags、Libs、Requires、Requires.private を表示します。`--static` は静的リンク用 Libs を取得します。

## 依存関係の編集

### `jekt pkg-add [<NAME>[@<REQ>]] [--path <DIR>] [--dev | --private] [--optional] [--pkgconf <BIN>] [--with-path <DIR>]... [--no-verify] [--dry-run]`

`Jekt.toml` に依存関係を追加・更新します。

- `--dev`: `[dev-dependencies]` へ追加（`--private`、`--path` と排他）
- `--private`: `[private-dependencies]` へ追加（`--dev`、`--path` と排他）
- `--optional`: optional 依存として書き込む（`--path` と排他）
- `--path <DIR>`: `.pc` を出力するローカル Jekt プロジェクトを `[workspace-dependencies]` に追加
- `--pkgconf <BIN>`: 使用する `pkgconf`
- `--with-path <DIR>`: 追加の `pkgconf` 検索パス（繰り返し可能）
- `--no-verify`: `pkgconf` の存在確認をしない
- `--dry-run`: 予定だけ表示

`--path` は `@<REQ>`、`--dev`、`--private`、`--optional` と併用できません。`pkg-add` は `Jekt.lock` が存在する場合だけ検証付きで更新します。

### `jekt pkg-remove <NAME>... [--dev | --private | --workspace] [--dry-run]`

依存名を 1 つ以上指定して削除します。

- 指定なし: 4 つの依存テーブルすべてから削除
- `--dev`: `[dev-dependencies]` のみ
- `--private`: `[private-dependencies]` のみ
- `--workspace`: `[workspace-dependencies]` のみ
- `--dry-run`: 予定だけ表示

3 つのセクション指定は互いに排他的です。未知の名前は書き込み前にエラーとなり、空になったテーブル見出しは削除されます。表示エイリアスは `pkg-rm` です（`jekt rm` はありません）。

## 使用例

```bash
jekt new myapp
jekt new mylib --lib
jekt init --name mylib --template c-lib
jekt build --release --features foo,bar
jekt build --example basic
jekt run --bin tool -- --flag value
jekt generate --locked
jekt test --locked
jekt install --prefix /usr/local --destdir /tmp/stage
jekt clean --profile dev --dry-run
jekt uninstall --prefix /usr/local --bin tool
jekt pkg-add 'fmt@>= 11.0' --dev
jekt pkg-remove fmt libfoo
jekt pkg-search zlib --with-path /usr/local/lib/pkgconfig
```
