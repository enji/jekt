use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

use crate::cli::{InitArgs, NewArgs, ProjectTemplate, ScaffoldOpts};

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

pub(crate) fn write_scaffold_file(path: &Path, content: &str, overwrite: bool) -> Result<(), String> {
  if path.exists() && !overwrite {
    println!("Skipping existing file: {}", path.display());
    return Ok(());
  }
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
  }
  fs::write(path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

pub(crate) fn scaffold_new_project(args: &NewArgs) -> Result<(), String> {
  let project_dir = PathBuf::from(&args.name);
  if project_dir.exists() {
    let is_non_empty = fs::read_dir(&project_dir).map(|mut d| d.next().is_some()).unwrap_or(true);
    if is_non_empty {
      return Err(format!(
        "Destination '{}' already exists and is not empty",
        project_dir.display()
      ));
    }
  }

  let pkg_name = project_dir
    .file_name()
    .and_then(|n| n.to_str())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| format!("Invalid project name: '{}'", args.name))?
    .to_string();

  fs::create_dir_all(&project_dir).map_err(|e| format!("Failed to create project directory: {e}"))?;

  populate_project_files(&project_dir, &pkg_name, &args.scaffold, true)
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
      .and_then(|n| n.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("app")
      .to_string()
  };

  populate_project_files(&project_dir, &pkg_name, &args.scaffold, args.force)
}

