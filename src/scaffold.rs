use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

use crate::cli::{InitArgs, NewArgs, ScaffoldOpts};
use crate::user_config::{
  LoadedConfig, TemplateKind, TestFramework, WhenExists, filter_builtin_collisions, load_config, normalize_file_path,
  resolve_extra_files, resolve_main, resolve_test_framework, test_framework_dev_dependencies, test_framework_note,
  validate_config,
};

pub(crate) fn sanitize_ident(name: &str) -> String {
  let mut out = String::new();
  for (idx, ch) in name.chars().enumerate() {
    if ch.is_ascii_alphanumeric() || ch == '_' {
      if idx == 0 && ch.is_ascii_digit() {
        out.push('_');
      }
      out.push(ch);
    } else {
      out.push('_');
    }
  }
  if out.is_empty() { "project".to_string() } else { out }
}

struct PlannedFile {
  path: String,
  content: Vec<u8>,
  executable: bool,
  overwrite: bool,
}

struct ScaffoldPlan {
  files: Vec<PlannedFile>,
  messages: Vec<String>,
}

struct ScaffoldContext<'a> {
  project_dir: &'a Path,
  pkg_name: &'a str,
  opts: &'a ScaffoldOpts,
  kind: TemplateKind,
  loaded: Option<&'a LoadedConfig>,
  is_init: bool,
  overwrite: bool,
}

fn load_scaffold_config(opts: &ScaffoldOpts) -> Result<Option<LoadedConfig>, String> {
  let xdg = env::var_os("XDG_CONFIG_HOME");
  let home = env::var_os("HOME");
  let loaded = load_config(opts.config.as_deref(), opts.no_user_config, xdg.as_deref(), home.as_deref())?;
  if let Some(ref loaded) = loaded {
    validate_config(&loaded.config)?;
  }
  Ok(loaded)
}

fn existing_main_file(project_dir: &Path) -> Option<PathBuf> {
  let src_dir = project_dir.join("src");
  let entries = fs::read_dir(&src_dir).ok()?;
  let mut found: Vec<PathBuf> = entries
    .filter_map(Result::ok)
    .map(|entry| entry.path())
    .filter(|path| {
      path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("main.")) && path.is_file()
    })
    .collect();
  found.sort();
  found.into_iter().next()
}

