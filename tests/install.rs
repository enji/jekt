use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod common;
use common::{exe_name, norm_path};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
  path: PathBuf,
}

impl TempDir {
  fn new(tag: &str) -> Self {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock before epoch").as_nanos();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-install-{tag}-{}-{id}-{nanos}", std::process::id()));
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

#[cfg(unix)]
fn file_mode(path: &Path) -> u32 {
  use std::os::unix::fs::PermissionsExt;
  fs::metadata(path).expect("read file metadata").permissions().mode() & 0o777
}

fn assert_mode(path: &Path, expected: u32) {
  #[cfg(unix)]
  assert_eq!(file_mode(path), expected);
  #[cfg(not(unix))]
  let _ = (path, expected);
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

fn command_available(name: &str) -> bool {
  Command::new(name)
    .arg("--version")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
}

fn find_pkgconf() -> Option<String> {
  ["pkgconf", "pkg-config"].into_iter().find(|tool| command_available(tool)).map(str::to_string)
}

fn require_tools(test_name: &str, tools: &[&str]) -> bool {
  let missing: Vec<&str> = tools.iter().copied().filter(|tool| !command_available(tool)).collect();
  if !missing.is_empty() {
    println!("SKIP: {test_name} - missing required tools: {}", missing.join(", "));
    return false;
  }
  true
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

fn path_with_prefix(bin_dir: &Path) -> OsString {
  let base = std::env::var_os("PATH").unwrap_or_default();
  let mut entries = vec![bin_dir.to_path_buf()];
  entries.extend(std::env::split_paths(&base));
  std::env::join_paths(entries).expect("join PATH")
}

fn write_bin_project(project_dir: &Path, name: &str, message: &str) {
  write_file(&project_dir.join("Jekt.toml"), &package_manifest(name, ""));
  write_file(
    &project_dir.join("src/main.cc"),
    &format!("#include <iostream>\nint main() {{ std::cout << \"{message}\\n\"; return 0; }}\n"),
  );
}

fn write_static_lib_bin_project(project_dir: &Path, name: &str) {
  write_file(
    &project_dir.join("Jekt.toml"),
    &package_manifest(name, "[lib]\nkind = \"static\"\n"),
  );
  write_file(&project_dir.join("include/demo.hh"), "#pragma once\nint demo_value();\n");
  write_file(
    &project_dir.join("src/lib.cc"),
    "#include \"demo.hh\"\nint demo_value() { return 9; }\n",
  );
  write_file(
    &project_dir.join("src/main.cc"),
    "#include <iostream>\n#include \"demo.hh\"\nint main() { std::cout << demo_value() << std::endl; return 0; }\n",
  );
}

#[test]
fn install_default_home_prefix_builds_release_and_warns_path() {
  let test_name = "install_default_home_prefix_builds_release_and_warns_path";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("default-home");
  let home = tmp.path().join("home");
  fs::create_dir_all(&home).expect("create home dir");
  let project = tmp.path().join("project");
  write_bin_project(&project, "installbin", "install-ok");
  let base_path = std::env::var_os("PATH").unwrap_or_default();

  let output = jekt(&project)
    .arg("install")
    .env("HOME", &home)
    .env("PATH", &base_path)
    .output()
    .expect("run jekt install");
  assert_success("jekt install default home prefix", &output);

  let prefix = home.join(".jekt");
  let installed = prefix.join("bin").join(exe_name("installbin"));
  assert!(installed.is_file(), "expected installed binary at {}", installed.display());
  assert_mode(&installed, 0o755);
  assert!(project.join("target/release").join(exe_name("installbin")).is_file());
  assert!(project.join("target/release/build.ninja").is_file());

  let run_output = Command::new(&installed).output().expect("run installed binary");
  assert_success("installed binary", &run_output);
  assert!(String::from_utf8_lossy(&run_output.stdout).contains("install-ok"));

  let stderr = String::from_utf8_lossy(&output.stderr);
  let bin_dir = prefix.join("bin");
  let expected = format!(
    "warning: {} is not in PATH; add it to run installed binaries directly (e.g. export PATH=\"{}$PATH\")",
    bin_dir.display(),
    bin_dir.display()
  );
  assert!(stderr.contains(&expected), "expected PATH warning, stderr:\n{stderr}");
}

#[test]
fn install_suppresses_path_warning_when_prefix_bin_is_in_path() {
  let test_name = "install_suppresses_path_warning_when_prefix_bin_is_in_path";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("path-present");
  let home = tmp.path().join("home");
  fs::create_dir_all(&home).expect("create home dir");
  let project = tmp.path().join("project");
  write_bin_project(&project, "installbinpath", "install-ok");
  let prefix_bin = home.join(".jekt/bin");
  let path_env = path_with_prefix(&prefix_bin);

  let output = jekt(&project)
    .arg("install")
    .env("HOME", &home)
    .env("PATH", &path_env)
    .output()
    .expect("run jekt install");
  assert_success("jekt install with prefix bin in PATH", &output);
  assert!(prefix_bin.join(exe_name("installbinpath")).is_file());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(!stderr.contains("is not in PATH"), "unexpected PATH warning:\n{stderr}");
}

#[test]
fn install_explicit_prefix_destdir_and_destdir_flag_override() {
  let test_name = "install_explicit_prefix_destdir_and_destdir_flag_override";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("destdir");
  let project = tmp.path().join("project");
  write_static_lib_bin_project(&project, "stageapp");
  let prefix = tmp.path().join("opt/jekt-stage-test");

  let stage_env = tmp.path().join("stage-env");
  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .env("DESTDIR", &stage_env)
    .output()
    .expect("run jekt install with DESTDIR");
  assert_success("jekt install with DESTDIR", &output);

  let stage_root = join_destdir(&stage_env, &prefix);
  assert!(stage_root.join("bin").join(exe_name("stageapp")).is_file());
  assert!(stage_root.join("lib/libstageapp.a").is_file());
  assert!(stage_root.join("include/demo.hh").is_file());
  let pc_path = stage_root.join("lib/pkgconfig/stageapp.pc");
  assert!(pc_path.is_file());
  let pc = fs::read_to_string(&pc_path).expect("read staged .pc");
  assert!(pc.contains(&format!("prefix={}", norm_path(&prefix))));
  assert!(pc.contains("libdir=${prefix}/lib"));
  assert!(pc.contains("includedir=${prefix}/include"));
  assert!(
    !pc.contains(&stage_env.display().to_string()),
    "staged .pc must use unstaged prefix:\n{pc}"
  );
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    !stderr.contains("is not in PATH"),
    "unexpected PATH warning during staging:\n{stderr}"
  );

  let stage_cli = tmp.path().join("stage-cli");
  let stage_env_ignored = tmp.path().join("stage-env-ignored");
  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .arg("--destdir")
    .arg(&stage_cli)
    .env("DESTDIR", &stage_env_ignored)
    .output()
    .expect("run jekt install with --destdir override");
  assert_success("jekt install with --destdir override", &output);
  let cli_root = join_destdir(&stage_cli, &prefix);
  assert!(cli_root.join("bin").join(exe_name("stageapp")).is_file());
  assert!(cli_root.join("lib/pkgconfig/stageapp.pc").is_file());
  assert!(!stage_env_ignored.exists(), "DESTDIR should be overridden by --destdir");
  let pc = fs::read_to_string(cli_root.join("lib/pkgconfig/stageapp.pc")).expect("read override .pc");
  assert!(pc.contains(&format!("prefix={}", norm_path(&prefix))));
  assert!(!pc.contains(&stage_cli.display().to_string()));
}

#[test]
fn install_static_lib_bin_headers_and_pc() {
  let test_name = "install_static_lib_bin_headers_and_pc";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let Some(pkgconf) = find_pkgconf() else {
    println!("SKIP: {test_name} - missing required tools: pkgconf");
    return;
  };
  let tmp = TempDir::new("lib-install");
  let project = tmp.path().join("project");
  let manifest = package_manifest(
    "instlib",
    "[lib]\nkind = \"static\"\n\n[build]\nexclude = [\"include/excluded.hh\"]\n\n[dependencies]\nmanual = { pkgconf = false, cflags = [\"-DMANUAL=1\"], libs = [\"-lm\"] }\n",
  );
  write_file(&project.join("Jekt.toml"), &manifest);
  write_file(&project.join("include/pub.hh"), "#pragma once\nint lib_answer();\n");
  write_file(&project.join("include/excluded.hh"), "#error excluded header\n");
  write_file(
    &project.join("src/lib.cc"),
    "#include \"pub.hh\"\nint lib_answer() { return 7; }\n",
  );
  write_file(
    &project.join("src/bin/tool.cc"),
    "#include <iostream>\nint lib_answer();\nint main() { std::cout << \"tool-ok \" << lib_answer() << std::endl; return 0; }\n",
  );
  let prefix = tmp.path().join("prefix");
  let path_env = path_with_prefix(&prefix.join("bin"));

  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .env("PATH", &path_env)
    .output()
    .expect("run jekt install static library project");
  assert_success("jekt install static lib + bin", &output);

  let lib = prefix.join("lib/libinstlib.a");
  let bin = prefix.join("bin").join(exe_name("tool"));
  let header = prefix.join("include/pub.hh");
  assert!(lib.is_file());
  assert_mode(&lib, 0o644);
  assert!(bin.is_file());
  assert_mode(&bin, 0o755);
  assert!(header.is_file());
  assert_mode(&header, 0o644);
  assert!(!prefix.join("include/excluded.hh").exists());
  let pc_path = prefix.join("lib/pkgconfig/instlib.pc");
  assert!(pc_path.is_file());
  assert_mode(&pc_path, 0o644);
  let pc = fs::read_to_string(&pc_path).expect("read installed .pc");
  assert!(pc.contains(&format!("prefix={}", norm_path(&prefix))));
  assert!(pc.contains("libdir=${prefix}/lib"));
  assert!(pc.contains("includedir=${prefix}/include"));
  assert!(pc.contains("Cflags: -I${includedir}"));
  assert!(pc.contains("-DMANUAL=1"));
  assert!(pc.contains("Libs: -L${libdir} -linstlib"));
  assert!(pc.contains("-lm"));
  assert!(
    !pc.contains("Requires"),
    "manual pkgconf=false dep must not be in Requires:\n{pc}"
  );

  let run_output = Command::new(&bin).output().expect("run installed tool");
  assert_success("installed tool", &run_output);
  assert!(String::from_utf8_lossy(&run_output.stdout).contains("tool-ok 7"));

  let query = Command::new(&pkgconf)
    .args(["--cflags", "--libs", "instlib"])
    .env("PKG_CONFIG_PATH", norm_path(&prefix.join("lib/pkgconfig")))
    .output()
    .expect("query installed .pc with pkgconf");
  assert_success("pkgconf query installed .pc", &query);
  let query_out = String::from_utf8_lossy(&query.stdout);
  let inc = norm_path(&prefix.join("include"));
  let libdir = norm_path(&prefix.join("lib"));
  assert!(query_out.contains(&format!("-I{inc}")) || query_out.contains(&prefix.join("include").display().to_string()));
  assert!(query_out.contains("-DMANUAL=1"));
  assert!(query_out.contains(&format!("-L{libdir}")) || query_out.contains(&prefix.join("lib").display().to_string()));
  assert!(query_out.contains("-linstlib"));
}

#[test]
fn install_header_only_library() {
  let test_name = "install_header_only_library";
  if !require_tools(test_name, &["ninja"]) {
    return;
  }
  let tmp = TempDir::new("header-only");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("hdronly", "[lib]\nkind = \"header-only\"\nexport-pc = true\n"),
  );
  write_file(
    &project.join("include/hdronly.hh"),
    "#pragma once\ninline int header_answer() { return 42; }\n",
  );
  let prefix = tmp.path().join("prefix");
  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .output()
    .expect("run jekt install header-only project");
  assert_success("jekt install header-only", &output);

  let header = prefix.join("include/hdronly.hh");
  assert!(header.is_file());
  assert_mode(&header, 0o644);
  assert!(!prefix.join("lib/libhdronly.a").exists());
  assert!(!prefix.join("lib/libhdronly.so").exists());
  let pc_path = prefix.join("lib/pkgconfig/hdronly.pc");
  assert!(pc_path.is_file());
  assert_mode(&pc_path, 0o644);
  let pc = fs::read_to_string(&pc_path).expect("read header-only .pc");
  assert!(pc.contains(&format!("prefix={}", norm_path(&prefix))));
  assert!(pc.contains("Cflags: -I${includedir}"));
  assert!(pc.contains("Libs:"));
  assert!(!pc.contains("-L${libdir}"));
  assert!(!pc.contains("-lhdronly"));
}

