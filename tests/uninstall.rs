use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod common;
use common::exe_name;

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
  path: PathBuf,
}

impl TempDir {
  fn new(tag: &str) -> Self {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock before epoch").as_nanos();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-uninstall-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn require_tools(test_name: &str, tools: &[&str]) -> bool {
  let missing: Vec<&str> = tools.iter().copied().filter(|tool| !command_available(tool)).collect();
  if !missing.is_empty() {
    println!("SKIP: {test_name} - missing required tools: {}", missing.join(", "));
    return false;
  }
  true
}

fn join_destdir(destdir: &Path, prefix: &Path) -> PathBuf {
  let mut out = destdir.to_path_buf();
  for component in prefix.components() {
    match component {
      Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
      Component::Normal(part) => out.push(part),
      Component::ParentDir => out.push(".."),
    }
  }
  out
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

fn package_manifest(name: &str, extra: &str) -> String {
  format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nstd = \"c++17\"\nc-std = \"c17\"\n\n{extra}")
}

fn write_bin_project(project_dir: &Path, name: &str) {
  write_file(&project_dir.join("Jekt.toml"), &package_manifest(name, ""));
  write_file(&project_dir.join("src/main.cc"), "int main() { return 0; }\n");
}

fn write_lib_bin_project(project_dir: &Path, name: &str) {
  write_file(
    &project_dir.join("Jekt.toml"),
    &package_manifest(
      name,
      &format!("[lib]\nkind = \"static\"\n\n[build]\nexclude = [\"include/{name}/excluded.hh\"]\n"),
    ),
  );
  write_file(&project_dir.join(format!("include/{name}/pub.hh")), "#pragma once\n");
  write_file(&project_dir.join(format!("include/{name}/excluded.hh")), "#error excluded\n");
  write_file(&project_dir.join("src/lib.cc"), "int lib_fn() { return 1; }\n");
  write_file(&project_dir.join("src/bin/tool.cc"), "int main() { return 0; }\n");
}

#[test]
fn uninstall_binary_from_default_home_prefix() {
  let test_name = "uninstall_binary_from_default_home_prefix";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("home");
  let home = tmp.path().join("home");
  fs::create_dir_all(&home).expect("create home");
  let project = tmp.path().join("project");
  write_bin_project(&project, "uninstallbin");
  let install_output = jekt(&project).arg("install").env("HOME", &home).output().expect("install project");
  assert_success("jekt install", &install_output);
  let prefix_bin = home.join(".jekt/bin");
  let installed = prefix_bin.join(exe_name("uninstallbin"));
  assert!(installed.is_file());

  let output = jekt(&project).arg("uninstall").env("HOME", &home).output().expect("uninstall project");
  assert_success("jekt uninstall", &output);
  assert!(!installed.exists());
  assert!(prefix_bin.is_dir());
}

#[test]
fn uninstall_static_lib_project_prunes_headers_and_keeps_skeleton() {
  let test_name = "uninstall_static_lib_project_prunes_headers_and_keeps_skeleton";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("lib");
  let project = tmp.path().join("project");
  write_lib_bin_project(&project, "uninstalllib");
  let prefix = tmp.path().join("prefix");
  let install_output = jekt(&project).args(["install", "--prefix"]).arg(&prefix).output().expect("install library project");
  assert_success("jekt install", &install_output);
  assert!(!prefix.join("include/uninstalllib/excluded.hh").exists());
  assert!(prefix.join("include/uninstalllib/pub.hh").is_file());
  assert!(prefix.join("lib/libuninstalllib.a").is_file());
  assert!(prefix.join("lib/pkgconfig/uninstalllib.pc").is_file());
  assert!(prefix.join("bin").join(exe_name("tool")).is_file());

  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .output()
    .expect("uninstall library project");
  assert_success("jekt uninstall", &output);
  assert!(!prefix.join("lib/libuninstalllib.a").exists());
  assert!(!prefix.join("lib/pkgconfig/uninstalllib.pc").exists());
  assert!(!prefix.join("bin").join(exe_name("tool")).exists());
  assert!(!prefix.join("include/uninstalllib/pub.hh").exists());
  assert!(!prefix.join("include/uninstalllib").exists());
  assert!(prefix.join("include").is_dir());
  assert!(prefix.join("bin").is_dir());
  assert!(prefix.join("lib").is_dir());
  assert!(prefix.join("lib/pkgconfig").is_dir());
}

#[test]
fn uninstall_keeps_nonempty_header_subdir_with_unrelated_file() {
  let test_name = "uninstall_keeps_nonempty_header_subdir_with_unrelated_file";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("extra-header");
  let project = tmp.path().join("project");
  write_lib_bin_project(&project, "keepsdir");
  let prefix = tmp.path().join("prefix");
  let install_output = jekt(&project).args(["install", "--prefix"]).arg(&prefix).output().expect("install library project");
  assert_success("jekt install", &install_output);
  let extra = prefix.join("include/keepsdir/extra.h");
  write_file(&extra, "keep\n");
  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .output()
    .expect("uninstall library project");
  assert_success("jekt uninstall", &output);
  assert!(extra.is_file());
  assert!(prefix.join("include/keepsdir").is_dir());
  assert!(!prefix.join("include/keepsdir/pub.hh").exists());
}

#[test]
fn uninstall_prefix_destdir_and_destdir_override() {
  let test_name = "uninstall_prefix_destdir_and_destdir_override";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("destdir");
  let project = tmp.path().join("project");
  write_bin_project(&project, "stageuninstall");
  let prefix = tmp.path().join("opt/jekt-uninstall-test");
  let stage_env = tmp.path().join("stage-env");
  let install_output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .env("DESTDIR", &stage_env)
    .output()
    .expect("staged install");
  assert_success("staged install", &install_output);
  let env_bin = join_destdir(&stage_env, &prefix).join("bin").join(exe_name("stageuninstall"));
  assert!(env_bin.is_file());
  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .env("DESTDIR", &stage_env)
    .output()
    .expect("staged uninstall");
  assert_success("staged uninstall", &output);
  assert!(!env_bin.exists());

  let stage_cli = tmp.path().join("stage-cli");
  let stage_ignored = tmp.path().join("stage-ignored");
  let install_output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .arg("--destdir")
    .arg(&stage_cli)
    .env("DESTDIR", &stage_ignored)
    .output()
    .expect("cli staged install");
  assert_success("cli staged install", &install_output);
  let cli_bin = join_destdir(&stage_cli, &prefix).join("bin").join(exe_name("stageuninstall"));
  assert!(cli_bin.is_file());
  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .arg("--destdir")
    .arg(&stage_cli)
    .env("DESTDIR", &stage_ignored)
    .output()
    .expect("cli staged uninstall");
  assert_success("cli staged uninstall", &output);
  assert!(!cli_bin.exists());
  assert!(!stage_ignored.exists());
}

#[test]
fn uninstall_bin_filter_and_unknown_bin() {
  let test_name = "uninstall_bin_filter_and_unknown_bin";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("bin-filter");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("uninstallfilter", "[lib]\nkind = \"static\"\n"),
  );
  write_file(&project.join("include/uninstallfilter/pub.hh"), "#pragma once\n");
  write_file(&project.join("src/lib.cc"), "int lib_fn() { return 1; }\n");
  write_file(&project.join("src/bin/tool.cc"), "int main() { return 0; }\n");
  write_file(&project.join("src/bin/other.cc"), "int main() { return 1; }\n");
  let prefix = tmp.path().join("prefix");
  let install_output = jekt(&project).args(["install", "--prefix"]).arg(&prefix).output().expect("install project");
  assert_success("jekt install", &install_output);
  let tool = prefix.join("bin").join(exe_name("tool"));
  let other = prefix.join("bin").join(exe_name("other"));
  let lib = prefix.join("lib/libuninstallfilter.a");
  let header = prefix.join("include/uninstallfilter/pub.hh");
  let pc = prefix.join("lib/pkgconfig/uninstallfilter.pc");
  assert!(tool.is_file() && other.is_file() && lib.is_file() && header.is_file() && pc.is_file());

  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .args(["--bin", "tool"])
    .output()
    .expect("uninstall --bin tool");
  assert_success("jekt uninstall --bin tool", &output);
  assert!(!tool.exists());
  assert!(other.is_file() && lib.is_file() && header.is_file() && pc.is_file());

  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .args(["--bin", "does_not_exist"])
    .output()
    .expect("uninstall unknown bin");
  assert!(!output.status.success(), "unknown bin should fail");
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(combined.contains("Binary target 'does_not_exist' not found"));
  assert!(other.is_file() && lib.is_file() && header.is_file() && pc.is_file());
}

