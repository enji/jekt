use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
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
    let path = std::env::temp_dir().join(format!("jekt-qtest-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn set_mode(path: &Path, mode: u32) {
  let mut permissions = fs::metadata(path).expect("read file metadata").permissions();
  permissions.set_mode(mode);
  fs::set_permissions(path, permissions).expect("set file permissions");
}

fn write_file_with_mode(path: &Path, contents: &str, mode: u32) {
  write_file(path, contents);
  set_mode(path, mode);
}

fn write_executable(path: &Path, contents: &str) {
  write_file_with_mode(path, contents, 0o755);
}

fn write_fake_tool(path: &Path) {
  write_executable(path, "#!/bin/sh\nexit 0\n");
}

fn is_executable(path: &Path) -> bool {
  path.is_file() && fs::metadata(path).map(|meta| meta.permissions().mode() & 0o111 != 0).unwrap_or(false)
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

fn jekt(cwd: &Path) -> Command {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_jekt"));
  cmd.current_dir(cwd);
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

fn skip(test: &str, reason: &str) {
  println!("SKIP {test}: {reason}");
}

fn package_manifest(name: &str, extra: &str) -> String {
  format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n{extra}")
}

fn link_system_ninja(dir: &Path) -> bool {
  let Some(ninja) = find_on_path("ninja") else {
    return false;
  };
  fs::create_dir_all(dir).expect("create tools directory");
  let dst = dir.join("ninja");
  if !dst.exists() {
    symlink(ninja, &dst).expect("symlink ninja into tools directory");
  }
  true
}

fn write_fake_pkgconf(path: &Path) {
  write_executable(
    path,
    "#!/bin/sh\ncase \"$1\" in\n  --variable=*) exit 1 ;;\n  *) exit 0 ;;\nesac\n",
  );
}

fn write_qt_project(root: &Path, name: &str, qt_version: &str) {
  write_file(
    &root.join("Jekt.toml"),
    &package_manifest(
      name,
      &format!("[qt]\nenabled = true\nversion = \"{qt_version}\"\nmodules = [\"Core\"]\n"),
    ),
  );
  write_file(
    &root.join("include/worker.hh"),
    "#pragma once\n#include <QObject>\nclass Worker : public QObject {\n  Q_OBJECT\npublic:\n  explicit Worker(QObject* parent = nullptr);\n  int value() const;\n};\n",
  );
  write_file(
    &root.join("src/worker.cc"),
    "#include \"worker.hh\"\nWorker::Worker(QObject* parent) : QObject(parent) {}\nint Worker::value() const { return 42; }\n",
  );
  write_file(
    &root.join("src/a/widget.cc"),
    "#include <QObject>\nclass WidgetA : public QObject {\n  Q_OBJECT\npublic:\n  explicit WidgetA(QObject* parent = nullptr) : QObject(parent) {}\n};\n#include \"widget.moc\"\n",
  );
  write_file(
    &root.join("src/b/widget.cc"),
    "#include <QObject>\nclass WidgetB : public QObject {\n  Q_OBJECT\npublic:\n  explicit WidgetB(QObject* parent = nullptr) : QObject(parent) {}\n};\n#include \"widget.moc\"\n",
  );
  write_file(
    &root.join("src/main.cc"),
    "#include <QCoreApplication>\n#include <iostream>\n#include \"worker.hh\"\nint main(int argc, char** argv) {\n  QCoreApplication app(argc, argv);\n  Worker w;\n  std::cout << \"q3-ok \" << w.value() << std::endl;\n  return 0;\n}\n",
  );
}

#[test]
fn item9_tool_lookup_without_which() {
  let test_name = "item9_tool_lookup_without_which";
  let tmp = TempDir::new("item9");
  let tools = tmp.path().join("bin-tools");
  if !link_system_ninja(&tools) {
    skip(test_name, "missing required tool: ninja");
    return;
  }
  let shadow = tmp.path().join("bin-shadow");
  fs::create_dir_all(&shadow).expect("create shadow bin dir");
  write_file_with_mode(&shadow.join("moc-qt6"), "#!/bin/sh\nexit 1\n", 0o644);
  write_fake_tool(&tools.join("moc-qt6"));
  write_fake_tool(&tools.join("moc"));
  write_fake_tool(&tools.join("uic"));
  write_fake_tool(&tools.join("rcc"));
  let fake_pkgconf = tmp.path().join("pkgconf");
  write_fake_pkgconf(&fake_pkgconf);

  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("qtlookup", "[qt]\nenabled = true\nversion = \"6\"\nmodules = [\"Core\"]\n"),
  );
  write_file(&project.join("src/main.cc"), "int main() { return 0; }\n");
  let path_env = format!("{}:{}", shadow.display(), tools.display());
  let output = jekt(&project)
    .args(["generate", "--pkgconf"])
    .arg(&fake_pkgconf)
    .env("PATH", path_env)
    .output()
    .expect("run jekt generate");
  assert_success("jekt generate (isolated tool lookup)", &output);

  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  let moc = tools.join("moc-qt6");
  let uic = tools.join("uic");
  let rcc = tools.join("rcc");
  assert!(
    ninja.contains(&format!("command = {} $defines $includes $in -o $out", moc.display())),
    "expected moc-qt6 path in build.ninja:\n{ninja}"
  );
  assert!(ninja.contains(&format!("command = {} $in -o $out", uic.display())));
  assert!(ninja.contains(&format!("command = {} $in -o $out", rcc.display())));
  assert!(
    !ninja.contains(&shadow.display().to_string()),
    "non-executable shadow path was used:\n{ninja}"
  );
}

#[test]
fn item7a_quoted_pkgconf_flags_build_and_run() {
  let test_name = "item7a_quoted_pkgconf_flags_build_and_run";
  let missing: Vec<&str> = ["g++", "ninja"].into_iter().filter(|tool| find_on_path(tool).is_none()).collect();
  if !missing.is_empty() {
    skip(test_name, &format!("missing required tools: {}", missing.join(", ")));
    return;
  }

  let tmp = TempDir::new("item7a");
  let project = tmp.path().join("project");
  let include_dir = project.join("include dir");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("flagsdemo", "[dependencies]\nfakepkg = \"1.0\"\n"),
  );
  write_file(
    &include_dir.join("msg.hh"),
    "#pragma once\ninline const char* msg() { return \"from spaced include\"; }\n",
  );
  write_file(
    &project.join("src/main.cc"),
    "#include <iostream>\n#include <msg.hh>\n#define STR1(x) #x\n#define STR(x) STR1(x)\nint main() {\n  std::cout << msg() << \" | \" << STR(GREETING) << std::endl;\n  return 0;\n}\n",
  );
  let fake_pkgconf = tmp.path().join("fake-pkgconf");
  write_executable(
    &fake_pkgconf,
    r#"#!/bin/sh
case "$1" in
  --cflags) printf "%s\n" "-I\"$FAKE_INCLUDE_DIR\" -DGREETING=\"hello world\"" ;;
  *) exit 0 ;;
esac
"#,
  );
  let include_env = include_dir.to_string_lossy().into_owned();

  let output = jekt(&project)
    .args(["build", "--pkgconf"])
    .arg(&fake_pkgconf)
    .env("FAKE_INCLUDE_DIR", &include_env)
    .output()
    .expect("run jekt build with quoted pkgconf flags");
  assert_success("jekt build (quoted pkgconf flags)", &output);

  let quoted_include = format!("'-I{}'", include_dir.display());
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  assert!(
    ninja.contains(&quoted_include),
    "missing quoted include token in build.ninja:\n{ninja}"
  );
  assert!(
    ninja.contains("'-DGREETING=hello world'"),
    "missing quoted macro token in build.ninja:\n{ninja}"
  );
  let compdb = fs::read_to_string(project.join("target/dev/compile_commands.json")).expect("read compile_commands.json");
  assert!(
    compdb.contains(&quoted_include),
    "missing quoted include token in compile_commands.json:\n{compdb}"
  );
  assert!(
    compdb.contains("'-DGREETING=hello world'"),
    "missing quoted macro token in compile_commands.json:\n{compdb}"
  );

  let output = jekt(&project)
    .args(["run", "--pkgconf"])
    .arg(&fake_pkgconf)
    .env("FAKE_INCLUDE_DIR", &include_env)
    .output()
    .expect("run jekt run with quoted pkgconf flags");
  assert_success("jekt run (quoted pkgconf flags)", &output);
  assert!(
    String::from_utf8_lossy(&output.stdout).contains("from spaced include | hello world"),
    "unexpected run output:\n{}",
    String::from_utf8_lossy(&output.stdout)
  );
}

