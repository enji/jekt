# 依存関係と pkgconf

Jekt は `.pc` ファイルと `pkgconf` を依存関係解決の契約として使います。依存関係の定義は `Jekt.toml` の次の 4 つのテーブルで行います。

- `[dependencies]`: 公開依存。コンパイル／リンクと `.pc` の `Requires` に反映されます。
- `[private-dependencies]`: 非公開依存。コンパイル／リンクと `.pc` の `Requires.private` に反映されます。
- `[dev-dependencies]`: テストとサンプル（`examples/`、`tests/`）向けの依存。静的リンクフラグで解決され、`.pc` には出力されません。
- `[workspace-dependencies]`: `path` を持つローカル Jekt プロジェクトへの依存。

## 依存関係の書き方

単純なバージョン文字列、または詳細テーブルで指定します。

```toml
[dependencies]
zlib = ">= 1.2"
fmt = { version = ">= 11.0", modules = ["fmt"] }
manual = { pkgconf = false, cflags = ["-DMANUAL=1"], libs = ["-lm"] }

[private-dependencies]
internal = "^2.0"

[dev-dependencies]
gtest = ">= 1.14"
```

詳細テーブルの主な項目は次のとおりです。

- `version`: バージョン要件。省略または空文字列は無制約です。
- `modules`: `pkgconf` に問い合わせるモジュール名の配列。空なら依存キー名を使います。
- `optional`: `true` の依存は、`[features]` から明示的に有効化されるまで無効です。
- `pkgconf`: `false` にすると `pkgconf` を呼ばず、`cflags` / `libs` だけを使います。手動管理したい依存向けです。
- `cflags` / `libs`: `pkgconf` の出力の後に追加するフラグ（`pkgconf = false` では唯一のフラグ）。
- `path`: `[workspace-dependencies]` で使う相対パス。

## バージョン要件の解釈

要件はカンマ区切りの節に分けて解釈されます。

- `^1.2.3`: `>= 1.2.3` と `< 2.0.0` に展開されます。メジャーが 0 の場合は `>= 0.x.y` と `< 0.(y+1).0` になります。
- `>=`, `<=`, `>`, `<`, `=`: そのまま比較子として扱います。
- それ以外の文字列: `= <値>` として扱います。`"*"` は特殊扱いされず `= *` になります。
- 空文字列（または詳細テーブルで `version` 省略）は制約なしです。

各節は `pkgconf --exists --print-errors "<target> <clause>"` で検証されます。

## features と optional 依存

`[features]` は機能名から文字列配列へのマップです。

```toml
[features]
default = ["extra"]
extra = ["zlib"]

[dependencies]
zlib = { version = ">= 1.2", optional = true }
```

- `default` は `--no-default-features` を指定しない限り自動で有効になります。
- CLI では `--features a,b` の形でカンマ区切り指定します。
- 有効化された feature の各項目は、`[features]` に同名キーがあれば別 feature として展開され、そうでなければ `[dependencies]` / `[private-dependencies]` の同名 optional 依存を有効化します。
- 有効な feature は `-DFEATURE_<大文字・正規化名>=1` として定義されます。

## workspace 依存

```toml
[workspace-dependencies]
mylib = { path = "../mylib" }
```

`path` を持つエントリは再帰的に生成され、`subninja` として取り込まれます。ワークスペース先のライブラリ出力は順序依存（order-only）として扱われ、キー名が公開依存として追加されます。循環はエラーになり、ダイヤモンド依存はキャッシュされます。`path` のないエントリは無視されます。

## pkgconf の探索とフラグ収集

- `pkgconf` の実行ファイルはビルドコマンドでは `--pkgconf <BIN>`（既定は `pkgconf`）で指定します。
- `pkg-*` の読み取り系コマンドでは、`--pkgconf` → ローカル `Jekt.toml` の有効な `[toolchain].pkgconf` → `pkgconf` の順で解決します。
- `--with-path <DIR>` は繰り返し指定でき、継承した `PKG_CONFIG_PATH` の前に追加されます。子プロセスの環境変数のみ変更し、親プロセスは変更しません。
- バージョン検証後、`--cflags` と `--libs [--static]` でフラグを取得し、シェル風トークナイザで分解します。
- `pkgconf = false` の依存はクエリされず、指定した `cflags` / `libs` をそのまま使います。