#[test]
fn uninstall_dry_run_keeps_files() {
  let test_name = "uninstall_dry_run_keeps_files";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("dry-run");
  let project = tmp.path().join("project");
  write_bin_project(&project, "dryuninstall");
  let prefix = tmp.path().join("prefix");
  let install_output = jekt(&project).args(["install", "--prefix"]).arg(&prefix).output().expect("install project");
  assert_success("jekt install", &install_output);
  let bin = prefix.join("bin").join(exe_name("dryuninstall"));
  let output = jekt(&project)
    .args(["uninstall", "--prefix"])
    .arg(&prefix)
    .arg("--dry-run")
    .output()
    .expect("dry-run uninstall");
  assert_success("jekt uninstall --dry-run", &output);
  assert!(String::from_utf8_lossy(&output.stdout).contains("[dry-run] remove"));
  assert!(bin.is_file());
}

#[test]
fn uninstall_is_idempotent() {
  let test_name = "uninstall_is_idempotent";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("idempotent");
  let project = tmp.path().join("project");
  write_bin_project(&project, "idempotentuninstall");
  let prefix = tmp.path().join("prefix");
  let install_output = jekt(&project).args(["install", "--prefix"]).arg(&prefix).output().expect("install project");
  assert_success("jekt install", &install_output);
  let bin = prefix.join("bin").join(exe_name("idempotentuninstall"));

  let output = jekt(&project).args(["uninstall", "--prefix"]).arg(&prefix).output().expect("uninstall project");
  assert_success("jekt uninstall", &output);
  assert!(!bin.exists());
  let output = jekt(&project).args(["uninstall", "--prefix"]).arg(&prefix).output().expect("second uninstall");
  assert_success("second jekt uninstall", &output);
  assert!(String::from_utf8_lossy(&output.stdout).contains("Nothing to uninstall"));
}
