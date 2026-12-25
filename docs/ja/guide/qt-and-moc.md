# Qt Widgets と MOC

Jekt は Qt の `moc`、`uic`、`rcc` と `pkgconf` の Qt `.pc` を利用して Qt Widgets のコード生成ルールを組み立てます。実装は `src/qt.rs`（検出・計画）と `src/ninja_qt.rs`（ルール・エッジ生成）に分かれています。

Jekt の対象は Qt 5 / Qt 6 の **Qt Widgets** アプリケーションです。Qt Quick / QML には対応していません。`.qml` の探索、`QML_ELEMENT` などのマクロ検出、`qmltyperegistrar` / `qmlcachegen` の実行は行いません。`Qt6Quick` / `Qt6Qml` を通常の `pkgconf` 依存として指定することはできますが、QML のコンパイルと登録は利用者側で行う必要があります。

Qt 6 Widgets の検証状況: `tests/qt6_widgets.rs` は最小の Qt 6 Widgets アプリケーションをオフスクリーンでビルド・実行し、Qt 6.12.1 のホスト上でローカルに通過しています。CI には `.github/workflows/ci.yml` に Ubuntu の Qt 6 Widgets ジョブを設定済みですが、初回の実 CI 実行はまだです。

## Qt Widgets の有効化

- 明示的に `[qt]` テーブルを書くと Qt Widgets のツール探索（`moc` / `uic` / `rcc`）が有効になります。
- `[qt]` がない場合は、`[dependencies]` / `[private-dependencies]` のキーが `Qt5` または `Qt6` で始まっていれば自動検出されます。
  - `Qt5*` が 1 つでもあれば `version = "5"`、なければ `"6"` です。
  - 自動検出時の `modules` は空で、既存の依存キーをそのまま使います。
- `[qt].enabled = false` にすると Qt ツールの探索と生成を無効にします。
- 明示的な `[qt]` の既定は `enabled = true`、`version = "6"`、`modules = ["Widgets"]` です。各モジュールは `Qt<version><module>` という依存を追加します。

## ツールの探索

`moc` / `uic` / `rcc` は次の順で解決されます。

1. `pkgconf --variable=<var> Qt<version>Core` の `libexecdir`、`host_bins`、`bindir` を調べる。
2. 見つかったディレクトリ内の実行可能ファイルを確認する。
3. `$PATH` から `<tool>-qt<version>`、次に `<tool>` を探す（外部の `which` は使わない）。

見つからない場合はエラーになります（例: `Could not find Qt5 'moc' ...`）。

## ヘッダー MOC

- `src/` と `include/` 配下のヘッダーを走査し、Qt マクロを含むものを `moc_headers` に登録します。
- マクロ検出はコメント・文字列・文字リテラル・C++ 生文字列を除外するレキサー方式です。
  - 対象は完全な識別子 `Q_OBJECT`、`Q_GADGET`、`Q_NAMESPACE`、`Q_NAMESPACE_EXPORT` です。
  - `MY_Q_OBJECT`、`Q_OBJECT_FAKE`、コメント内、文字列内、生文字列内は検出しません。
  - C++ 生文字列は `R"`, `u8R"`, `uR"`, `UR"`, `LR"` に対応します。プレフィックスの直前が識別子文字でないことを確認し、デリミタは `(` の前の 0〜16 文字（空白、`\`、`)` を除く）です。
  - `#if 0` や `#ifdef` は評価されません。無効化されたプリプロセッサ条件内のマクロも検出対象になります。
- `moc_headers` はソート後に重複除去されます。
- 通常のヘッダー MOC 出力は `target/<profile>/qt/moc/moc_<flat_id>.cc`、オブジェクトは `target/<profile>/obj/<package>/qt_moc/moc_<flat_id>.o` です。`flat_id` はプロジェクト相対パスから拡張子を除き、`/`、`\`、`-` を `_` に置換したものです。

## `.ui` と `.qrc`

- `.ui` は `qt_uic_<prefix>` で `target/<profile>/qt/ui/ui_<stem>.h` を生成し、Qt と `.ui` がある場合は `-I<qt/ui>` が追加されます。
- `.qrc` は `qt_rcc_<prefix>` で `target/<profile>/qt/rcc/qrc_<flat_id>.cc` を生成し、`target/<profile>/obj/<package>/qt_rcc/qrc_<flat_id>.o` にコンパイルされます。`.qrc` はそのまま `rcc` に渡され、内部で参照される `.qml` は個別に探索・処理されません。
- 生成された UI ヘッダーは対象コンパイルエッジに順序依存 `|| ui_*.h` として付きます。ヘッダー MOC / RCC のコンパイルエッジにも同じ順序依存が付きます。
- `src/`、`ui/`、`resources/` の `.ui` / `.qrc` が対象です。探索されるのは `.ui` と `.qrc` のみで、`.qml` は無視されます。

## インライン `<stem>.moc`

ソースファイル自身に `Q_OBJECT` などのマクロがあり、同じ stem の `.moc` をインクルードしている場合にインライン MOC を生成します。

```cpp
// src/widget.cpp
#include "widget.hh"

class Local : public QObject {
  Q_OBJECT
public:
  Local() = default;
};

