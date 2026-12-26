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
    let path = std::env::temp_dir().join(format!("jekt-scaffold-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn jekt(cwd: &Path) -> Command {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_jekt"));
  cmd.current_dir(cwd);
  let isolated_xdg = std::env::temp_dir().join(format!("jekt-scaffold-no-xdg-{}", std::process::id()));
  cmd.env("XDG_CONFIG_HOME", isolated_xdg);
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

fn command_available(name: &str) -> bool {
  Command::new(name)
    .arg("--version")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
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

fn tool_major_version(tool: &Path) -> Option<u32> {
  let output = Command::new(tool).arg("--version").output().ok()?;
  if !output.status.success() {
    return None;
  }
  let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
  text.push_str(&String::from_utf8_lossy(&output.stderr));
  let first_line = text.lines().next()?.trim();
  first_line.split_whitespace().nth(1)?.split('.').next()?.parse().ok()
}

fn resolve_qt_tool(major: &str, tool: &str) -> Option<PathBuf> {
  if let Some(pkgconf) = ["pkgconf", "pkg-config"].into_iter().find(|bin| command_available(bin)) {
    for var in ["libexecdir", "host_bins", "bindir"] {
      let output = Command::new(pkgconf).args([&format!("--variable={var}"), &format!("Qt{major}Core")]).output().ok();
      if let Some(output) = output
        && output.status.success()
      {
        let dir = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !dir.is_empty() {
          let candidate = PathBuf::from(dir).join(tool);
          if is_executable(&candidate) && tool_major_version(&candidate) == major.parse().ok() {
            return Some(candidate);
          }
        }
      }
    }
  }
  for candidate in [format!("{tool}-qt{major}"), tool.to_string()] {
    if let Some(path) = find_on_path(&candidate)
      && tool_major_version(&path) == major.parse().ok()
    {
      return Some(path);
    }
  }
  None
}

fn require_qt_widgets(major: &str) -> bool {
  let mut missing = Vec::new();
  for tool in ["ninja", "g++", "pkgconf"] {
    if !command_available(tool) {
      missing.push(tool.to_string());
    }
  }
  let pkgconf_ok = command_available("pkgconf")
    && Command::new("pkgconf")
      .args(["--exists", &format!("Qt{major}Core"), &format!("Qt{major}Widgets")])
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status()
      .map(|status| status.success())
      .unwrap_or(false);
  if !pkgconf_ok {
    missing.push(format!("pkgconf Qt{major}Core/Qt{major}Widgets"));
  }
  for tool in ["moc", "uic", "rcc"] {
    if resolve_qt_tool(major, tool).is_none() {
      missing.push(format!("Qt {major} {tool}"));
    }
  }
  if !missing.is_empty() {
    println!("SKIP: Qt {major} Widgets prerequisites missing: {}", missing.join(", "));
    return false;
  }
  true
}

#[test]
fn template_selection_uses_template_flag_only() {
  let tmp = TempDir::new("flags");
  let output = jekt(tmp.path()).args(["new", "app", "--lib"]).output().expect("run jekt new --lib");
  assert_failure("jekt new --lib", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("unexpected argument '--lib'"), "stderr:\n{stderr}");

  for flag in ["--header-only", "--qt", "--c"] {
    let output = jekt(tmp.path()).args(["new", "app", flag]).output().expect("run jekt new with removed flag");
    assert_failure(&format!("jekt new {flag}"), &output);
  }

  let output = jekt(tmp.path()).args(["new", "app", "-t", "qt"]).output().expect("run jekt new -t qt");
  assert_failure("jekt new -t qt", &output);
  assert!(!tmp.path().join("app").exists(), "removed template must not create a project");
}

#[test]
fn non_qt_templates_generate_expected_layouts() {
  type TemplateCase<'a> = (&'a str, &'a str, &'a [&'a str], &'a [&'a str], &'a [&'a str]);
  let tmp = TempDir::new("non-qt");
  let cases: &[TemplateCase] = &[
    (
      "bin",
      "C++ binary",
      &["[package]", "name = \"bin\""],
      &["include/bin/bin.hh", "src/main.cc", "tests/basic_test.cc"],
      &["[lib]"],
    ),
    (
      "lib",
      "C++ library",
      &["[lib]", "kind = \"static\"", "export-pc = true"],
      &["include/lib/lib.hh", "src/lib.cc", "examples/basic.cc", "tests/basic_test.cc"],
      &[],
    ),
    (
      "header-only",
      "header-only",
      &["[lib]", "kind = \"header-only\"", "export-pc = true"],
      &[
        "include/header-only/header-only.hh",
        "examples/basic.cc",
        "tests/basic_test.cc",
      ],
      &["src/lib.cc"],
    ),
    (
      "c-bin",
      "C binary",
      &["[package]"],
      &["include/c-bin/c-bin.h", "src/main.c", "tests/basic_test.c"],
      &["src/main.cc"],
    ),
    (
      "c-lib",
      "C library",
      &["[lib]", "kind = \"static\""],
      &["include/c-lib/c-lib.h", "src/lib.c", "examples/basic.c", "tests/basic_test.c"],
      &[],
    ),
    (
      "mixed",
      "hybrid",
      &["[package]"],
      &["include/mixed/core.h", "src/core.c", "src/main.cc", "tests/basic_test.cc"],
      &["[lib]"],
    ),
  ];

  for (template, label, manifest_needles, files, manifest_absent) in cases {
    let output = jekt(tmp.path()).args(["new", template, "-t", template]).output().expect("run jekt new");
    assert_success(&format!("jekt new -t {template}"), &output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(label), "expected kind label `{label}` in stdout:\n{stdout}");
    let project = tmp.path().join(template);
    let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read Jekt.toml");
    for needle in *manifest_needles {
      assert!(
        manifest.contains(needle),
        "{template}: manifest missing `{needle}`:\n{manifest}"
      );
    }
    for needle in *manifest_absent {
      assert!(
        !manifest.contains(needle),
        "{template}: manifest unexpectedly contains `{needle}`:\n{manifest}"
      );
    }
    for rel in *files {
      assert!(project.join(rel).is_file(), "{template}: missing {rel}");
    }
    assert!(!manifest.contains("[qt]"), "{template}: unexpected [qt] section:\n{manifest}");
  }
}

#[test]
fn init_uses_template_flag_and_rejects_removed_shortcuts() {
  let tmp = TempDir::new("init");
  let project = tmp.path().join("proj");
  fs::create_dir_all(&project).expect("create project dir");

  let output = jekt(&project).args(["init", "--name", "demo", "-t", "lib"]).output().expect("run jekt init");
  assert_success("jekt init -t lib", &output);
  let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read Jekt.toml");
  assert!(manifest.contains("name = \"demo\""), "manifest:\n{manifest}");
  assert!(manifest.contains("kind = \"static\""), "manifest:\n{manifest}");
  assert!(project.join("src/lib.cc").is_file());

  let other = tmp.path().join("other");
  fs::create_dir_all(&other).expect("create other dir");
  let output = jekt(&other).args(["init", "--header-only"]).output().expect("run jekt init with removed flag");
  assert_failure("jekt init --header-only", &output);
  assert!(!other.join("Jekt.toml").exists());
}

#[test]
fn qt_templates_generate_expected_manifests_and_files() {
  let tmp = TempDir::new("qt-gen");
  let cases: &[(&str, &str, bool)] = &[
    ("qt6-app", "6", false),
    ("qt6-lib", "6", true),
    ("qt5-app", "5", false),
    ("qt5-lib", "5", true),
  ];

  for (template, version, is_lib) in cases {
    let output = jekt(tmp.path()).args(["new", template, "-t", template]).output().expect("run jekt new");
    assert_success(&format!("jekt new -t {template}"), &output);
    let project = tmp.path().join(template);
    let manifest = fs::read_to_string(project.join("Jekt.toml")).expect("read Jekt.toml");
    assert!(manifest.contains("[qt]"), "{template}: missing [qt]:\n{manifest}");
    assert!(manifest.contains("enabled = true"), "{template}: manifest:\n{manifest}");
    assert!(
      manifest.contains(&format!("version = \"{version}\"")),
      "{template}: manifest:\n{manifest}"
    );
    assert!(
      manifest.contains("modules = [\"Widgets\", \"Gui\", \"Core\"]"),
      "{template}: manifest:\n{manifest}"
    );
    if *is_lib {
      assert!(manifest.contains("[lib]"), "{template}: missing [lib]:\n{manifest}");
      assert!(manifest.contains("kind = \"static\""), "{template}: manifest:\n{manifest}");
      assert!(manifest.contains("export-pc = true"), "{template}: manifest:\n{manifest}");
      assert!(project.join(format!("include/{template}/{template}.hh")).is_file());
      assert!(project.join("src/lib.cc").is_file());
      assert!(project.join("examples/basic.cc").is_file());
      assert!(project.join("tests/basic_test.cc").is_file());
    } else {
      assert!(!manifest.contains("[lib]"), "{template}: unexpected [lib]:\n{manifest}");
      assert!(project.join("include").join(template).join("main_window.hh").is_file());
      assert!(project.join("src/main_window.cc").is_file());
      assert!(project.join("src/main.cc").is_file());
    }
  }
}

#[test]
fn qt_app_templates_build_when_toolchain_available() {
  for (template, major) in [("qt6-app", "6"), ("qt5-app", "5")] {
    if !require_qt_widgets(major) {
      continue;
    }
    let tmp = TempDir::new("qt-app");
    let output = jekt(tmp.path()).args(["new", template, "-t", template]).output().expect("run jekt new");
    assert_success(&format!("jekt new -t {template}"), &output);
    let project = tmp.path().join(template);
    let output = jekt(&project).arg("build").output().expect("run jekt build");
    assert_success(&format!("jekt build ({template})"), &output);
    assert!(project.join("target/dev").join(template).is_file());
  }
}

#[test]
fn qt_lib_templates_test_when_toolchain_available() {
  for (template, major) in [("qt6-lib", "6"), ("qt5-lib", "5")] {
    if !require_qt_widgets(major) {
      continue;
    }
    let tmp = TempDir::new("qt-lib");
    let output = jekt(tmp.path()).args(["new", template, "-t", template]).output().expect("run jekt new");
    assert_success(&format!("jekt new -t {template}"), &output);
    let project = tmp.path().join(template);
    let output = jekt(&project).arg("test").output().expect("run jekt test");
    assert_success(&format!("jekt test ({template})"), &output);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
      stdout.contains("Running test:") && stdout.contains("basic_test"),
      "expected basic_test to run, stdout:\n{stdout}"
    );

    let output = jekt(&project)
      .env("QT_QPA_PLATFORM", "offscreen")
      .args(["run", "--example", "basic"])
      .output()
      .expect("run jekt run --example basic");
    assert_success(&format!("jekt run --example basic ({template})"), &output);
    assert!(
      String::from_utf8_lossy(&output.stdout).contains("counter = 1"),
      "unexpected example output:\n{}",
      String::from_utf8_lossy(&output.stdout)
    );
  }
}