#[test]
fn install_bin_filter_and_unknown_bin() {
  let test_name = "install_bin_filter_and_unknown_bin";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("bin-filter");
  let project = tmp.path().join("project");
  write_file(
    &project.join("Jekt.toml"),
    &package_manifest("selectbin", "[lib]\nkind = \"static\"\n"),
  );
  write_file(&project.join("include/priv.hh"), "#pragma once\nint priv_value();\n");
  write_file(
    &project.join("src/lib.cc"),
    "#include \"priv.hh\"\nint priv_value() { return 3; }\n",
  );
  write_file(
    &project.join("src/bin/tool.cc"),
    "#include <iostream>\nint priv_value();\nint main() { std::cout << priv_value() << std::endl; return 0; }\n",
  );
  let prefix = tmp.path().join("prefix");
  let path_env = path_with_prefix(&prefix.join("bin"));
  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .args(["--bin", "tool"])
    .env("PATH", &path_env)
    .output()
    .expect("run jekt install --bin");
  assert_success("jekt install --bin tool", &output);

  let bin = prefix.join("bin").join(exe_name("tool"));
  assert!(bin.is_file());
  assert_mode(&bin, 0o755);
  assert!(!prefix.join("lib/libselectbin.a").exists());
  assert!(!prefix.join("include/priv.hh").exists());
  assert!(!prefix.join("lib/pkgconfig/selectbin.pc").exists());

  let missing_prefix = tmp.path().join("missing-prefix");
  let output = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&missing_prefix)
    .args(["--bin", "does_not_exist"])
    .output()
    .expect("run jekt install with unknown --bin");
  assert!(!output.status.success(), "unknown --bin should fail");
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(
    combined.contains("Binary target 'does_not_exist' not found"),
    "expected unknown binary error, got:\n{combined}"
  );
}

