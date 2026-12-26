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
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-usercfg-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn command_available(name: &str) -> bool {
  Command::new(name)
    .arg("--version")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
}

fn pkgconf_module_available(module: &str) -> bool {
  let pkgconf = ["pkgconf", "pkg-config"].into_iter().find(|bin| command_available(bin));
  let Some(pkgconf) = pkgconf else {
    return false;
  };
  Command::new(pkgconf)
    .args(["--exists", module])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
}

fn require_tools(test_name: &str, tools: &[&str], modules: &[&str]) -> bool {
  let mut missing: Vec<String> = tools.iter().copied().filter(|tool| !command_available(tool)).map(str::to_string).collect();
  for module in modules {
    if !pkgconf_module_available(module) {
      missing.push(format!("pkgconf module {module}"));
    }
  }
  if !missing.is_empty() {
    println!("SKIP: {test_name} - missing prerequisites: {}", missing.join(", "));
    return false;
  }
  true
}

fn jekt(cwd: &Path) -> Command {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_jekt"));
  cmd.current_dir(cwd);
  let isolated = std::env::temp_dir().join(format!("jekt-usercfg-empty-{}", std::process::id()));
  cmd.env("XDG_CONFIG_HOME", isolated.join("xdg"));
  cmd.env("HOME", isolated.join("home"));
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

#[test]
fn new_with_config_files_and_main_extension_builds_and_runs() {
  let tmp = TempDir::new("files");
  let cfg_dir = tmp.path().join("cfg");
  let work = tmp.path().join("work");
  fs::create_dir_all(&work).expect("create work dir");
  write_file(&cfg_dir.join("templates/note.txt"), "raw ${{ github.ref }} {{name}}\n");
  write_file(
    &cfg_dir.join("config.toml"),
    r##"[new.main]
extension = ".cc"
interpolate = true
content = '''
#include <iostream>
int main() {
    std::cout << "custom {{name}}\n";
    return 0;
}
'''

[[new.files]]
path = "docs/from_source.txt"
source = "templates/note.txt"

[[new.files]]
path = "docs/interp.txt"
source = "templates/note.txt"
interpolate = true

[[new.files]]
path = "scripts/tool.sh"
content = "#!/bin/sh\nexit 0\n"
executable = true
"##,
  );

  let cfg = cfg_dir.join("config.toml");
  let output = jekt(&work).args(["new", "--config"]).arg(&cfg).arg("demo").output().expect("run jekt new");
  assert_success("jekt new --config", &output);

  let project = work.join("demo");
  let main = fs::read_to_string(project.join("src/main.cc")).expect("read generated main");
  assert!(main.contains("custom demo"), "main:\n{main}");
  assert!(!project.join("src/main.cpp").exists());

  let from_source = fs::read_to_string(project.join("docs/from_source.txt")).expect("read source file");
  assert_eq!(from_source, "raw ${{ github.ref }} {{name}}\n");
  let interp = fs::read_to_string(project.join("docs/interp.txt")).expect("read interpolated file");
  assert_eq!(interp, "raw ${{ github.ref }} demo\n");

  let script = project.join("scripts/tool.sh");
  assert!(script.is_file());
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    let mode = fs::metadata(&script).expect("script metadata").permissions().mode();
    assert_ne!(mode & 0o111, 0, "expected executable permission bits on scripts/tool.sh");
  }

  let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
  assert!(!manifest.contains("[dev-dependencies]"), "manifest:\n{manifest}");

  if require_tools(
    "new_with_config_files_and_main_extension_builds_and_runs",
    &["ninja", "g++"],
    &[],
  ) {
    let output = jekt(&project).arg("run").output().expect("run jekt run");
    assert_success("jekt run", &output);
    assert!(
      String::from_utf8_lossy(&output.stdout).contains("custom demo"),
      "stdout:\n{}",
      String::from_utf8_lossy(&output.stdout)
    );
  }
}

#[test]
fn new_qt6_app_not_clobbered_by_global_main_content() {
  let tmp = TempDir::new("qt-main");
  let config = tmp.path().join("config.toml");
  write_file(&config, "[new.main]\ncontent = \"int main() { return 42; }\\n\"\n");
  let output = jekt(tmp.path())
    .args(["new", "-t", "qt6-app", "--config"])
    .arg(&config)
    .arg("qapp")
    .output()
    .expect("run jekt new -t qt6-app");
  assert_success("jekt new -t qt6-app", &output);

  let main = fs::read_to_string(tmp.path().join("qapp/src/main.cc")).expect("read qt main");
  assert!(main.contains("QApplication"), "main:\n{main}");
  assert!(!main.contains("return 42"), "main:\n{main}");
}

