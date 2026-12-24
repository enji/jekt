use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
  path: PathBuf,
}

impl TempDir {
  fn new(tag: &str) -> Self {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock before epoch").as_nanos();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-qt-inline-{tag}-{}-{id}-{nanos}", std::process::id()));
    fs::create_dir_all(&path).expect("create temp directory");
    let path = fs::canonicalize(&path).unwrap_or(path);
    Self { path }
  }

  fn path(&self) -> &Path {
    &self.path
  }
}

impl Drop for TempDir {
  fn drop(&mut self) {
    let _ = fs::remove_dir_all(&self.path);
  }
}

fn write_file(path: &Path, contents: &str) {
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).expect("create parent directory");
  }
  fs::write(path, contents).expect("write temp file");
}

fn is_executable(path: &Path) -> bool {
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    path.is_file() && fs::metadata(path).map(|meta| meta.permissions().mode() & 0o111 != 0).unwrap_or(false)
  }
  #[cfg(not(unix))]
  {
    path.is_file()
  }
}

fn find_on_path(name: &str) -> Option<PathBuf> {
  if name.contains('/') {
    let path = PathBuf::from(name);
    return is_executable(&path).then_some(path);
  }
  let path_var = std::env::var_os("PATH")?;
  for dir in std::env::split_paths(&path_var) {
    let candidate = dir.join(name);
    if is_executable(&candidate) {
      return Some(candidate);
    }
  }
  None
}

fn find_any_on_path(names: &[&str]) -> Option<PathBuf> {
  names.iter().find_map(|name| find_on_path(name))
}

fn require_qt5(test_name: &str) -> bool {
  let mut missing = Vec::new();
  let pkgconf_ok = find_on_path("pkgconf").is_some()
    && Command::new("pkgconf")
      .args(["--exists", "Qt5Core"])
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .map(|status| status.success())
      .unwrap_or(false);
  if !pkgconf_ok {
    missing.push("pkgconf Qt5Core");
  }
  if find_any_on_path(&["moc-qt5", "moc"]).is_none() {
    missing.push("moc");
  }
  if find_any_on_path(&["uic-qt5", "uic"]).is_none() {
    missing.push("uic");
  }
  if find_any_on_path(&["rcc-qt5", "rcc"]).is_none() {
    missing.push("rcc");
  }
  if find_on_path("g++").is_none() {
    missing.push("g++");
  }
  if find_on_path("ninja").is_none() {
    missing.push("ninja");
  }
  if !missing.is_empty() {
    println!(
      "SKIP: {test_name} - missing required Qt5 prerequisites: {}",
      missing.join(", ")
    );
    return false;
  }
  true
}

fn jekt(cwd: &Path) -> Command {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_jekt"));
  cmd.current_dir(cwd);
  cmd.env("QT_QPA_PLATFORM", "offscreen");
  cmd
}

fn assert_success(label: &str, output: &Output) {
  assert!(
    output.status.success(),
    "{label} failed with status {:?}\nstdout:\n{}\nstderr:\n{}",
    output.status.code(),
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
}

fn assert_failure(label: &str, output: &Output) {
  assert!(
    !output.status.success(),
    "{label} unexpectedly succeeded\nstdout:\n{}\nstderr:\n{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
}

fn write_project(project: &Path, name: &str) {
  write_file(
    &project.join("Jekt.toml"),
    &format!(
      "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n"
    ),
  );
}

fn example_source(class_name: &str, marker: &str, moc_stem: &str) -> String {
  format!(
    "#include <QObject>\n#include <iostream>\nclass {class_name} : public QObject {{\n  Q_OBJECT\npublic:\n  {class_name}() = default;\n}};\nint main() {{\n  {class_name} instance;\n  std::cout << \"{marker}\\n\";\n  return 0;\n}}\n#include \"{moc_stem}.moc\"\n"
  )
}

fn write_example(project: &Path, name: &str, marker: &str) {
  write_file(
    &project.join(format!("examples/{name}.cpp")),
    &example_source("ExampleObject", marker, name),
  );
}

fn write_subdir_example(project: &Path, name: &str, marker: &str) {
  write_file(
    &project.join(format!("examples/{name}/main.cpp")),
    &example_source("SubdirObject", marker, "main"),
  );
}

fn write_test(project: &Path, name: &str) {
  write_file(
    &project.join(format!("tests/{name}.cpp")),
    &format!(
      "#include <QObject>\nclass TestObject : public QObject {{\n  Q_OBJECT\npublic:\n  TestObject() = default;\n}};\nint main() {{\n  TestObject instance;\n  (void)instance;\n  return 0;\n}}\n#include \"{name}.moc\"\n"
    ),
  );
}

fn find_compile_edge<'a>(ninja: &'a str, source_rel: &str) -> &'a str {
  ninja
    .lines()
    .find(|line| line.contains(source_rel) && line.contains(": cxx_compile"))
    .unwrap_or_else(|| panic!("missing compile edge for {source_rel}:\n{ninja}"))
}