#include "widget.moc"
```

- 探索対象は `src/` 配下の C++ ソース（`src/bin/*` の直下と `src/main.*` を含む）、`examples/<name>.<ext>` / `examples/<name>/main.<ext>`、`tests/` 配下の再帰的なソースです。`.c` は対象外です。
- 明示的な `[[bin]]` のうち `src/` 外にあるソース、および `examples/<name>/` 配下の `main.*` 以外のネストしたファイルはインライン `.moc` の走査対象外です。
- 認識するインクルードは引用符付きの `#include "<source-stem>.moc"` のみです（`#` の後の空白、`include` 前後の空白は許容）。`<...>`、相対パス付き `.moc`、`moc_<stem>.cpp` は `detect_inline_moc` の対象外です。
- 生成先は `target/<profile>/qt/moc_inline/<source_flat_id>/<stem>.moc` です。生成された `.moc` 用のコンパイルエッジや `.o` は作りません。
- 所有ソースのコンパイルエッジには暗黙依存 `| <moc_out>` が付き、UI 依存がある場合は `| <moc_out> || <ui_headers>` の順になります。出力はソート・重複排除されます。
- ソースコンパイルエッジには `-I<source_moc_dir>` が 1 つだけ追加されます。`src_sources` とバイナリは `includes`、`examples/` と `tests/` は `dev_includes` をベースにします。グローバルの `includes` / `dev_includes` 自体は変更しません。
- `compile_commands.json` にはソースコンパイルエントリの `-I<source_moc_dir>` が反映され、`.moc` そのものは独立した TU として現れません。

## `#include "moc_<stem>.cpp"` によるヘッダー MOC のインライン化

共有 `src/` の実装ファイルから、プロジェクト内ヘッダーの生成 MOC を直接インクルードできます。Pimpl パターンなどで使います。

```cpp
// src/widget.h
#pragma once
#include <QObject>
#include <memory>

class WidgetPrivate;

class Widget : public QObject {
  Q_OBJECT
public:
  explicit Widget(QObject *parent = nullptr);
  ~Widget();
  int value() const;

private:
  std::unique_ptr<WidgetPrivate> d;
};
```

```cpp
// src/widget.cpp
#include "widget.h"

class WidgetPrivate {
public:
  int value = 42;
};

Widget::Widget(QObject *parent)
  : QObject(parent), d(std::make_unique<WidgetPrivate>()) {}
Widget::~Widget() = default;
int Widget::value() const { return d->value; }

#include "moc_widget.cpp"
```

### 検出とパス正規化

- 引用符付きの `#include "..."` だけを対象にします。`<...>` は無視されます。
- `\` は `/` に正規化し、`.` と `..` を安全に畳み込みます。ルートの外へ出るパスや空セグメントを含むパスは拒否されます。
- 最終ファイル名が `moc_<空でないstem>.cpp` に一致するものだけを採用します。`moc_.cpp`、`my_moc_foo.cpp`、`moc_foo.cc` は対象外です。
- 結果はソート・重複排除されます。

### 解決ルール

`plan_header_moc_inlines` は `moc_headers` に対して次の順で解決します。

- **ディレクトリ付き**（`sub/moc_widget.cpp` など）: `<includer_dir>/<dir>/<stem>`、`src/<dir>/<stem>`、`include/<dir>/<stem>`、プロジェクトルートの `<dir>/<stem>` と一致するヘッダー（拡張子を除いた正規化パス）を探します。
- **ディレクトリなし**（`moc_widget.cpp`）: まずインクルード元と同じディレクトリのヘッダーを優先し、なければ全 `moc_headers` から同じヘッダー stem を探します。

### エラーと警告

- 候補が 2 つ以上ある場合は、候補を列挙した曖昧エラーになります（例: `Ambiguous header MOC include ...`）。
- 異なる共有 `src/` ソースが同じヘッダーをインライン化しようとすると、ヘッダーと両ソースを挙げて重複エラーになります。
- バイナリエントリ（`bin_entry_set` に含まれるソース、`[[bin]]`、`src/bin/*` の直下）、`examples/`、`tests/` からのインライン化はエラーです。`src/bin/sub/*.cpp` のように `src/bin/` の下にネストした共有ソースは許可されます。
- 一致する `moc_headers` はないが、`src/` または `include/` に対応する非 Qt ヘッダーがある場合は、警告を出してコンパイラに任せます。
- 一致するヘッダーがまったくない場合は、何も言わずにコンパイラへ渡します。

### 生成と抑制

- インライン化されたヘッダーでは、通常の `target/<profile>/qt/moc/moc_<flat_id>.cc` 生成と `extra_qt_objs` への追加が抑制されます。
- インライン出力は `target/<profile>/qt/moc_inline/<source_flat_id>/<included>` に生成され、`build ...: qt_moc_<prefix> <header>` として定義されます。
- 所有ソースのコンパイルエッジには、割り当てられたすべての出力をソート・重複排除した暗黙依存 `| <out1> <out2>` が付き、UI 依存がある場合はその後に `|| <ui_headers>` が続きます。`-I<source_moc_dir>` は 1 つだけ追加されます。
- インライン化された `moc_*.cpp` は `compile_commands.json` に独立した TU として出力されません。
- 生成されたヘッダー MOC ファイルはヘッダー自身をインクルードします。ヘッダーには `#pragma once` またはインクルードガードを付けてください。

## Qt Widgets 関連の現在の制限

- `qt_moc` には `-std` が渡されません。
- `qt_moc` に depfile は設定されていないため、MOC が参照する推移的なヘッダー変更は自動追跡されません。
- ヘッダーごとの追加 `-I` は付与されません。
- `[dev-dependencies]` のインクルードフラグは `qt_moc` に渡されません。
- Qt Quick / QML には対応していません（`.qml` 探索、`QML_ELEMENT` 検出、`qmltyperegistrar`、`qmlcachegen` なし）。
- ツール探索は `.exe` を付加せず、`Qt<version>Core.pc` の変数または `$PATH` に依存します。Windows の注意点は [制限事項](../appendix/limitations.md) を参照してください。