#[test]
fn c_bin_with_cpp_frameworks_warns_and_falls_back() {
  for framework in ["doctest", "catch2", "gtest", "qt-test"] {
    let tmp = TempDir::new("c-fallback");
    let config = tmp.path().join("config.toml");
    write_file(&config, &format!("[new]\ntest_framework = \"{framework}\"\n"));
    let output = jekt(tmp.path())
      .args(["new", "-t", "c-bin", "--config"])
      .arg(&config)
      .arg("capp")
      .output()
      .expect("run jekt new -t c-bin");
    assert_success(&format!("jekt new -t c-bin ({framework})"), &output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      stderr.contains(&format!(
        "test framework '{framework}' is not supported for C template 'c-bin'"
      )),
      "stderr:\n{stderr}"
    );
    let project = tmp.path().join("capp");
    let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
    assert!(!manifest.contains("[dev-dependencies]"), "manifest:\n{manifest}");
    let test = fs::read_to_string(project.join("tests/basic_test.c")).expect("read C test");
    assert!(test.contains("assert(1 + 1 == 2)"), "test:\n{test}");
    assert!(!project.join("tests/basic_test.cc").exists());
  }

  if require_tools("c_bin_with_cpp_frameworks_warns_and_falls_back", &["ninja", "gcc"], &[]) {
    let tmp = TempDir::new("c-fallback-build");
    let config = tmp.path().join("config.toml");
    write_file(&config, "[new]\ntest_framework = \"doctest\"\n");
    let output = jekt(tmp.path())
      .args(["new", "-t", "c-bin", "--config"])
      .arg(&config)
      .arg("capp")
      .output()
      .expect("run jekt new -t c-bin");
    assert_success("jekt new -t c-bin (build)", &output);
    let project = tmp.path().join("capp");
    let output = jekt(&project).arg("test").output().expect("run jekt test");
    assert_success("jekt test (c-bin fallback)", &output);
  }
}

#[test]
fn non_qt_template_qt_test_warns_and_falls_back() {
  let tmp = TempDir::new("qt-fallback");
  let config = tmp.path().join("config.toml");
  write_file(&config, "[new]\ntest_framework = \"qt-test\"\n");
  let output = jekt(tmp.path()).args(["new", "--config"]).arg(&config).arg("app").output().expect("run jekt new");
  assert_success("jekt new (qt-test fallback)", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("test framework 'qt-test' is not supported for non-Qt template 'bin'"),
    "stderr:\n{stderr}"
  );
  let project = tmp.path().join("app");
  let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
  assert!(!manifest.contains("[dev-dependencies]"), "manifest:\n{manifest}");
  assert!(!manifest.contains("Qt6Test"), "manifest:\n{manifest}");
  let test = fs::read_to_string(project.join("tests/basic_test.cc")).expect("read test");
  assert!(test.contains("assert(1 + 1 == 2)"), "test:\n{test}");
}

#[test]
fn qt_app_templates_emit_tests_only_for_non_none_framework() {
  let tmp = TempDir::new("qt-frameworks");
  let config = tmp.path().join("config.toml");
  write_file(&config, "[new]\ntest_framework = \"qt-test\"\n");

  let output = jekt(tmp.path())
    .args(["new", "-t", "qt6-app", "--config"])
    .arg(&config)
    .arg("q6")
    .output()
    .expect("run jekt new -t qt6-app (qt-test)");
  assert_success("jekt new -t qt6-app (qt-test)", &output);
  let q6 = tmp.path().join("q6");
  let manifest = fs::read_to_string(q6.join("Jekt.toml")).expect("read qt6 manifest");
  assert!(manifest.contains("Qt6Test = \"\""), "manifest:\n{manifest}");
  let test = fs::read_to_string(q6.join("tests/basic_test.cc")).expect("read qt6 test");
  assert!(test.contains("QtTest/QtTest"), "test:\n{test}");
  assert!(test.contains("QTEST_APPLESS_MAIN(BasicTest)"), "test:\n{test}");

  let output = jekt(tmp.path())
    .args(["new", "-t", "qt5-app", "--config"])
    .arg(&config)
    .arg("q5")
    .output()
    .expect("run jekt new -t qt5-app (qt-test)");
  assert_success("jekt new -t qt5-app (qt-test)", &output);
  let q5 = tmp.path().join("q5");
  let manifest = fs::read_to_string(q5.join("Jekt.toml")).expect("read qt5 manifest");
  assert!(manifest.contains("Qt5Test = \"\""), "manifest:\n{manifest}");
  assert!(q5.join("tests/basic_test.cc").is_file());

  let no_cfg = tmp.path().join("no-cfg.toml");
  write_file(&no_cfg, "[new]\n");
  for template in ["qt6-app", "qt5-app", "qt6-lib", "qt5-lib"] {
    let name = format!("none-{template}");
    let output = jekt(tmp.path())
      .args(["new", "-t", template, "--config"])
      .arg(&no_cfg)
      .arg(&name)
      .output()
      .expect("run jekt new (none framework)");
    assert_success(&format!("jekt new -t {template} (none)"), &output);
    let project = tmp.path().join(&name);
    let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
    assert!(!manifest.contains("[dev-dependencies]"), "manifest:\n{manifest}");
    if template.ends_with("-app") {
      assert!(!project.join("tests/basic_test.cc").exists());
    } else {
      assert!(project.join("tests/basic_test.cc").is_file());
    }
  }
}