## パッケージ照会コマンド

```bash
jekt pkg-list
jekt pkg-list --names-only
jekt pkg-search zlib
jekt pkg-info zlib
jekt pkg-info zlib --static
jekt pkg-info zlib --with-path /usr/local/lib/pkgconfig --pkgconf pkgconf
```

- `pkg-list`: `pkgconf --list-all` を 1 回だけ実行し、名前昇順・重複排除で一覧表示します。`--names-only` は名前だけを表示します。
- `pkg-search <QUERY>`: 名前と説明に対する大文字小文字を無視した部分一致検索です。空／空白のみのクエリはエラー、0 件時は stderr に `No packages matching '<query>'` を出して終了コード 0 で終わります。
- `pkg-info <NAME>`: バージョン、説明、`.pc` パス、Cflags、Libs、Requires、Requires.private を表示します。`--static` で静的リンク用の Libs を取得します。説明やパスは取得できなければ省略されます。
- 3 コマンドとも `Jekt.toml` がなくても動作し、ビルド生成物や `Jekt.lock` を書き換えません。

## 依存関係の編集コマンド

```bash
jekt pkg-add fmt
jekt pkg-add 'fmt@>= 11.0'
jekt pkg-add libfoo --dev
jekt pkg-add libprivate --private
jekt pkg-add optdep --optional
jekt pkg-add --path ../mylib
jekt pkg-add foo --no-verify
jekt pkg-add foo --dry-run
jekt pkg-remove fmt
jekt pkg-rm fmt libfoo
```

- `pkg-add` / `pkg-remove` は `toml_edit` で `Jekt.toml` のコメント・空行・順序を保って編集します。`pkg-remove` の表示エイリアスは `pkg-rm` です。
- `<NAME>@<REQ>` の `@` は最初の 1 個だけを区切りとして扱います。名前が空、名前に空白がある、`@` の後の要件が空、のいずれかはエラーです。
- `@` なしの場合、`pkgconf --modversion` で検出したバージョンを表示し、ドットを含む数値系バージョンは `>= <version>` として保存します。エポック付き（`1:1.2.3`）や日付形式（`20240501`）などは無制約の `""` にして警告を出します。
- 同じテーブルに同じ内容が既にあれば `Already up to date`、内容が変われば `Updated` と表示します。別の依存テーブルに同名キーがある場合はエラーになり、`pkg-remove` を案内します。
- `--optional` は詳細テーブル `{ optional = true }` を書き込みます。`--dev` / `--private` / `--path` は相互排他です。
- `--path <DIR>` は `.pc` を出力するローカル Jekt プロジェクト専用です。対象ディレクトリに `Jekt.toml` が必要で、ライブラリターゲットと `export-pc` が有効であること、自分自身でないこと、`@<REQ>` / `--dev` / `--private` / `--optional` と併用しないことを検証します。成功時は `[workspace-dependencies]` に `{ path = "../..." }` を書き込みます。単なる `.pc` ディレクトリは `PKG_CONFIG_PATH` または `--with-path` を使ってください。
- `--no-verify` は `pkgconf` の存在確認を省きます。`--dry-run` は変更内容だけを表示します。
- `Qt5<Module>` / `Qt6<Module>` 名（例: `Qt6Widgets`）を追加すると、`[qt]` の設定例を stderr に警告します。`[qt]` を自動変更することはありません。Qt Quick / QML モジュールはこの警告以外の特別扱いはありません。
- `pkg-remove` は `--dev` / `--private` / `--workspace` で対象テーブルを限定でき、指定がなければ 4 つの依存テーブルすべてから削除します。対象が見つからない場合は書き込み前にエラーになります。空になったテーブル見出しは削除されます。

> **注意:** `.pc` / `pkgconf` が唯一の依存契約です。CMake や Meson 向けの専用フラグ、手動 `cflags` / `libs` を対話的に管理する機能はありません。`pkgconf = false` の項目は `Jekt.toml` を直接編集してください。
