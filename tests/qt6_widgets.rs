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
    let path = std::env::temp_dir().join(format!("jekt-qt6-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn find_pkgconf() -> Option<String> {
  ["pkgconf", "pkg-config"].into_iter().find(|tool| find_on_path(tool).is_some()).map(str::to_string)
}

fn qt6_variable(pkgconf: &str, var: &str) -> Option<PathBuf> {
  let output = Command::new(pkgconf).args([&format!("--variable={var}"), "Qt6Core"]).output().ok()?;
  if !output.status.success() {
    return None;
  }
  let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
  if value.is_empty() { None } else { Some(PathBuf::from(value)) }
}

/// Resolve Qt 6 `moc`/`uic`/`rcc` the same way `resolve_qt_toolchain` does:
/// `libexecdir`, `host_bins`, `bindir` from `Qt6Core`, then `<tool>-qt6` / `<tool>` on `$PATH`.
fn resolve_qt6_tool(pkgconf: &str, tool: &str) -> Option<PathBuf> {
  for var in ["libexecdir", "host_bins", "bindir"] {
    if let Some(dir) = qt6_variable(pkgconf, var) {
      let candidate = dir.join(tool);
      if is_executable(&candidate) {
        return Some(candidate);
      }
    }
  }
  for alt in [format!("{tool}-qt6"), tool.to_string()] {
    if let Some(path) = find_on_path(&alt) {
      return Some(path);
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
  // Version output looks like `moc 6.12.1`, `uic 6.12.1`, or `rcc 6.12.1`.
  first_line.split_whitespace().nth(1)?.split('.').next()?.parse().ok()
}

fn require_qt6_widgets(test_name: &str) -> bool {
  let mut missing = Vec::new();
  if find_on_path("ninja").is_none() {
    missing.push("ninja".to_string());
  }
  let Some(pkgconf) = find_pkgconf() else {
    missing.push("pkgconf".to_string());
    eprintln!(
      "SKIP: {test_name} - missing required Qt6 Widgets prerequisites: {}",
      missing.join(", ")
    );
    return false;
  };
  let pkgconf_ok = Command::new(&pkgconf)
    .args(["--exists", "Qt6Core", "Qt6Widgets"])
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false);
  if !pkgconf_ok {
    missing.push("pkgconf Qt6Core/Qt6Widgets".to_string());
  }
  if find_on_path("g++").is_none() {
    missing.push("g++".to_string());
  }
  for tool in ["moc", "uic", "rcc"] {
    match resolve_qt6_tool(&pkgconf, tool) {
      Some(path) if tool_major_version(&path) == Some(6) => {}
      Some(path) => missing.push(format!("Qt6 {tool} (found {} with a non-6 version)", path.display())),
      None => missing.push(format!("Qt6 {tool}")),
    }
  }
  if !missing.is_empty() {
    eprintln!(
      "SKIP: {test_name} - missing required Qt6 Widgets prerequisites: {}",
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

#[test]
fn qt6_widgets_builds_and_runs_offscreen() {
  let test_name = "qt6_widgets_builds_and_runs_offscreen";
  if !require_qt6_widgets(test_name) {
    return;
  }

  let tmp = TempDir::new("widgets");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qt6w\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n[qt]\nenabled = true\nversion = \"6\"\nmodules = [\"Widgets\"]\n",
  );
  write_file(
    &project.join("src/main.cpp"),
    r#"#include <QApplication>
#include <QObject>
#include <QPushButton>
#include <QWidget>
#include <iostream>

class CounterWidget : public QWidget {
  Q_OBJECT
public:
  explicit CounterWidget(QWidget* parent = nullptr) : QWidget(parent) {}
  int clicks() const { return clicks_; }
public slots:
  void onClicked() { ++clicks_; }
private:
  int clicks_ = 0;
};

int main(int argc, char** argv) {
  QApplication app(argc, argv);
  CounterWidget widget;
  QPushButton button("Click", &widget);
  QObject::connect(&button, &QPushButton::clicked, &widget, &CounterWidget::onClicked);
  widget.show();
  button.click();
  std::cout << "qt6-widgets-ok clicks=" << widget.clicks() << "\n";
  return widget.clicks() == 1 ? 0 : 1;
}
#include "main.moc"
"#,
  );

  let output = jekt(&project).arg("generate").output().expect("run jekt generate for Qt 6 Widgets");
  assert_success("jekt generate (Qt 6 Widgets)", &output);
  let ninja = fs::read_to_string(project.join("target/dev/build.ninja")).expect("read build.ninja");
  assert!(ninja.contains(": qt_moc_"), "missing inline Qt MOC edge:\n{ninja}");
  assert!(ninja.contains("-DQT_WIDGETS_LIB"), "missing Qt6Widgets cflags:\n{ninja}");
  assert!(ninja.contains("-lQt6Widgets"), "missing Qt6Widgets link flags:\n{ninja}");
  let cxxflags = ninja.lines().find(|line| line.starts_with("cxxflags = ")).expect("cxxflags line");
  assert_eq!(
    cxxflags.matches("-fPIC").count(),
    1,
    "expected a single -fPIC in cxxflags: {cxxflags}"
  );
  let moc_path = project.join("target/dev/qt/moc_inline/src_main/main.moc");
  assert!(
    ninja.contains(&format!("build {}: qt_moc_", moc_path.display())),
    "missing inline main.moc edge:\n{ninja}"
  );

  let run = jekt(&project).arg("run").output().expect("run jekt run for Qt 6 Widgets");
  assert_success("jekt run (Qt 6 Widgets)", &run);
  let stdout = String::from_utf8_lossy(&run.stdout);
  assert!(
    stdout.contains("qt6-widgets-ok clicks=1"),
    "unexpected Qt 6 Widgets runtime output:\n{stdout}"
  );
}