fn build_manifest(pkg_name: &str, opts: &ScaffoldOpts, kind: TemplateKind, dev_deps: &[(&str, &str)]) -> String {
  let mut lines = vec![
    "[package]".to_string(),
    format!("name = \"{pkg_name}\""),
    "version = \"0.1.0\"".to_string(),
    format!("std = \"{}\"", opts.std),
    format!("c-std = \"{}\"", opts.c_std),
    String::new(),
  ];

  match kind {
    TemplateKind::HeaderOnly => {
      lines.extend([
        "[lib]".to_string(),
        "kind = \"header-only\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    TemplateKind::Lib | TemplateKind::CLib | TemplateKind::Qt6Lib | TemplateKind::Qt5Lib => {
      lines.extend([
        "[lib]".to_string(),
        "kind = \"static\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    _ => {}
  }

  if let Some(qt_version) = kind.qt_major() {
    lines.extend([
      "[qt]".to_string(),
      "enabled = true".to_string(),
      format!("version = \"{qt_version}\""),
      "modules = [\"Widgets\", \"Gui\", \"Core\"]".to_string(),
      String::new(),
    ]);
  }

  lines.extend([
    "[build]".to_string(),
    "pedantic = false".to_string(),
    "werror = false".to_string(),
    String::new(),
    "[dependencies]".to_string(),
    String::new(),
  ]);
  if !dev_deps.is_empty() {
    lines.push("[dev-dependencies]".to_string());
    for (name, req) in dev_deps {
      lines.push(format!("{name} = \"{req}\""));
    }
    lines.push(String::new());
  }
  lines.extend([
    "[profile.dev]".to_string(),
    "opt-level = 0".to_string(),
    "debug = true".to_string(),
    String::new(),
    "[profile.release]".to_string(),
    "opt-level = 3".to_string(),
    "lto = true".to_string(),
    "strip = true".to_string(),
    String::new(),
  ]);
  lines.join("\n")
}

fn default_main_content(kind: TemplateKind, ident: &str, pkg_name: &str) -> String {
  match kind {
    TemplateKind::Bin => format!(
      "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nnamespace {ident} {{\n\nstd::string greeting() {{\n    return \"Hello from {pkg_name}!\";\n}}\n\n}}  // namespace {ident}\n\nint main() {{\n    std::cout << {ident}::greeting() << '\\n';\n    return 0;\n}}\n"
    ),
    TemplateKind::Qt6App | TemplateKind::Qt5App => format!(
      "#include \"{pkg_name}/main_window.hh\"\n\n#include <QApplication>\n\nint main(int argc, char* argv[]) {{\n    QApplication app(argc, argv);\n    {ident}::MainWindow window;\n    window.show();\n    return app.exec();\n}}\n"
    ),
    TemplateKind::CBin => format!(
      "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nconst char* {ident}_greeting(void) {{\n    return \"Hello from {pkg_name}!\";\n}}\n\nint main(void) {{\n    printf(\"%s\\n\", {ident}_greeting());\n    return 0;\n}}\n"
    ),
    TemplateKind::Mixed => format!(
      "#include \"{pkg_name}/core.h\"\n\n#include <iomanip>\n#include <iostream>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view msg = \"Hello from C + C++23!\";\n    const auto h = {ident}_fnv1a64(msg.data(), msg.size());\n    std::cout << msg << \" -> 0x\" << std::hex << h << '\\n';\n    return 0;\n}}\n"
    ),
    _ => String::new(),
  }
}

fn framework_test_source(framework: TestFramework) -> &'static str {
  match framework {
    TestFramework::Doctest => {
      "#define DOCTEST_CONFIG_IMPLEMENT_WITH_MAIN\n#include <doctest/doctest.h>\n\nTEST_CASE(\"basic\") {\n    CHECK(1 + 1 == 2);\n}\n"
    }
    TestFramework::Catch2 => "#include <catch2/catch_test_macros.hpp>\n\nTEST_CASE(\"basic\") {\n    REQUIRE(1 + 1 == 2);\n}\n",
    TestFramework::Gtest => "#include <gtest/gtest.h>\n\nTEST(BasicTest, Addition) {\n    EXPECT_EQ(1 + 1, 2);\n}\n",
    TestFramework::QtTest => {
      "#include <QtTest/QtTest>\n\nclass BasicTest : public QObject {\n    Q_OBJECT\n\nprivate slots:\n    void addition() {\n        QCOMPARE(1 + 1, 2);\n    }\n};\n\nQTEST_APPLESS_MAIN(BasicTest)\n#include \"basic_test.moc\"\n"
    }
    TestFramework::None => "",
  }
}

fn builtin_test_content(kind: TemplateKind, ident: &str, pkg_name: &str) -> Option<(&'static str, String)> {
  match kind {
    TemplateKind::Bin => Some((
      "tests/basic_test.cc",
      "#include <cassert>\n\nint main() {\n    assert(1 + 1 == 2);\n    return 0;\n}\n".to_string(),
    )),
    TemplateKind::Lib => Some((
      "tests/basic_test.cc",
      format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    assert({ident}::add(2, 3) == 5);\n    return 0;\n}}\n"
      ),
    )),
    TemplateKind::HeaderOnly => Some((
      "tests/basic_test.cc",
      format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    static_assert({ident}::add(2, 3) == 5);\n    assert({ident}::add(-1, 1) == 0);\n    return 0;\n}}\n"
      ),
    )),
    TemplateKind::Qt6Lib | TemplateKind::Qt5Lib => Some((
      "tests/basic_test.cc",
      format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    {ident}::Counter counter;\n    int seen = 0;\n    QObject::connect(&counter, &{ident}::Counter::valueChanged, [&seen](int value) {{ seen = value; }});\n    counter.increment();\n    assert(counter.value() == 1);\n    assert(seen == 1);\n    return 0;\n}}\n"
      ),
    )),
    TemplateKind::CBin => Some((
      "tests/basic_test.c",
      "#include <assert.h>\n\nint main(void) {\n    assert(1 + 1 == 2);\n    return 0;\n}\n".to_string(),
    )),
    TemplateKind::CLib => Some((
      "tests/basic_test.c",
      format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <assert.h>\n\nint main(void) {{\n    assert({ident}_add(2, 3) == 5);\n    return 0;\n}}\n"
      ),
    )),
    TemplateKind::Mixed => Some((
      "tests/basic_test.cc",
      format!(
        "#include \"{pkg_name}/core.h\"\n\n#include <cassert>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view empty = \"\";\n    assert({ident}_fnv1a64(empty.data(), empty.size()) == 14695981039346656037ULL);\n    return 0;\n}}\n"
      ),
    )),
    TemplateKind::Qt6App | TemplateKind::Qt5App => None,
  }
}