#[test]
fn install_dry_run_plans_without_creating_files() {
  let tmp = TempDir::new("dry-run");
  let project = tmp.path().join("project");
  write_static_lib_bin_project(&project, "dryrunapp");
  let prefix = tmp.path().join("dry-prefix");
  let output = jekt(&project)
    .args(["install", "--dry-run", "--prefix"])
    .arg(&prefix)
    .output()
    .expect("run jekt install --dry-run");
  assert_success("jekt install --dry-run", &output);

  let stdout = String::from_utf8_lossy(&output.stdout);
  let dry_lines: Vec<&str> = stdout.lines().filter(|line| line.starts_with("[dry-run]")).collect();
  assert!(
    dry_lines.iter().any(|line| line.contains("install binary")),
    "stdout:\n{stdout}"
  );
  assert!(
    dry_lines.iter().any(|line| line.contains("install library")),
    "stdout:\n{stdout}"
  );
  assert!(
    dry_lines.iter().any(|line| line.contains("install header")),
    "stdout:\n{stdout}"
  );
  assert!(
    dry_lines.iter().any(|line| line.contains("write pkg-config file")),
    "stdout:\n{stdout}"
  );
  assert!(!project.join("target").exists(), "dry-run created target/");
  assert!(!prefix.exists(), "dry-run created destination prefix");
  assert!(!project.join("compile_commands.json").exists());
}

#[test]
fn install_profile_dev_uses_dev_target() {
  let test_name = "install_profile_dev_uses_dev_target";
  if !require_tools(test_name, &["g++", "ninja"]) {
    return;
  }
  let tmp = TempDir::new("profile-dev");
  let project = tmp.path().join("project");
  write_bin_project(&project, "devapp", "dev-ok");
  let prefix = tmp.path().join("prefix");
  let path_env = path_with_prefix(&prefix.join("bin"));
  let output = jekt(&project)
    .args(["install", "--profile", "dev", "--prefix"])
    .arg(&prefix)
    .env("PATH", &path_env)
    .output()
    .expect("run jekt install --profile dev");
  assert_success("jekt install --profile dev", &output);

  assert!(project.join("target/dev").join(exe_name("devapp")).is_file());
  assert!(!project.join("target/release").join(exe_name("devapp")).exists());
  let installed = prefix.join("bin").join(exe_name("devapp"));
  assert!(installed.is_file());
  assert_mode(&installed, 0o755);
  let run_output = Command::new(&installed).output().expect("run installed dev binary");
  assert_success("installed dev binary", &run_output);
  assert!(String::from_utf8_lossy(&run_output.stdout).contains("dev-ok"));
}