#[test]
fn item7a_unclosed_quote_reports_clean_error() {
  let tmp = TempDir::new("item7a-badquote");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("badquote", "[dependencies]\nfakepkg = \"1.0\"\n"),
  );
  let fake_pkgconf = tmp.path().join("bad-pkgconf");
  write_executable(
    &fake_pkgconf,
    r#"#!/bin/sh
case "$1" in
  --cflags) printf '%s\n' '-I"unterminated' ;;
  *) exit 0 ;;
esac
"#,
  );

  let output = jekt(&project)
    .args(["generate", "--pkgconf"])
    .arg(&fake_pkgconf)
    .output()
    .expect("run jekt generate with unclosed quote");
  assert!(!output.status.success(), "expected non-zero exit for unclosed quote");
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(
    combined.contains("unterminated") && combined.contains("quote"),
    "expected quote parsing error, got:\n{combined}"
  );
}

#[test]
fn item7b_glob_excludes_and_cache_hit_consistency() {
  let test_name = "item7b_glob_excludes_and_cache_hit_consistency";
  let missing: Vec<&str> = ["g++", "ninja"].into_iter().filter(|tool| find_on_path(tool).is_none()).collect();
  if !missing.is_empty() {
    skip(test_name, &format!("missing required tools: {}", missing.join(", ")));
    return;
  }

  let tmp = TempDir::new("item7b");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest(
      "q7b",
      "[build]\nexclude = [\"src/gen/\", \"build\", \"src/**/wip.cc\", \"tests/*_skip.cc\", \"examples/skip_dir/\"]\n",
    ),
  );
  write_file(&project.join("src/generated/keep.cc"), "int keep_generated() { return 1; }\n");
  write_file(&project.join("src/builder.cc"), "int builder_fn() { return 2; }\n");
  write_file(
    &project.join("src/main.cc"),
    "#include <cstdio>\nint keep_generated(); int builder_fn(); int main() { std::puts(\"q7b-main\"); return keep_generated() + builder_fn() - 3; }\n",
  );
  write_file(&project.join("src/gen/drop.cc"), "#error excluded generated\n");
  write_file(&project.join("src/wip.cc"), "#error excluded root wip\n");
  write_file(&project.join("src/sub/wip.cc"), "#error excluded sub wip\n");
  write_file(
    &project.join("tests/sub/keep_skip.cc"),
    "#include <cstdio>\nint main() { std::puts(\"keep-skip-test\"); return 0; }\n",
  );
  write_file(&project.join("tests/a_skip.cc"), "#error excluded test\n");
  write_file(
    &project.join("examples/ok.cc"),
    "#include <cstdio>\nint main() { std::puts(\"ok-example\"); return 0; }\n",
  );
  write_file(&project.join("examples/skip_dir/main.cc"), "#error excluded example\n");

  let output = jekt(&project).args(["build"]).output().expect("run jekt build");
  assert_success("jekt build (glob excludes)", &output);
  let ninja_path = project.join("target/dev/build.ninja");
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja");
  for included in [
    "src/generated/keep.cc",
    "src/builder.cc",
    "tests/sub/keep_skip.cc",
    "examples/ok.cc",
  ] {
    assert!(
      ninja.contains(&project.join(included).display().to_string()),
      "expected included path {included} in build.ninja"
    );
  }
  for excluded in [
    "src/gen/drop.cc",
    "src/wip.cc",
    "src/sub/wip.cc",
    "tests/a_skip.cc",
    "examples/skip_dir/main.cc",
  ] {
    assert!(
      !ninja.contains(&project.join(excluded).display().to_string()),
      "unexpected excluded path {excluded} in build.ninja"
    );
  }
  let mtime = fs::metadata(&ninja_path).expect("read build.ninja metadata").modified().expect("build.ninja mtime");

  let output = jekt(&project).args(["test"]).output().expect("run jekt test");
  assert_success("jekt test (cache-hit excludes)", &output);
  let test_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(
    test_stdout.contains("keep_skip"),
    "expected keep_skip test, stdout:\n{test_stdout}"
  );
  assert!(
    !test_stdout.contains("a_skip"),
    "unexpected a_skip test, stdout:\n{test_stdout}"
  );
  assert_eq!(
    fs::metadata(&ninja_path).expect("read build.ninja metadata").modified().expect("build.ninja mtime"),
    mtime,
    "build.ninja changed during cache-hit test"
  );

  let output = jekt(&project).args(["build", "--examples"]).output().expect("run jekt build --examples");
  assert_success("jekt build --examples (cache-hit excludes)", &output);
  assert!(
    project.join("target/dev/examples/ok").is_file(),
    "expected examples/ok target"
  );
  assert_eq!(
    fs::metadata(&ninja_path).expect("read build.ninja metadata").modified().expect("build.ninja mtime"),
    mtime,
    "build.ninja changed during cache-hit build --examples"
  );
}