fn build_plan(ctx: &ScaffoldContext<'_>) -> Result<ScaffoldPlan, String> {
  let config = ctx.loaded.map(|loaded| &loaded.config);
  let base_dir = ctx.loaded.map(|loaded| loaded.base_dir.as_path()).unwrap_or_else(|| Path::new("."));
  let home = env::var_os("HOME");
  let mut messages = Vec::new();

  let (framework, framework_warnings) = resolve_test_framework(ctx.opts.test_framework.as_deref(), config, ctx.kind)?;
  messages.extend(framework_warnings);
  let (resolved_main, main_warnings) = resolve_main(config, ctx.kind, ctx.pkg_name, base_dir, home.as_deref())?;
  messages.extend(main_warnings);
  if let Some(note) = test_framework_note(framework, ctx.kind) {
    messages.push(note);
  }

  let mut skip_main = false;
  if ctx.is_init
    && !ctx.overwrite
    && let Some(existing) = existing_main_file(ctx.project_dir)
  {
    skip_main = true;
    if resolved_main.as_ref().is_some_and(|main| main.customized) {
      messages.push(format!(
        "info: skipping [new.main] customization because {} already exists",
        existing.display()
      ));
    }
  }

  let ident = sanitize_ident(ctx.pkg_name);
  let upper_guard = ident.to_ascii_uppercase();
  let inc_pkg_dir = format!("include/{}", ctx.pkg_name);
  let dev_deps = test_framework_dev_dependencies(framework, ctx.kind);

  let mut builtin_paths = BTreeSet::new();
  let mut files: Vec<PlannedFile> = Vec::new();
  let mut add_builtin = |path: String, content: Vec<u8>| {
    builtin_paths.insert(path.clone());
    files.push(PlannedFile {
      path,
      content,
      executable: false,
      overwrite: ctx.overwrite,
    });
  };

  add_builtin(".gitignore".to_string(), b"/target/\n/compile_commands.json\n".to_vec());
  add_builtin(
    "Jekt.toml".to_string(),
    build_manifest(ctx.pkg_name, ctx.opts, ctx.kind, &dev_deps).into_bytes(),
  );

  if ctx.kind.is_main_bearing() && !skip_main {
    let extension = resolved_main
      .as_ref()
      .map(|main| main.extension.clone())
      .unwrap_or_else(|| ctx.kind.default_main_extension().expect("main-bearing template").to_string());
    let content = match resolved_main.as_ref().and_then(|main| main.content.clone()) {
      Some(bytes) => bytes,
      None => default_main_content(ctx.kind, &ident, ctx.pkg_name).into_bytes(),
    };
    add_builtin(format!("src/main.{extension}"), content);
  }

  let test_file = if framework != TestFramework::None {
    Some((
      "tests/basic_test.cc".to_string(),
      framework_test_source(framework).to_string(),
    ))
  } else {
    builtin_test_content(ctx.kind, &ident, ctx.pkg_name).map(|(path, content)| (path.to_string(), content))
  };

  match ctx.kind {
    TemplateKind::Bin => {
      let header_hh = format!(
        "#pragma once\n\n#include <string>\n\nnamespace {ident} {{\n\nstd::string greeting();\n\n}}  // namespace {ident}\n"
      );
      add_builtin(format!("{inc_pkg_dir}/{}.hh", ctx.pkg_name), header_hh.into_bytes());
    }
    TemplateKind::Lib => {
      let header_hh = format!("#pragma once\n\nnamespace {ident} {{\n\nint add(int a, int b);\n\n}}  // namespace {ident}\n");
      add_builtin(format!("{inc_pkg_dir}/{}.hh", ctx.pkg_name), header_hh.into_bytes());
      let lib_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\nnamespace {ident} {{\n\nint add(int a, int b) {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("src/lib.cc".to_string(), lib_cc.into_bytes());
      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"add(2, 3) = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("examples/basic.cc".to_string(), example_cc.into_bytes());
    }
    TemplateKind::HeaderOnly => {
      let header_hh = format!(
        "#pragma once\n\nnamespace {ident} {{\n\nconstexpr int add(int a, int b) noexcept {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n"
      );
      add_builtin(format!("{inc_pkg_dir}/{}.hh", ctx.pkg_name), header_hh.into_bytes());
      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"{pkg_name}: 2 + 3 = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("examples/basic.cc".to_string(), example_cc.into_bytes());
    }
    TemplateKind::Qt6App | TemplateKind::Qt5App => {
      let win_hh = format!(
        "#pragma once\n\n#include <QMainWindow>\n\nnamespace {ident} {{\n\nclass MainWindow : public QMainWindow {{\n    Q_OBJECT\n\npublic:\n    explicit MainWindow(QWidget* parent = nullptr);\n    ~MainWindow() override = default;\n}};\n\n}}  // namespace {ident}\n"
      );
      add_builtin(format!("{inc_pkg_dir}/main_window.hh"), win_hh.into_bytes());
      let win_cc = format!(
        "#include \"{pkg_name}/main_window.hh\"\n\n#include <QLabel>\n\nnamespace {ident} {{\n\nMainWindow::MainWindow(QWidget* parent) : QMainWindow(parent) {{\n    setWindowTitle(\"{pkg_name}\");\n    resize(640, 400);\n\n    auto* label = new QLabel(\"Hello from {pkg_name}!\", this);\n    label->setAlignment(Qt::AlignCenter);\n    setCentralWidget(label);\n}}\n\n}}  // namespace {ident}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("src/main_window.cc".to_string(), win_cc.into_bytes());
    }
    TemplateKind::Qt6Lib | TemplateKind::Qt5Lib => {
      let header_hh = format!(
        "#pragma once\n\n#include <QObject>\n\nnamespace {ident} {{\n\nclass Counter : public QObject {{\n    Q_OBJECT\n\npublic:\n    explicit Counter(QObject* parent = nullptr);\n    int value() const;\n    void increment();\n\nsignals:\n    void valueChanged(int value);\n\nprivate:\n    int value_ = 0;\n}};\n\n}}  // namespace {ident}\n"
      );
      add_builtin(format!("{inc_pkg_dir}/{}.hh", ctx.pkg_name), header_hh.into_bytes());
      let lib_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\nnamespace {ident} {{\n\nCounter::Counter(QObject* parent) : QObject(parent) {{}}\n\nint Counter::value() const {{\n    return value_;\n}}\n\nvoid Counter::increment() {{\n    ++value_;\n    emit valueChanged(value_);\n}}\n\n}}  // namespace {ident}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("src/lib.cc".to_string(), lib_cc.into_bytes());
      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <QCoreApplication>\n#include <iostream>\n\nint main(int argc, char* argv[]) {{\n    QCoreApplication app(argc, argv);\n    {ident}::Counter counter;\n    QObject::connect(&counter, &{ident}::Counter::valueChanged, [](int value) {{\n        std::cout << \"valueChanged: \" << value << '\\n';\n    }});\n    counter.increment();\n    std::cout << \"counter = \" << counter.value() << '\\n';\n    return counter.value() == 1 ? 0 : 1;\n}}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("examples/basic.cc".to_string(), example_cc.into_bytes());
    }
    TemplateKind::CBin => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nconst char* {ident}_greeting(void);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      add_builtin(format!("{inc_pkg_dir}/{}.h", ctx.pkg_name), header_h.into_bytes());
    }
    TemplateKind::CLib => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nint {ident}_add(int a, int b);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      add_builtin(format!("{inc_pkg_dir}/{}.h", ctx.pkg_name), header_h.into_bytes());
      let lib_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\nint {ident}_add(int a, int b) {{\n    return a + b;\n}}\n",
        pkg_name = ctx.pkg_name
      );
      add_builtin("src/lib.c".to_string(), lib_c.into_bytes());
      let example_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nint main(void) {{\n    printf(\"%d\\n\", {ident}_add(2, 3));\n    return 0;\n}}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("examples/basic.c".to_string(), example_c.into_bytes());
    }
    TemplateKind::Mixed => {
      let header_h = format!(
        "#ifndef {upper_guard}_CORE_H\n#define {upper_guard}_CORE_H\n\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_CORE_H */\n"
      );
      add_builtin(format!("{inc_pkg_dir}/core.h"), header_h.into_bytes());
      let core_c = format!(
        "#include \"{pkg_name}/core.h\"\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len) {{\n    const uint8_t* bytes = (const uint8_t*)data;\n    uint64_t hash = 14695981039346656037ULL;\n    for (uint64_t i = 0; i < len; ++i) {{\n        hash ^= (uint64_t)bytes[i];\n        hash *= 1099511628211ULL;\n    }}\n    return hash;\n}}\n",
        pkg_name = ctx.pkg_name,
      );
      add_builtin("src/core.c".to_string(), core_c.into_bytes());
    }
  }

  if let Some((test_path, test_content)) = test_file {
    add_builtin(test_path, test_content.into_bytes());
  }

  let default_when_exists = if ctx.is_init { WhenExists::Skip } else { WhenExists::Error };
  let extra_files = resolve_extra_files(config, ctx.kind, ctx.pkg_name, base_dir, home.as_deref(), default_when_exists)?;
  let (kept_extra, collision_notices) = filter_builtin_collisions(extra_files, &builtin_paths)?;
  messages.extend(collision_notices);

  for extra in kept_extra {
    let dest = ctx.project_dir.join(&extra.path);
    if fs::symlink_metadata(&dest).is_ok() {
      match extra.when_exists {
        WhenExists::Error => {
          return Err(format!(
            "[[new.files]] path '{}' already exists in the destination (set when_exists = \"skip\" to keep the existing file)",
            extra.path
          ));
        }
        WhenExists::Skip => {
          messages.push(format!("Skipping [[new.files]] path '{}': file already exists", extra.path));
          continue;
        }
      }
    }
    files.push(PlannedFile {
      path: normalize_file_path(&extra.path)?,
      content: extra.content,
      executable: extra.executable,
      overwrite: false,
    });
  }

  Ok(ScaffoldPlan { files, messages })
}

fn write_planned_files(project_dir: &Path, files: &[PlannedFile]) -> Result<(), String> {
  for file in files {
    let dest = project_dir.join(&file.path);
    if fs::symlink_metadata(&dest).is_ok() && !file.overwrite {
      println!("Skipping existing file: {}", dest.display());
      continue;
    }
    if let Some(parent) = dest.parent() {
      fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
    }
    fs::write(&dest, &file.content).map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
    if file.executable {
      set_executable(&dest)?;
    }
  }
  Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
  use std::os::unix::fs::PermissionsExt;
  fs::set_permissions(path, fs::Permissions::from_mode(0o755))
    .map_err(|e| format!("Failed to set executable permissions on {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
  Ok(())
}

fn finish_git_init(project_dir: &Path) {
  let inside_git = Command::new("git")
    .args(["rev-parse", "--is-inside-work-tree"])
    .current_dir(project_dir)
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false);
  if !inside_git {
    let _ = Command::new("git")
      .arg("init")
      .current_dir(project_dir)
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status();
  }
}

fn kind_label(kind: TemplateKind) -> &'static str {
  match kind {
    TemplateKind::Bin => "C++ binary (application)",
    TemplateKind::Lib => "C++ library",
    TemplateKind::HeaderOnly => "header-only C++ library",
    TemplateKind::Qt6App => "Qt 6 Widgets C++ application",
    TemplateKind::Qt6Lib => "Qt 6 Widgets C++ library",
    TemplateKind::Qt5App => "Qt 5 Widgets C++ application",
    TemplateKind::Qt5Lib => "Qt 5 Widgets C++ library",
    TemplateKind::CBin => "C binary (application)",
    TemplateKind::CLib => "C library",
    TemplateKind::Mixed => "hybrid C/C++ application",
  }
}

pub(crate) fn scaffold_new_project(args: &NewArgs) -> Result<(), String> {
  let project_dir = PathBuf::from(&args.name);
  let existed_before = project_dir.exists();
  if existed_before {
    let is_non_empty =
      !project_dir.is_dir() || fs::read_dir(&project_dir).map(|mut entries| entries.next().is_some()).unwrap_or(true);
    if is_non_empty {
      return Err(format!(
        "Destination '{}' already exists and is not empty",
        project_dir.display()
      ));
    }
  }

  let pkg_name = project_dir
    .file_name()
    .and_then(|name| name.to_str())
    .filter(|name| !name.is_empty())
    .ok_or_else(|| format!("Invalid project name: '{}'", args.name))?
    .to_string();

  let loaded = load_scaffold_config(&args.scaffold)?;
  let kind = TemplateKind::from(args.scaffold.resolve_template());
  let ctx = ScaffoldContext {
    project_dir: &project_dir,
    pkg_name: &pkg_name,
    opts: &args.scaffold,
    kind,
    loaded: loaded.as_ref(),
    is_init: false,
    overwrite: true,
  };
  let plan = build_plan(&ctx)?;
  for message in &plan.messages {
    eprintln!("{message}");
  }

  if !existed_before {
    fs::create_dir_all(&project_dir).map_err(|e| format!("Failed to create project directory: {e}"))?;
  }
  if let Err(err) = write_planned_files(&project_dir, &plan.files) {
    if !existed_before {
      let _ = fs::remove_dir_all(&project_dir);
    }
    return Err(err);
  }

  finish_git_init(&project_dir);
  println!("Created {} `{pkg_name}` package", kind_label(kind));
  Ok(())
}

pub(crate) fn scaffold_init_project(args: &InitArgs) -> Result<(), String> {
  let project_dir = env::current_dir().map_err(|e| e.to_string())?;
  let toml_path = project_dir.join("Jekt.toml");
  if toml_path.exists() && !args.force {
    return Err("Jekt.toml already exists in this directory (use --force to overwrite)".to_string());
  }

  let pkg_name = if let Some(ref explicit) = args.name {
    explicit.clone()
  } else {
    project_dir
      .file_name()
      .and_then(|name| name.to_str())
      .filter(|name| !name.is_empty())
      .unwrap_or("app")
      .to_string()
  };

  let loaded = load_scaffold_config(&args.scaffold)?;
  let kind = TemplateKind::from(args.scaffold.resolve_template());
  let ctx = ScaffoldContext {
    project_dir: &project_dir,
    pkg_name: &pkg_name,
    opts: &args.scaffold,
    kind,
    loaded: loaded.as_ref(),
    is_init: true,
    overwrite: args.force,
  };
  let plan = build_plan(&ctx)?;
  for message in &plan.messages {
    eprintln!("{message}");
  }
  write_planned_files(&project_dir, &plan.files)?;

  finish_git_init(&project_dir);
  println!("Created {} `{pkg_name}` package", kind_label(kind));
  Ok(())
}
