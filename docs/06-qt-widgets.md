
# Qt Widgets Integration

Jekt builds **Qt Widgets** code-generation rules for **Qt 5** and **Qt 6** using Qt's `moc`, `uic`, and `rcc` together with Qt `.pc` files from `pkgconf`. The implementation is split between `src/qt.rs` (detection and planning) and `src/ninja_qt.rs` (rule and edge emission).

Qt Quick / QML is not supported: `.qml` files are not discovered, `QML_ELEMENT` and related macros are not detected, and `qmltyperegistrar` / `qmlcachegen` are not invoked. `Qt6Quick` / `Qt6Qml` can still be listed as ordinary `pkgconf` dependencies, but QML compilation and registration are left to the user.

## Verification Status

- `tests/qt6_widgets.rs` builds and runs a minimal Qt 6 Widgets application offscreen and passes locally on Arch Linux (Qt 6.12.1) and in the Windows MSYS2 UCRT64 CI job (Qt 6.12.1, GCC 16.2.0, Rust 1.101.0, `ninja 1.13.2`, `pkgconf 3.0.11`, no `SKIP`). On Debian stable with Qt 5.15.15 and Qt 6.8.2 installed side by side (`pkgconf 1.8.1`, `rustc 1.101.0`, `/usr/lib/qt6/libexec`), the full test suite and `cargo clippy --all-targets --locked -- -D warnings` pass on `3bc4528`; `tests/qt6_widgets.rs` and `tests/qt_inline_moc.rs` run offscreen with no `SKIP`.
- `.github/workflows/ci.yml` configures a dedicated Ubuntu `qt6-widgets` job; it passes on `3bc4528`.

## Development Packages and Quick Setup

Make sure the Qt development headers and tools (`moc`, `uic`, `rcc`) are installed:

| Distribution | Qt 5 | Qt 6 |
| --- | --- | --- |
| Arch Linux | `qt5-base` | `qt6-base` |
| Debian / Ubuntu | `qtbase5-dev`, `qtbase5-dev-tools` | `qt6-base-dev`, `qt6-base-dev-tools` |
| MSYS2 UCRT64 | Not covered on Windows CI in `v0.2.0` | `mingw-w64-ucrt-x86_64-qt6-base` |

On Debian / Ubuntu, `moc`, `uic`, and `rcc` are packaged separately in `qtbase5-dev-tools` / `qt6-base-dev-tools`. If tools are missing or mixed Qt 5 / Qt 6 versions conflict, see [Troubleshooting](07-troubleshooting.md).

To scaffold a new Qt Widgets project, pick one of the four templates (see [`new` / `init`](03-usage/01-new-init.md)):

```sh
jekt new my-app -t qt6-app
jekt new my-lib -t qt6-lib
jekt new legacy-app -t qt5-app
jekt new legacy-lib -t qt5-lib
```

## Enabling Qt Widgets

- Writing an explicit `[qt]` table enables Qt Widgets tool discovery (`moc`, `uic`, `rcc`). Defaults are `enabled = true`, `version = "6"`, and `modules = ["Widgets"]`. Each module adds a dependency named `Qt<version><module>`.
- If `[qt]` is absent and any key in `[dependencies]` or `[private-dependencies]` starts with `Qt5` or `Qt6`, Qt is auto-detected:
  - If at least one `Qt5*` dependency exists, `version = "5"`; otherwise `"6"`.
  - Auto-detected `modules` is empty (`[]`), so existing dependency keys are used as-is.
- Setting `[qt].enabled = false` disables Qt tool discovery and generation.
- When both Qt 5 and Qt 6 are installed, pin `version = "6"` (or `"5"`) explicitly in `[qt]` if auto-detection does not match what you want.

See [Manifest Reference (`[qt]`)](05-manifest.md#qt) for the full schema. Adding or removing Qt module dependencies with [`pkg-add` / `pkg-remove`](03-usage/05-pkg-add-remove.md) prints a warning or hint when `[qt]` settings may need attention.

## Tool Discovery

`moc`, `uic`, and `rcc` are resolved in this order:

1. Query `libexecdir`, `host_bins`, and `bindir` from `pkgconf --variable=<var> Qt<version>Core`.
2. Check those candidate directories for executable files.
3. Search `$PATH` for `<tool>-qt<version>`, then `<tool>` (without invoking external `which`).

On Windows (MSYS2 UCRT64), tool lookup also resolves `<tool>.exe`; on Linux it relies on `Qt<version>Core.pc` variables or `$PATH`; see [Limitations and Roadmap](08-limitations-and-roadmap.md) for Windows notes. If a tool is missing, Jekt reports an error such as `Could not find Qt5 'moc' ...`.

## Header MOC

- Jekt scans headers under `src/` and `include/` and registers headers containing Qt macros in `moc_headers`.
- Macro detection uses a lexer that ignores comments, string literals, character literals, and C++ raw string literals:
  - Recognized exact identifiers are `Q_OBJECT`, `Q_GADGET`, `Q_NAMESPACE`, and `Q_NAMESPACE_EXPORT`.
  - `MY_Q_OBJECT`, `Q_OBJECT_FAKE`, comments, strings, and raw strings are not detected.
  - C++ raw strings support `R"`, `u8R"`, `uR"`, `UR"`, and `LR"`. The character immediately before the prefix must not be an identifier character, and delimiters are 0 to 16 characters before `(` excluding whitespace, `\`, and `)`.
  - `#if 0` and `#ifdef` are not evaluated; macros inside disabled preprocessor regions are still detected.