fn assert_implicit_moc_edge(ninja: &str, source_rel: &str, moc_path: &Path) {
  let edge = find_compile_edge(ninja, source_rel);
  assert!(
    edge.contains(&format!(" | {}", moc_path.display())),
    "missing implicit moc dep for {source_rel}: {edge}"
  );
  assert!(
    !edge.contains(&format!(" || {}", moc_path.display())),
    "moc dep must not be order-only for {source_rel}: {edge}"
  );
  let moc_dir = moc_path.parent().expect("moc path parent");
  let lines: Vec<&str> = ninja.lines().collect();
  let index = lines.iter().position(|line| *line == edge).expect("compile edge line");
  let includes_line = lines.get(index + 1).expect("compile edge missing includes");
  assert!(
    includes_line.starts_with("  includes = "),
    "unexpected include line: {includes_line}"
  );
  assert!(
    includes_line.contains(&format!("-I{}", moc_dir.display())),
    "missing per-source moc include for {source_rel}: {includes_line}"
  );
}

#[test]
fn example_inline_moc_builds_runs_and_updates_compile_commands() {
  let test_name = "example_inline_moc_builds_runs_and_updates_compile_commands";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("example");
  let project = tmp.path().join("project");
  write_project(&project, "qtinline");
  write_example(&project, "demo", "demo-ok");

  let output = jekt(&project).arg("generate").output().expect("run jekt generate");
  assert_success("jekt generate", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let moc_path = project.join("target/dev/qt/moc_inline/examples_demo/demo.moc");
  assert!(
    ninja.contains(&format!("build {}: qt_moc_", moc_path.display())),
    "missing inline moc edge:\n{ninja}"
  );
  assert_implicit_moc_edge(&ninja, "examples/demo.cpp", &moc_path);

  let compdb = fs::read_to_string(project.join("target/dev/compile_commands.json")).expect("read compile_commands.json");
  let entry = compdb
    .split('{')
    .find(|chunk| chunk.contains("examples/demo.cpp"))
    .unwrap_or_else(|| panic!("missing compile_commands entry:\n{compdb}"));
  let moc_dir = moc_path.parent().expect("moc parent");
  assert!(
    entry.contains(&format!("-I{}", moc_dir.display())),
    "missing compile_commands moc include:\n{entry}"
  );
  assert!(!compdb.contains("demo.moc"), "unexpected .moc TU entry:\n{compdb}");

  let run = jekt(&project).args(["run", "--example", "demo"]).output().expect("run example");
  assert_success("jekt run --example demo", &run);
  assert!(
    String::from_utf8_lossy(&run.stdout).contains("demo-ok"),
    "unexpected example output:\n{}",
    String::from_utf8_lossy(&run.stdout)
  );
}

#[test]
fn subdirectory_example_inline_moc_builds_and_runs() {
  let test_name = "subdirectory_example_inline_moc_builds_and_runs";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("sub-example");
  let project = tmp.path().join("project");
  write_project(&project, "qtsub");
  write_subdir_example(&project, "sub_demo", "sub-ok");

  let run = jekt(&project).args(["run", "--example", "sub_demo"]).output().expect("run subdir example");
  assert_success("jekt run --example sub_demo", &run);
  assert!(
    String::from_utf8_lossy(&run.stdout).contains("sub-ok"),
    "unexpected subdir example output:\n{}",
    String::from_utf8_lossy(&run.stdout)
  );
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let moc_path = project.join("target/dev/qt/moc_inline/examples_sub_demo_main/main.moc");
  assert_implicit_moc_edge(&ninja, "examples/sub_demo/main.cpp", &moc_path);
}

#[test]
fn test_target_inline_moc_builds_and_passes() {
  let test_name = "test_target_inline_moc_builds_and_passes";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("test-target");
  let project = tmp.path().join("project");
  write_project(&project, "qttest");
  write_test(&project, "qt_widget_test");

  let output = jekt(&project).arg("test").output().expect("run jekt test");
  assert_success("jekt test with inline moc", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let moc_path = project.join("target/dev/qt/moc_inline/tests_qt_widget_test/qt_widget_test.moc");
  assert_implicit_moc_edge(&ninja, "tests/qt_widget_test.cpp", &moc_path);
}

#[test]
fn same_stem_examples_and_tests_use_distinct_moc_outputs() {
  let test_name = "same_stem_examples_and_tests_use_distinct_moc_outputs";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("same-stem");
  let project = tmp.path().join("project");
  write_project(&project, "qtsame");
  write_example(&project, "demo", "demo-ok");
  write_test(&project, "demo");

  let output = jekt(&project).arg("generate").output().expect("run jekt generate");
  assert_success("jekt generate", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let example_moc = project.join("target/dev/qt/moc_inline/examples_demo/demo.moc");
  let test_moc = project.join("target/dev/qt/moc_inline/tests_demo/demo.moc");
  assert_ne!(example_moc, test_moc);
  assert!(ninja.contains(&format!("build {}: qt_moc_", example_moc.display())));
  assert!(ninja.contains(&format!("build {}: qt_moc_", test_moc.display())));
  assert_implicit_moc_edge(&ninja, "examples/demo.cpp", &example_moc);
  assert_implicit_moc_edge(&ninja, "tests/demo.cpp", &test_moc);

  let run = jekt(&project).args(["run", "--example", "demo"]).output().expect("run example demo");
  assert_success("jekt run --example demo", &run);
  let test = jekt(&project).arg("test").output().expect("run jekt test");
  assert_success("jekt test with same stem", &test);
}

#[test]
fn warm_cache_adds_and_removes_example_inline_moc() {
  let test_name = "warm_cache_adds_and_removes_example_inline_moc";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("warm-cache");
  let project = tmp.path().join("project");
  write_project(&project, "qtwarm");
  let source = project.join("examples/demo.cpp");
  write_file(
    &source,
    "#include <iostream>\nint main() {\n  std::cout << \"plain-ok\\n\";\n  return 0;\n}\n",
  );

  let output = jekt(&project).args(["build", "--example", "demo"]).output().expect("build plain example");
  assert_success("plain example build", &output);
  let state_path = project.join("target/dev/.build_state");
  let ninja_path = project.join("target/dev/build.ninja");
  let plain_state = fs::read_to_string(&state_path).expect("read plain state");
  let plain_ninja = fs::read_to_string(&ninja_path).expect("read plain build.ninja");
  let moc_path = project.join("target/dev/qt/moc_inline/examples_demo/demo.moc");
  assert!(!plain_ninja.contains(&moc_path.display().to_string()));

  write_file(&source, &example_source("WarmObject", "moc-ok", "demo"));
  let output = jekt(&project)
    .args(["build", "--example", "demo"])
    .output()
    .expect("build example after adding inline moc");
  assert_success("warm-cache inline moc build", &output);
  let moc_state = fs::read_to_string(&state_path).expect("read moc state");
  let moc_ninja = fs::read_to_string(&ninja_path).expect("read moc build.ninja");
  assert_ne!(moc_state, plain_state);
  assert!(moc_ninja.contains(&moc_path.display().to_string()));
  assert_implicit_moc_edge(&moc_ninja, "examples/demo.cpp", &moc_path);

  write_file(
    &source,
    "#include <iostream>\nint main() {\n  std::cout << \"plain-ok\\n\";\n  return 0;\n}\n",
  );
  let output = jekt(&project)
    .args(["build", "--example", "demo"])
    .output()
    .expect("build example after removing inline moc");
  assert_success("warm-cache moc removal build", &output);
  let restored_state = fs::read_to_string(&state_path).expect("read restored state");
  let restored_ninja = fs::read_to_string(&ninja_path).expect("read restored build.ninja");
  assert_eq!(restored_state, plain_state);
  assert!(!restored_ninja.contains(&moc_path.display().to_string()));
}

#[test]
fn pimpl_header_moc_inline_suppresses_standalone_and_links() {
  let test_name = "pimpl_header_moc_inline_suppresses_standalone_and_links";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("pimpl");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qthdr\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[lib]\nkind = \"static\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &project.join("src/widget.h"),
    "#pragma once\n#include <QObject>\n#include <memory>\nclass WidgetPrivate;\nclass Widget : public QObject {\n  Q_OBJECT\npublic:\n  explicit Widget(QObject* parent = nullptr);\n  ~Widget();\n  int value() const;\nprivate:\n  std::unique_ptr<WidgetPrivate> d;\n};\n",
  );
  write_file(
    &project.join("src/widget.cpp"),
    "#include \"widget.h\"\nclass WidgetPrivate {\npublic:\n  int value = 42;\n};\nWidget::Widget(QObject* parent) : QObject(parent), d(std::make_unique<WidgetPrivate>()) {}\nWidget::~Widget() = default;\nint Widget::value() const { return d->value; }\n#include \"moc_widget.cpp\"\n",
  );
  write_file(
    &project.join("src/main.cpp"),
    "#include \"widget.h\"\n#include <iostream>\nint main() {\n  Widget w;\n  std::cout << \"pimpl-\" << w.value() << \"\\n\";\n  return w.value() == 42 ? 0 : 1;\n}\n",
  );

  let output = jekt(&project).arg("generate").output().expect("generate pimpl");
  assert_success("pimpl generate", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let standalone = project.join("target/dev/qt/moc/moc_src_widget.cc");
  let inline_moc = project.join("target/dev/qt/moc_inline/src_widget/moc_widget.cpp");
  assert!(
    !ninja.contains(&standalone.display().to_string()),
    "standalone moc must be suppressed:\n{ninja}"
  );
  assert!(
    ninja.contains(&format!(
      "build {}: qt_moc_qthdr {}",
      inline_moc.display(),
      project.join("src/widget.h").display()
    )),
    "missing header inline edge:\n{ninja}"
  );
  assert_implicit_moc_edge(&ninja, "src/widget.cpp", &inline_moc);
  let compdb = fs::read_to_string(project.join("target/dev/compile_commands.json")).expect("read compdb");
  let entry = compdb.split('{').find(|chunk| chunk.contains("src/widget.cpp")).expect("widget compile entry");
  assert!(
    entry.contains(&format!("-I{}", inline_moc.parent().expect("moc dir").display())),
    "missing moc include in compdb: {entry}"
  );
  assert!(
    !compdb.contains("moc_widget.cpp"),
    "inlined header moc must not be a TU:\n{compdb}"
  );

  let run = jekt(&project).arg("run").output().expect("run pimpl");
  assert_success("pimpl run", &run);
  assert!(
    String::from_utf8_lossy(&run.stdout).contains("pimpl-42"),
    "stdout:\n{}",
    String::from_utf8_lossy(&run.stdout)
  );
}

#[test]
fn same_stem_header_and_cpp_and_two_header_mocs_build_live() {
  let test_name = "same_stem_header_and_cpp_and_two_header_mocs_build_live";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("multi-moc");
  let same = tmp.path().join("same");
  write_file(
    &same.join("Jekt.toml"),
    "[package]\nname = \"qtsamehdr\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &same.join("src/widget.h"),
    "#pragma once\n#include <QObject>\nclass Widget : public QObject {\n  Q_OBJECT\npublic:\n  Widget() = default;\n};\n",
  );
  write_file(
    &same.join("src/widget.cpp"),
    "#include \"widget.h\"\nclass Local : public QObject {\n  Q_OBJECT\npublic:\n  Local() = default;\n};\n#include \"widget.moc\"\n#include \"moc_widget.cpp\"\n",
  );
  write_file(
    &same.join("src/main.cpp"),
    "#include \"widget.h\"\nint main() { return 0; }\n",
  );
  let output = jekt(&same).arg("build").output().expect("build same-stem project");
  assert_success("same-stem build", &output);
  let ninja = fs::read_to_string(same.join("target/dev/build.ninja")).expect("read same ninja");
  let widget_moc = same.join("target/dev/qt/moc_inline/src_widget/widget.moc");
  let header_moc = same.join("target/dev/qt/moc_inline/src_widget/moc_widget.cpp");
  assert!(!ninja.contains(&same.join("target/dev/qt/moc/moc_src_widget.cc").display().to_string()));
  assert!(ninja.contains(&format!("build {}: qt_moc_", widget_moc.display())));
  assert!(ninja.contains(&format!("build {}: qt_moc_", header_moc.display())));
  let edge = find_compile_edge(&ninja, "src/widget.cpp");
  assert!(
    edge.contains(&format!(" | {} {}", header_moc.display(), widget_moc.display())),
    "unexpected same-stem edge: {edge}"
  );

  let two = tmp.path().join("two");
  write_file(
    &two.join("Jekt.toml"),
    "[package]\nname = \"qttwo\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[lib]\nkind = \"static\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &two.join("src/a.h"),
    "#pragma once\n#include <QObject>\nclass A : public QObject { Q_OBJECT public: A() = default; };\n",
  );
  write_file(
    &two.join("src/b.h"),
    "#pragma once\n#include <QObject>\nclass B : public QObject { Q_OBJECT public: B() = default; };\n",
  );
  write_file(
    &two.join("src/ab.cpp"),
    "#include \"a.h\"\n#include \"b.h\"\n#include \"moc_a.cpp\"\n#include \"moc_b.cpp\"\n",
  );
  let output = jekt(&two).arg("build").output().expect("build two-header project");
  assert_success("two-header build", &output);
  let ninja = fs::read_to_string(two.join("target/dev/build.ninja")).expect("read two ninja");
  let a_moc = two.join("target/dev/qt/moc_inline/src_ab/moc_a.cpp");
  let b_moc = two.join("target/dev/qt/moc_inline/src_ab/moc_b.cpp");
  let edge = find_compile_edge(&ninja, "src/ab.cpp");
  assert!(
    edge.contains(&format!(" | {} {}", a_moc.display(), b_moc.display())),
    "unexpected two-header edge: {edge}"
  );
  assert!(!ninja.contains(&two.join("target/dev/qt/moc/moc_src_a.cc").display().to_string()));
  assert!(!ninja.contains(&two.join("target/dev/qt/moc/moc_src_b.cc").display().to_string()));
}

#[test]
fn path_qualified_and_same_directory_header_mocs_resolve_live() {
  let test_name = "path_qualified_and_same_directory_header_mocs_resolve_live";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("qualified");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtqual\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[lib]\nkind = \"static\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  for (rel, class_name) in [
    ("src/a/widget.h", "AWidget"),
    ("src/b/widget.h", "BWidget"),
    ("src/sub/widget.h", "SubWidget"),
  ] {
    write_file(
      &project.join(rel),
      &format!(
        "#pragma once\n#include <QObject>\nclass {class_name} : public QObject {{ Q_OBJECT public: {class_name}() = default; }};\n"
      ),
    );
  }
  write_file(
    &project.join("src/a/use.cpp"),
    "#include \"widget.h\"\n#include \"moc_widget.cpp\"\n",
  );
  write_file(
    &project.join("src/use_sub.cpp"),
    "#include \"sub/widget.h\"\n#include \"sub/moc_widget.cpp\"\n",
  );
  let output = jekt(&project).arg("build").output().expect("build qualified project");
  assert_success("qualified build", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read ninja");
  let same_dir_moc = project.join("target/dev/qt/moc_inline/src_a_use/moc_widget.cpp");
  let qualified_moc = project.join("target/dev/qt/moc_inline/src_use_sub/sub/moc_widget.cpp");
  assert!(ninja.contains(&format!(
    "build {}: qt_moc_qtqual {}",
    same_dir_moc.display(),
    project.join("src/a/widget.h").display()
  )));
  assert!(ninja.contains(&format!(
    "build {}: qt_moc_qtqual {}",
    qualified_moc.display(),
    project.join("src/sub/widget.h").display()
  )));
  assert!(!ninja.contains(&project.join("target/dev/qt/moc/moc_src_a_widget.cc").display().to_string()));
  assert!(!ninja.contains(&project.join("target/dev/qt/moc/moc_src_sub_widget.cc").display().to_string()));
  assert!(ninja.contains(&project.join("target/dev/qt/moc/moc_src_b_widget.cc").display().to_string()));
  assert_implicit_moc_edge(&ninja, "src/a/use.cpp", &same_dir_moc);
  assert!(find_compile_edge(&ninja, "src/use_sub.cpp").contains(&format!(" | {}", qualified_moc.display())));
}

#[test]
fn comment_and_raw_string_moc_includes_do_not_suppress_or_trigger() {
  let test_name = "comment_and_raw_string_moc_includes_do_not_suppress_or_trigger";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("raw-comment");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtraw\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[lib]\nkind = \"static\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &project.join("src/widget.h"),
    "#include <QObject>\nclass Widget : public QObject { Q_OBJECT public: Widget() = default; };\n",
  );
  write_file(
    &project.join("src/widget.cpp"),
    "#include \"widget.h\"\nint widget_value() {\n  // #include \"moc_widget.cpp\"\n  /* #include \"moc_widget.cpp\" */\n  const char* raw = R\"(#include \"moc_widget.cpp\")\";\n  return raw ? 1 : 0;\n}\n",
  );
  write_file(
    &project.join("src/plain.h"),
    "#define MY_Q_OBJECT 1\nstatic const char* plain_raw = R\"(Q_OBJECT)\";\n",
  );
  write_file(
    &project.join("src/plain.cpp"),
    "#include \"plain.h\"\nint plain_value() { return 1; }\n",
  );
  let output = jekt(&project).arg("build").output().expect("build raw/comment project");
  assert_success("raw/comment build", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read ninja");
  let standalone = project.join("target/dev/qt/moc/moc_src_widget.cc");
  assert!(
    ninja.contains(&standalone.display().to_string()),
    "standalone header MOC must remain:\n{ninja}"
  );
  assert!(!ninja.contains("moc_inline/src_widget/moc_widget.cpp"));
  assert!(!ninja.contains("qt_moc_qtraw") || !ninja.contains("src/plain.h"));
}

#[test]
fn header_moc_inline_errors_are_reported_clearly() {
  let test_name = "header_moc_inline_errors_are_reported_clearly";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("header-errors");

  let dup = tmp.path().join("dup");
  write_project(&dup, "qtdup");
  write_file(
    &dup.join("src/widget.h"),
    "#include <QObject>\nclass Widget : public QObject { Q_OBJECT public: Widget() = default; };\n",
  );
  write_file(&dup.join("src/a.cpp"), "#include \"moc_widget.cpp\"\n");
  write_file(&dup.join("src/b.cpp"), "#include \"moc_widget.cpp\"\n");
  let output = jekt(&dup).arg("generate").output().expect("duplicate generate");
  assert_failure("duplicate header MOC", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("Duplicate header MOC include"), "{stderr}");
  assert!(stderr.contains("src/a.cpp") && stderr.contains("src/b.cpp"), "{stderr}");

  let amb = tmp.path().join("amb");
  write_project(&amb, "qtamb");
  write_file(
    &amb.join("src/a/widget.h"),
    "#include <QObject>\nclass AWidget : public QObject { Q_OBJECT public: AWidget() = default; };\n",
  );
  write_file(
    &amb.join("src/b/widget.h"),
    "#include <QObject>\nclass BWidget : public QObject { Q_OBJECT public: BWidget() = default; };\n",
  );
  write_file(&amb.join("src/other.cpp"), "#include \"moc_widget.cpp\"\n");
  let output = jekt(&amb).arg("generate").output().expect("ambiguous generate");
  assert_failure("ambiguous header MOC", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("Ambiguous header MOC include"), "{stderr}");
  assert!(
    stderr.contains("src/a/widget.h") && stderr.contains("src/b/widget.h"),
    "{stderr}"
  );

  for (tag, source_rel) in [
    ("bin", "src/bin/tool.cpp"),
    ("example", "examples/demo.cpp"),
    ("test", "tests/demo.cpp"),
  ] {
    let project = tmp.path().join(tag);
    write_project(&project, &format!("qt{tag}"));
    write_file(
      &project.join("src/widget.h"),
      "#include <QObject>\nclass Widget : public QObject { Q_OBJECT public: Widget() = default; };\n",
    );
    write_file(&project.join(source_rel), "#include \"moc_widget.cpp\"\n");
    let output = jekt(&project).arg("generate").output().expect("disallowed generate");
    assert_failure("disallowed header MOC owner", &output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("shared src/ implementation files"), "{stderr}");
  }
}

#[test]
fn warm_cache_toggles_header_moc_inline_and_standalone_outputs() {
  let test_name = "warm_cache_toggles_header_moc_inline_and_standalone_outputs";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("header-warm");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtwarmhdr\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[lib]\nkind = \"static\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &project.join("src/widget.h"),
    "#pragma once\n#include <QObject>\nclass Widget : public QObject {\n  Q_OBJECT\npublic:\n  explicit Widget(QObject* parent = nullptr);\n  int value() const;\n};\n",
  );
  let cpp = project.join("src/widget.cpp");
  let base_cpp =
    "#include \"widget.h\"\nWidget::Widget(QObject* parent) : QObject(parent) {}\nint Widget::value() const { return 7; }\n";
  write_file(&cpp, base_cpp);
  write_file(
    &project.join("src/main.cpp"),
    "#include \"widget.h\"\nint main() { Widget w; return w.value() == 7 ? 0 : 1; }\n",
  );

  let output = jekt(&project).arg("build").output().expect("initial header MOC build");
  assert_success("initial header MOC build", &output);
  let ninja_path = project.join("target/dev/build.ninja");
  let standalone = project.join("target/dev/qt/moc/moc_src_widget.cc");
  let inline_moc = project.join("target/dev/qt/moc_inline/src_widget/moc_widget.cpp");
  let initial_ninja = fs::read_to_string(&ninja_path).expect("read initial ninja");
  assert!(initial_ninja.contains(&standalone.display().to_string()));
  assert!(!initial_ninja.contains(&inline_moc.display().to_string()));

  write_file(&cpp, &format!("{base_cpp}#include \"moc_widget.cpp\"\n"));
  let output = jekt(&project).arg("build").output().expect("inline header MOC build");
  assert_success("inline header MOC build", &output);
  let inline_ninja = fs::read_to_string(&ninja_path).expect("read inline ninja");
  assert!(!inline_ninja.contains(&standalone.display().to_string()));
  assert!(inline_ninja.contains(&inline_moc.display().to_string()));
  assert_implicit_moc_edge(&inline_ninja, "src/widget.cpp", &inline_moc);
  let run = jekt(&project).arg("run").output().expect("run warm header project");
  assert_success("warm header inline run", &run);

  write_file(&cpp, base_cpp);
  let output = jekt(&project).arg("build").output().expect("restored header MOC build");
  assert_success("restored header MOC build", &output);
  let restored_ninja = fs::read_to_string(&ninja_path).expect("read restored ninja");
  assert!(restored_ninja.contains(&standalone.display().to_string()));
  assert!(!restored_ninja.contains(&inline_moc.display().to_string()));
}

#[test]
fn nested_shared_src_bin_sub_can_inline_header_moc_with_binary_entry() {
  let test_name = "nested_shared_src_bin_sub_can_inline_header_moc_with_binary_entry";
  if !require_qt5(test_name) {
    return;
  }
  let tmp = TempDir::new("nested-shared");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtnest\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[qt]\nenabled = true\nversion = \"5\"\nmodules = [\"Core\"]\n",
  );
  write_file(
    &project.join("src/widget.h"),
    "#pragma once\n#include <QObject>\nclass Widget : public QObject {\n  Q_OBJECT\npublic:\n  explicit Widget(QObject* parent = nullptr);\n  int value() const;\n};\n",
  );
  write_file(
    &project.join("src/bin/sub/widget.cpp"),
    "#include \"widget.h\"\nWidget::Widget(QObject* parent) : QObject(parent) {}\nint Widget::value() const { return 9; }\n#include \"moc_widget.cpp\"\n",
  );
  write_file(
    &project.join("src/bin/app.cpp"),
    "#include \"widget.h\"\n#include <iostream>\nint main() {\n  Widget w;\n  std::cout << \"nested-\" << w.value() << \"\\n\";\n  return w.value() == 9 ? 0 : 1;\n}\n",
  );

  let output = jekt(&project).arg("generate").output().expect("generate nested shared project");
  assert_success("nested shared generate", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let standalone = project.join("target/dev/qt/moc/moc_src_widget.cc");
  let inline_moc = project.join("target/dev/qt/moc_inline/src_bin_sub_widget/moc_widget.cpp");
  assert!(
    !ninja.contains(&standalone.display().to_string()),
    "standalone header MOC must be suppressed:\n{ninja}"
  );
  assert!(
    ninja.contains(&format!(
      "build {}: qt_moc_qtnest {}",
      inline_moc.display(),
      project.join("src/widget.h").display()
    )),
    "missing nested shared inline edge:\n{ninja}"
  );
  assert_implicit_moc_edge(&ninja, "src/bin/sub/widget.cpp", &inline_moc);

  let run = jekt(&project).args(["run", "--bin", "app"]).output().expect("run nested shared app");
  assert_success("nested shared run", &run);
  assert!(
    String::from_utf8_lossy(&run.stdout).contains("nested-9"),
    "stdout:\n{}",
    String::from_utf8_lossy(&run.stdout)
  );
}