#[test]
fn item8_inline_moc_graph_and_fingerprint() {
  let test_name = "item8_inline_moc_graph_and_fingerprint";
  let tmp = TempDir::new("item8-graph");
  let tools = tmp.path().join("bin-tools");
  if !link_system_ninja(&tools) {
    skip(test_name, "missing required tool: ninja");
    return;
  }
  for tool in ["moc", "uic", "rcc"] {
    write_fake_tool(&tools.join(tool));
  }
  let fake_pkgconf = tmp.path().join("pkgconf");
  write_fake_pkgconf(&fake_pkgconf);
  let path_env = tools.display().to_string();

  let project = tmp.path().join("project");
  write_qt_project(&project, "q3graph", "6");
  let generate = |root: &Path| {
    jekt(root)
      .args(["generate", "--pkgconf"])
      .arg(&fake_pkgconf)
      .env("PATH", &path_env)
      .output()
      .expect("run jekt generate")
  };
  let output = generate(&project);
  assert_success("jekt generate (inline MOC graph)", &output);

  let ninja_path = project.join("target/dev/build.ninja");
  let state_path = project.join("target/dev/.build_state");
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja");
  let state_before = fs::read_to_string(&state_path).expect("read .build_state");

  let header_moc_cc = project.join("target/dev/qt/moc/moc_include_worker.cc");
  let header_moc_obj = project.join("target/dev/obj/q3graph/qt_moc/moc_include_worker.o");
  assert!(
    ninja.contains(&format!(
      "build {}: qt_moc_q3graph {}",
      header_moc_cc.display(),
      project.join("include/worker.hh").display()
    )),
    "missing header MOC edge:\n{ninja}"
  );
  assert!(ninja.contains(&format!(
    "build {}: cxx_compile {}",
    header_moc_obj.display(),
    header_moc_cc.display()
  )));

  let a_moc = project.join("target/dev/qt/moc_inline/src_a_widget/widget.moc");
  let b_moc = project.join("target/dev/qt/moc_inline/src_b_widget/widget.moc");
  assert!(ninja.contains(&format!(
    "build {}: qt_moc_q3graph {}",
    a_moc.display(),
    project.join("src/a/widget.cc").display()
  )));
  assert!(ninja.contains(&format!(
    "build {}: qt_moc_q3graph {}",
    b_moc.display(),
    project.join("src/b/widget.cc").display()
  )));
  assert!(!ninja.lines().any(|line| line.contains(".moc: cxx_compile")));
  assert!(!ninja.contains("widget.moc.o"));
  assert!(
    !ninja.lines().any(|line| line.starts_with("includes = ") && line.contains("moc_inline")),
    "global includes should remain clean:\n{ninja}"
  );

  let lines: Vec<&str> = ninja.lines().collect();
  for (source_name, moc_path) in [("src/a/widget.cc", &a_moc), ("src/b/widget.cc", &b_moc)] {
    let edge_index = lines
      .iter()
      .position(|line| line.contains(source_name) && line.contains(": cxx_compile"))
      .unwrap_or_else(|| panic!("missing compile edge for {source_name}"));
    assert!(
      lines[edge_index].contains(&format!(" | {}", moc_path.display())),
      "missing implicit moc dep for {source_name}: {}",
      lines[edge_index]
    );
    assert!(
      lines[edge_index].contains(&moc_path.display().to_string()),
      "missing moc dep for {source_name}: {}",
      lines[edge_index]
    );
    let include_line = lines.get(edge_index + 1).expect("compile edge missing includes override");
    let moc_dir = moc_path.parent().expect("moc path parent");
    assert!(
      include_line.starts_with("  includes = "),
      "unexpected include line: {include_line}"
    );
    assert!(
      include_line.contains(&format!("-I{}", moc_dir.display())),
      "missing per-source include override for {source_name}: {include_line}"
    );
  }

  let compdb = fs::read_to_string(project.join("target/dev/compile_commands.json")).expect("read compile_commands.json");
  for (source_name, moc_path) in [("src/a/widget.cc", &a_moc), ("src/b/widget.cc", &b_moc)] {
    let entry = compdb
      .split('{')
      .find(|chunk| chunk.contains(source_name))
      .unwrap_or_else(|| panic!("missing compile_commands entry for {source_name}"));
    let moc_dir = moc_path.parent().expect("moc path parent");
    assert!(
      entry.contains(&format!("-I{}", moc_dir.display())),
      "missing compile_commands include for {source_name}: {entry}"
    );
  }
  assert!(
    !compdb.contains("widget.moc"),
    "unexpected .moc compile_commands entry:\n{compdb}"
  );

  let a_source = project.join("src/a/widget.cc");
  let original = fs::read_to_string(&a_source).expect("read widget source");
  let without_include = original.replace("#include \"widget.moc\"\n", "");
  assert_ne!(without_include, original);
  write_file(&a_source, &without_include);
  let output = generate(&project);
  assert_success("jekt generate after removing inline moc include", &output);
  let state_removed = fs::read_to_string(&state_path).expect("read .build_state after remove");
  assert_ne!(
    state_before, state_removed,
    ".build_state did not change after removing include"
  );
  let ninja_removed = fs::read_to_string(&ninja_path).expect("read build.ninja after remove");
  assert!(!ninja_removed.contains(&a_moc.display().to_string()));

  write_file(&a_source, &original);
  let output = generate(&project);
  assert_success("jekt generate after restoring inline moc include", &output);
  let state_restored = fs::read_to_string(&state_path).expect("read .build_state after restore");
  assert_eq!(
    state_before, state_restored,
    ".build_state did not match after restoring include"
  );
  let ninja_restored = fs::read_to_string(&ninja_path).expect("read build.ninja after restore");
  assert!(ninja_restored.contains(&a_moc.display().to_string()));
}