#[test]
fn framework_test_sources_build_when_framework_available() {
  let cases: &[(&str, &str, &str)] = &[
    ("doctest", "bin", "doctest"),
    ("catch2", "bin", "catch2-with-main"),
    ("gtest", "bin", "gtest_main"),
    ("qt-test", "qt6-app", "Qt6Test"),
  ];
  for (framework, template, module) in cases {
    let test_name = format!("framework_test_sources_build_when_framework_available[{framework}]");
    if !require_tools(&test_name, &["ninja", "g++"], &[module]) {
      continue;
    }
    let tmp = TempDir::new(framework);
    let config = tmp.path().join("config.toml");
    write_file(&config, &format!("[new]\ntest_framework = \"{framework}\"\n"));
    let name = format!("proj-{framework}");
    let output = jekt(tmp.path())
      .args(["new", "-t", template, "--config"])
      .arg(&config)
      .arg(&name)
      .output()
      .expect("run jekt new with framework");
    assert_success(&format!("jekt new -t {template} ({framework})"), &output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      stderr.contains(module),
      "expected note mentioning {module}, stderr:\n{stderr}"
    );
    let project = tmp.path().join(&name);
    let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
    assert!(manifest.contains(&format!("{module} = \"\"")), "manifest:\n{manifest}");
    let mut cmd = jekt(&project);
    cmd.env("QT_QPA_PLATFORM", "offscreen");
    let output = cmd.arg("test").output().expect("run jekt test");
    assert_success(&format!("jekt test ({framework})"), &output);
  }
}

#[test]
fn init_respects_when_exists_skip_and_preserves_existing_files() {
  let tmp = TempDir::new("init");
  let project = tmp.path().join("proj");
  write_file(&project.join("src/main.cc"), "old main\n");
  write_file(&project.join("tests/basic_test.cc"), "old test\n");
  let config = tmp.path().join("config.toml");
  write_file(
    &config,
    r#"[new.main]
content = "new main\n"

[[new.files]]
path = "tests/basic_test.cc"
content = "new test\n"

[[new.files]]
path = "extra.txt"
content = "extra {{name}}\n"
interpolate = true
"#,
  );

  let output = jekt(&project)
    .args(["init", "--name", "demo", "--config"])
    .arg(&config)
    .output()
    .expect("run jekt init");
  assert_success("jekt init", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("skipping [new.main] customization"),
    "expected skip notice, stderr:\n{stderr}"
  );
  assert_eq!(
    fs::read_to_string(project.join("src/main.cc")).expect("read main"),
    "old main\n"
  );
  assert_eq!(
    fs::read_to_string(project.join("tests/basic_test.cc")).expect("read test"),
    "old test\n"
  );
  assert_eq!(
    fs::read_to_string(project.join("extra.txt")).expect("read extra"),
    "extra demo\n"
  );

  // On init, `[[new.files]]` defaults to when_exists = "skip" even without an explicit key.
  let tmp2 = TempDir::new("init-skip-default");
  let project2 = tmp2.path().join("proj");
  write_file(&project2.join("tests/basic_test.cc"), "keep me\n");
  let config2 = tmp2.path().join("config.toml");
  write_file(
    &config2,
    "[[new.files]]\npath = \"tests/basic_test.cc\"\ncontent = \"replacement\\n\"\n",
  );
  let output = jekt(&project2)
    .args(["init", "--config"])
    .arg(&config2)
    .output()
    .expect("run jekt init default skip");
  assert_success("jekt init default skip", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("collides with a built-in scaffold file"), "stderr:\n{stderr}");
  assert_eq!(
    fs::read_to_string(project2.join("tests/basic_test.cc")).expect("read kept test"),
    "keep me\n"
  );

  // Explicit when_exists = "error" aborts init before writing any files.
  let tmp3 = TempDir::new("init-error");
  let project3 = tmp3.path().join("proj");
  fs::create_dir_all(&project3).expect("create project dir");
  let config3 = tmp3.path().join("config.toml");
  write_file(
    &config3,
    "[[new.files]]\npath = \"Jekt.toml\"\ncontent = \"x\"\nwhen_exists = \"error\"\n",
  );
  let output = jekt(&project3).args(["init", "--config"]).arg(&config3).output().expect("run jekt init collision");
  assert_failure("jekt init collision", &output);
  assert!(!project3.join("Jekt.toml").exists());
}