- `moc_headers` is sorted and deduplicated.
- Standard header MOC output is `target/<profile>/qt/moc/moc_<flat_id>.cc`, compiled to `target/<profile>/obj/<package>/qt_moc/moc_<flat_id>.o`. `flat_id` is the project-relative path without its extension, with `/`, `\`, and `-` replaced by `_`.

## `.ui` and `.qrc`

- Inputs are `.ui` and `.qrc` files under `src/`, `ui/`, and `resources/`. Only `.ui` and `.qrc` are scanned; `.qml` is ignored.
- `.ui` files generate `target/<profile>/qt/ui/ui_<stem>.h` via `qt_uic_<prefix>`, and `-I<qt/ui>` is added when Qt and `.ui` files are present.
- `.qrc` files generate `target/<profile>/qt/rcc/qrc_<flat_id>.cc` via `qt_rcc_<prefix>`, compiled to `target/<profile>/obj/<package>/qt_rcc/qrc_<flat_id>.o`. The `.qrc` file is passed to `rcc` as-is; `.qml` files referenced by it are not discovered or processed separately.
- Generated UI headers are attached to affected compilation edges as order-only dependency `|| ui_*.h`. Header MOC and RCC compilation edges receive the same order-only dependency.

## Inline `<stem>.moc`

Jekt generates inline MOC when a source file itself contains a macro such as `Q_OBJECT` and includes a `.moc` file with the same stem:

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

- Scanned sources are C++ files under `src/` (including files directly under `src/bin/*` and `src/main.*`), `examples/<name>.<ext>` / `examples/<name>/main.<ext>`, and recursive sources under `tests/`. `.c` files are excluded.
- Explicit `[[bin]]` sources located outside `src/`, and files nested under `examples/<name>/` other than `main.*`, are not scanned for inline `.moc`.
- The only recognized include is the quoted form `#include "<source-stem>.moc"` (whitespace after `#` and around `include` is accepted). `<...>`, `.moc` paths with directories, and `moc_<stem>.cpp` are not handled by `detect_inline_moc`.
- Output is written to `target/<profile>/qt/moc_inline/<source_flat_id>/<stem>.moc`. Jekt does not emit a separate compilation edge or `.o` for the generated `.moc`.
- The owning source's compilation edge receives implicit dependency `| <moc_out>`; when UI dependencies exist, the order is `| <moc_out> || <ui_headers>`. Outputs are sorted and deduplicated.
- Exactly one `-I<source_moc_dir>` is added to the source compilation edge. `src_sources` and binaries build on `includes`; `examples/` and `tests/` build on `dev_includes`. The global `includes` / `dev_includes` variables themselves are unchanged.
- In `compile_commands.json`, the source compilation entry reflects `-I<source_moc_dir>`, while the `.moc` file does not appear as a standalone translation unit.

## Header MOC Inlining with `#include "moc_<stem>.cpp"`

A shared `src/` implementation file can include the generated MOC for a project header directly (useful for Pimpl patterns):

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

### Detection and Path Normalization

- Only quoted `#include "..."` directives are considered; `<...>` is ignored.
- `\` is normalized to `/`, and `.` / `..` are collapsed safely. Paths escaping the project root or containing empty segments are rejected.
- Only final file names matching `moc_<non-empty-stem>.cpp` are accepted. `moc_.cpp`, `my_moc_foo.cpp`, and `moc_foo.cc` are ignored.
- Results are sorted and deduplicated.

### Resolution Rules

`plan_header_moc_inlines` resolves against `moc_headers` as follows:

- **With a directory** (such as `sub/moc_widget.cpp`): looks for headers whose normalized path without extension matches `<includer_dir>/<dir>/<stem>`, `src/<dir>/<stem>`, `include/<dir>/<stem>`, or project-root `<dir>/<stem>`.
- **Without a directory** (`moc_widget.cpp`): prefers headers in the same directory as the including source; if none exist, searches all `moc_headers` for the same header stem.

### Errors and Warnings

- Two or more matching candidates produce an ambiguity error listing the candidates (for example, `Ambiguous header MOC include ...`).
- Two different shared `src/` sources inlining the same header produce a duplicate error naming the header and both sources.
- Inlining from binary entries (sources in `bin_entry_set`, such as `[[bin]]` and direct `src/bin/*` convention binaries), `examples/`, or `tests/` is an error. Nested shared sources under `src/bin/`, such as `src/bin/sub/*.cpp`, are allowed.
- If no `moc_headers` match exists but a matching non-Qt header exists under `src/` or `include/`, Jekt prints a warning and leaves the include to the compiler.
- If no matching header exists at all, Jekt passes the include through silently to the compiler.

### Generation and Suppression

- For inlined headers, the normal `target/<profile>/qt/moc/moc_<flat_id>.cc` generation and addition to `extra_qt_objs` are suppressed.
- Inline output is generated at `target/<profile>/qt/moc_inline/<source_flat_id>/<included>` via `build ...: qt_moc_<prefix> <header>`.
- The owning source's compilation edge receives sorted/deduplicated implicit dependencies `| <out1> <out2>` for all assigned outputs, followed by `|| <ui_headers>` when UI dependencies exist. Exactly one `-I<source_moc_dir>` is added.
- Inlined `moc_*.cpp` files are not emitted as standalone translation units in `compile_commands.json`.
- Generated header MOC files include the header itself, so headers must use `#pragma once` or an include guard.

## Known Limitations

See [Troubleshooting](07-troubleshooting.md) for missing-tool and mixed Qt 5 / Qt 6 setup issues, and [Limitations and Roadmap](08-limitations-and-roadmap.md) for `qt_moc` limitations, non-goals, and Windows notes.