#[test]
fn item8_live_qt5_build_and_run() {
  let test_name = "item8_live_qt5_build_and_run";
  let mut missing = Vec::new();
  let Some(pkgconf) = find_on_path("pkgconf") else {
    skip(test_name, "missing required tools: pkgconf");
    return;
  };
  let pkgconf_ok = Command::new(&pkgconf)
    .args(["--exists", "Qt5Core", "Qt5Widgets"])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false);
  if !pkgconf_ok {
    missing.push("pkgconf Qt5Core/Qt5Widgets");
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
    skip(
      test_name,
      &format!("missing required Qt5/toolchain prerequisites: {}", missing.join(", ")),
    );
    return;
  }

  let tmp = TempDir::new("item8-live");
  let project = tmp.path().join("project");
  write_qt_project(&project, "q3live", "5");
  let output = jekt(&project).args(["build"]).output().expect("run live Qt5 build");
  assert_success("jekt build (live Qt5)", &output);
  let output = jekt(&project).args(["run"]).output().expect("run live Qt5 application");
  assert_success("jekt run (live Qt5)", &output);
  assert!(
    String::from_utf8_lossy(&output.stdout).contains("q3-ok 42"),
    "unexpected live Qt5 run output:\n{}",
    String::from_utf8_lossy(&output.stdout)
  );
}
