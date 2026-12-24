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