#[test]
fn no_user_config_ignores_xdg_config_and_config_conflicts() {
  let tmp = TempDir::new("xdg");
  let xdg = tmp.path().join("xdg");
  write_file(&xdg.join("jekt/config.toml"), "[new.main]\nextension = \".cxx\"\n");
  let work = tmp.path().join("work");
  fs::create_dir_all(&work).expect("create work dir");

  let output = jekt(&work)
    .env("XDG_CONFIG_HOME", &xdg)
    .args(["new", "withcfg"])
    .output()
    .expect("run jekt new with XDG config");
  assert_success("jekt new (XDG config)", &output);
  assert!(work.join("withcfg/src/main.cxx").is_file());

  let output = jekt(&work)
    .env("XDG_CONFIG_HOME", &xdg)
    .args(["new", "--no-user-config", "ignored"])
    .output()
    .expect("run jekt new --no-user-config");
  assert_success("jekt new --no-user-config", &output);
  assert!(work.join("ignored/src/main.cc").is_file());

  let output = jekt(&work)
    .env("XDG_CONFIG_HOME", &xdg)
    .args(["new", "conflict", "--config"])
    .arg(tmp.path().join("some.toml"))
    .arg("--no-user-config")
    .output()
    .expect("run jekt new with conflicting flags");
  assert_failure("jekt new --config --no-user-config", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("cannot be used with"), "stderr:\n{stderr}");
  assert!(!work.join("conflict").exists());

  let output = jekt(&work)
    .args(["new", "--config"])
    .arg(tmp.path().join("missing.toml"))
    .arg("missingcfg")
    .output()
    .expect("run jekt new with missing config");
  assert_failure("jekt new --config missing", &output);
  assert!(!work.join("missingcfg").exists());
}

#[test]
fn invalid_config_or_collision_leaves_no_partial_directory() {
  let tmp = TempDir::new("atomic");

  // Unknown key in config aborts before creating the project directory.
  let bad = tmp.path().join("bad.toml");
  write_file(&bad, "[new]\nunknown_key = true\n");
  let work = tmp.path().join("work");
  fs::create_dir_all(&work).expect("create work dir");
  let output = jekt(&work)
    .args(["new", "--config"])
    .arg(&bad)
    .arg("badproj")
    .output()
    .expect("run jekt new with invalid config");
  assert_failure("jekt new invalid config", &output);
  assert!(!work.join("badproj").exists());

  // Collision with built-in file leaves no partial directory behind.
  let collide = tmp.path().join("collide.toml");
  write_file(
    &collide,
    "[[new.files]]\npath = \"Jekt.toml\"\ncontent = \"x\"\nwhen_exists = \"error\"\n",
  );
  let output = jekt(&work)
    .args(["new", "--config"])
    .arg(&collide)
    .arg("collideproj")
    .output()
    .expect("run jekt new with collision");
  assert_failure("jekt new collision", &output);
  assert!(!work.join("collideproj").exists());

  // A pre-existing empty destination directory is preserved on failure.
  let existing = work.join("empty");
  fs::create_dir_all(&existing).expect("create empty destination");
  let output = jekt(&work)
    .args(["new", "--config"])
    .arg(&collide)
    .arg("empty")
    .output()
    .expect("run jekt new into empty dir");
  assert_failure("jekt new collision (empty dir)", &output);
  assert!(existing.is_dir(), "pre-existing empty directory must be preserved");
  assert_eq!(
    fs::read_dir(&existing).expect("read empty dir").count(),
    0,
    "pre-existing empty directory must stay empty"
  );
}