pub(crate) fn populate_project_files(
  project_dir: &Path,
  pkg_name: &str,
  opts: &ScaffoldOpts,
  overwrite: bool,
) -> Result<(), String> {
  let template = opts.resolve_template();
  let qt_version = template.qt_version();
  let ident = sanitize_ident(pkg_name);
  let upper_guard = ident.to_ascii_uppercase();

  let inc_pkg_dir = project_dir.join("include").join(pkg_name);
  let src_dir = project_dir.join("src");
  let examples_dir = project_dir.join("examples");
  let tests_dir = project_dir.join("tests");

  fs::create_dir_all(&inc_pkg_dir).map_err(|e| format!("Failed to create include/: {e}"))?;
  fs::create_dir_all(&tests_dir).map_err(|e| format!("Failed to create tests/: {e}"))?;

  // .gitignore
  let gitignore = "/target/\n/compile_commands.json\n";
  write_scaffold_file(&project_dir.join(".gitignore"), gitignore, overwrite)?;

  // Build Jekt.toml
  let mut manifest_lines = vec![
    "[package]".to_string(),
    format!("name = \"{pkg_name}\""),
    "version = \"0.1.0\"".to_string(),
    format!("std = \"{}\"", opts.std),
    format!("c-std = \"{}\"", opts.c_std),
    String::new(),
  ];

  match template {
    ProjectTemplate::HeaderOnly => {
      manifest_lines.extend([
        "[lib]".to_string(),
        "kind = \"header-only\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    ProjectTemplate::Lib | ProjectTemplate::CLib | ProjectTemplate::Qt6Lib | ProjectTemplate::Qt5Lib => {
      manifest_lines.extend([
        "[lib]".to_string(),
        "kind = \"static\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    _ => {}
  }

  if let Some(qt_version) = qt_version {
    manifest_lines.extend([
      "[qt]".to_string(),
      "enabled = true".to_string(),
      format!("version = \"{qt_version}\""),
      "modules = [\"Widgets\", \"Gui\", \"Core\"]".to_string(),
      String::new(),
    ]);
  }

  manifest_lines.extend([
    "[build]".to_string(),
    "pedantic = false".to_string(),
    "werror = false".to_string(),
    String::new(),
    "[dependencies]".to_string(),
    String::new(),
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

  write_scaffold_file(&project_dir.join("Jekt.toml"), &manifest_lines.join("\n"), overwrite)?;

  // Populate template-specific files
  match template {
    ProjectTemplate::Bin => {
      let header_hh = format!(
        "#pragma once\n\n#include <string>\n\nnamespace {ident} {{\n\nstd::string greeting();\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nnamespace {ident} {{\n\nstd::string greeting() {{\n    return \"Hello from {pkg_name}!\";\n}}\n\n}}  // namespace {ident}\n\nint main() {{\n    std::cout << {ident}::greeting() << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;

      let test_cc = "#include <cassert>\n\nint main() {\n    assert(1 + 1 == 2);\n    return 0;\n}\n";
      write_scaffold_file(&tests_dir.join("basic_test.cc"), test_cc, overwrite)?;
    }
    ProjectTemplate::Lib => {
      let header_hh = format!("#pragma once\n\nnamespace {ident} {{\n\nint add(int a, int b);\n\n}}  // namespace {ident}\n");
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let lib_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\nnamespace {ident} {{\n\nint add(int a, int b) {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&src_dir.join("lib.cc"), &lib_cc, overwrite)?;

      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"add(2, 3) = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.cc"), &example_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    assert({ident}::add(2, 3) == 5);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
    ProjectTemplate::HeaderOnly => {
      let header_hh = format!(
        "#pragma once\n\nnamespace {ident} {{\n\nconstexpr int add(int a, int b) noexcept {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"{pkg_name}: 2 + 3 = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.cc"), &example_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    static_assert({ident}::add(2, 3) == 5);\n    assert({ident}::add(-1, 1) == 0);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
    ProjectTemplate::Qt6App | ProjectTemplate::Qt5App => {
      let win_hh = format!(
        "#pragma once\n\n#include <QMainWindow>\n\nnamespace {ident} {{\n\nclass MainWindow : public QMainWindow {{\n    Q_OBJECT\n\npublic:\n    explicit MainWindow(QWidget* parent = nullptr);\n    ~MainWindow() override = default;\n}};\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join("main_window.hh"), &win_hh, overwrite)?;

      let win_cc = format!(
        "#include \"{pkg_name}/main_window.hh\"\n\n#include <QLabel>\n\nnamespace {ident} {{\n\nMainWindow::MainWindow(QWidget* parent) : QMainWindow(parent) {{\n    setWindowTitle(\"{pkg_name}\");\n    resize(640, 400);\n\n    auto* label = new QLabel(\"Hello from {pkg_name}!\", this);\n    label->setAlignment(Qt::AlignCenter);\n    setCentralWidget(label);\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&src_dir.join("main_window.cc"), &win_cc, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/main_window.hh\"\n\n#include <QApplication>\n\nint main(int argc, char* argv[]) {{\n    QApplication app(argc, argv);\n    {ident}::MainWindow window;\n    window.show();\n    return app.exec();\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;
    }
    ProjectTemplate::Qt6Lib | ProjectTemplate::Qt5Lib => {
      let header_hh = format!(
        "#pragma once\n\n#include <QObject>\n\nnamespace {ident} {{\n\nclass Counter : public QObject {{\n    Q_OBJECT\n\npublic:\n    explicit Counter(QObject* parent = nullptr);\n    int value() const;\n    void increment();\n\nsignals:\n    void valueChanged(int value);\n\nprivate:\n    int value_ = 0;\n}};\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let lib_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\nnamespace {ident} {{\n\nCounter::Counter(QObject* parent) : QObject(parent) {{}}\n\nint Counter::value() const {{\n    return value_;\n}}\n\nvoid Counter::increment() {{\n    ++value_;\n    emit valueChanged(value_);\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&src_dir.join("lib.cc"), &lib_cc, overwrite)?;

      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <QCoreApplication>\n#include <iostream>\n\nint main(int argc, char* argv[]) {{\n    QCoreApplication app(argc, argv);\n    {ident}::Counter counter;\n    QObject::connect(&counter, &{ident}::Counter::valueChanged, [](int value) {{\n        std::cout << \"valueChanged: \" << value << '\\n';\n    }});\n    counter.increment();\n    std::cout << \"counter = \" << counter.value() << '\\n';\n    return counter.value() == 1 ? 0 : 1;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.cc"), &example_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    {ident}::Counter counter;\n    int seen = 0;\n    QObject::connect(&counter, &{ident}::Counter::valueChanged, [&seen](int value) {{ seen = value; }});\n    counter.increment();\n    assert(counter.value() == 1);\n    assert(seen == 1);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
    ProjectTemplate::CBin => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nconst char* {ident}_greeting(void);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.h")), &header_h, overwrite)?;

      let main_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nconst char* {ident}_greeting(void) {{\n    return \"Hello from {pkg_name}!\";\n}}\n\nint main(void) {{\n    printf(\"%s\\n\", {ident}_greeting());\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.c"), &main_c, overwrite)?;

      let test_c = "#include <assert.h>\n\nint main(void) {\n    assert(1 + 1 == 2);\n    return 0;\n}\n";
      write_scaffold_file(&tests_dir.join("basic_test.c"), test_c, overwrite)?;
    }
    ProjectTemplate::CLib => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nint {ident}_add(int a, int b);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.h")), &header_h, overwrite)?;

      let lib_c = format!("#include \"{pkg_name}/{pkg_name}.h\"\n\nint {ident}_add(int a, int b) {{\n    return a + b;\n}}\n");
      write_scaffold_file(&src_dir.join("lib.c"), &lib_c, overwrite)?;

      let example_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nint main(void) {{\n    printf(\"%d\\n\", {ident}_add(2, 3));\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.c"), &example_c, overwrite)?;

      let test_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <assert.h>\n\nint main(void) {{\n    assert({ident}_add(2, 3) == 5);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.c"), &test_c, overwrite)?;
    }
    ProjectTemplate::Mixed => {
      let header_h = format!(
        "#ifndef {upper_guard}_CORE_H\n#define {upper_guard}_CORE_H\n\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_CORE_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join("core.h"), &header_h, overwrite)?;

      let core_c = format!(
        "#include \"{pkg_name}/core.h\"\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len) {{\n    const uint8_t* bytes = (const uint8_t*)data;\n    uint64_t hash = 14695981039346656037ULL;\n    for (uint64_t i = 0; i < len; ++i) {{\n        hash ^= (uint64_t)bytes[i];\n        hash *= 1099511628211ULL;\n    }}\n    return hash;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("core.c"), &core_c, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/core.h\"\n\n#include <iomanip>\n#include <iostream>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view msg = \"Hello from C + C++23!\";\n    const auto h = {ident}_fnv1a64(msg.data(), msg.size());\n    std::cout << msg << \" -> 0x\" << std::hex << h << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/core.h\"\n\n#include <cassert>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view empty = \"\";\n    assert({ident}_fnv1a64(empty.data(), empty.size()) == 14695981039346656037ULL);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
  }

  // Initialize git repository if git is available and not already inside a repository
  let inside_git = Command::new("git")
    .args(["rev-parse", "--is-inside-work-tree"])
    .current_dir(project_dir)
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|s| s.success())
    .unwrap_or(false);

  if !inside_git {
    let _ = Command::new("git")
      .arg("init")
      .current_dir(project_dir)
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status();
  }

  let kind_label = match template {
    ProjectTemplate::Bin => "C++ binary (application)",
    ProjectTemplate::Lib => "C++ library",
    ProjectTemplate::HeaderOnly => "header-only C++ library",
    ProjectTemplate::Qt6App => "Qt 6 Widgets C++ application",
    ProjectTemplate::Qt6Lib => "Qt 6 Widgets C++ library",
    ProjectTemplate::Qt5App => "Qt 5 Widgets C++ application",
    ProjectTemplate::Qt5Lib => "Qt 5 Widgets C++ library",
    ProjectTemplate::CBin => "C binary (application)",
    ProjectTemplate::CLib => "C library",
    ProjectTemplate::Mixed => "hybrid C/C++ application",
  };
  println!("Created {kind_label} `{pkg_name}` package");
  Ok(())
}
