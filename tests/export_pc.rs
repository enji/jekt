use std::fs;
use std::path::{Path, PathBuf};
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
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-exportpc-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn output_text(output: &Output) -> String {
  format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  )
}

fn write_consumer(root: &Path, lib_name: &str) {
  write_file(
    &root.join("Jekt.toml"),
    "[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n",
  );
  write_file(
    &root.join("src/main.cc"),
    &format!("int {lib_name}_value();\nint main() {{ return {lib_name}_value(); }}\n"),
  );
}

#[test]
fn lib_without_table_exports_pc_for_workspace_install_and_uninstall() {
  let test_name = "lib_without_table_exports_pc_for_workspace_install_and_uninstall";
  if !require_tools(test_name, &["g++", "ninja", "ar", "pkgconf"]) {
    return;
  }
  let tmp = TempDir::new("workspace");
  let lib = tmp.path().join("nolibcfg");
  write_file(
    &lib.join("Jekt.toml"),
    "[package]\nname = \"nolibcfg\"\nversion = \"0.1.0\"\n",
  );
  write_file(&lib.join("src/lib.cc"), "int nolibcfg_value() { return 0; }\n");
  let generated = jekt(&lib).arg("generate").output().expect("generate lib");
  assert_success("jekt generate [lib]-less", &generated);
  let pc = lib.join("target/dev/pkgconfig/nolibcfg.pc");
  assert!(pc.is_file(), "expected generated .pc at {}", pc.display());
  let pc_text = fs::read_to_string(&pc).expect("read generated .pc");
  assert!(pc_text.contains("-lnolibcfg"), "pc:\n{pc_text}");

  let consumer = tmp.path().join("consumer");
  write_consumer(&consumer, "nolibcfg");
  let add = jekt(&consumer).args(["pkg-add", "--path", "../nolibcfg"]).output().expect("pkg-add --path");
  assert_success("pkg-add --path [lib]-less", &add);
  let build = jekt(&consumer).arg("build").output().expect("build consumer");
  assert_success("consumer build", &build);

  let prefix = tmp.path().join("prefix");
  let install = jekt(&lib).args(["install", "--prefix"]).arg(&prefix).output().expect("install [lib]-less");
  assert_success("install [lib]-less", &install);
  let installed_pc = prefix.join("lib/pkgconfig/nolibcfg.pc");
  assert!(installed_pc.is_file());
  assert!(prefix.join("lib/libnolibcfg.a").is_file());

  let uninstall = jekt(&lib).args(["uninstall", "--prefix"]).arg(&prefix).output().expect("uninstall [lib]-less");
  assert_success("uninstall [lib]-less", &uninstall);
  assert!(!installed_pc.exists());
  assert!(!prefix.join("lib/libnolibcfg.a").exists());
}

#[test]
fn hybrid_without_table_generates_pc_and_bin_filter_installs_only_binary() {
  let test_name = "hybrid_without_table_generates_pc_and_bin_filter_installs_only_binary";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("hybrid");
  let project = tmp.path().join("hybrid");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"hybrid\"\nversion = \"0.1.0\"\n",
  );
  write_file(&project.join("src/lib.cc"), "int hybrid_value() { return 7; }\n");
  write_file(
    &project.join("src/main.cc"),
    "int hybrid_value();\nint main() { return hybrid_value() == 7 ? 0 : 1; }\n",
  );
  let generated = jekt(&project).arg("generate").output().expect("generate hybrid");
  assert_success("jekt generate hybrid", &generated);
  let pc = project.join("target/dev/pkgconfig/hybrid.pc");
  assert!(pc.is_file(), "expected generated .pc at {}", pc.display());

  let prefix = tmp.path().join("prefix");
  let install = jekt(&project)
    .args(["install", "--prefix"])
    .arg(&prefix)
    .args(["--bin", "hybrid"])
    .output()
    .expect("install hybrid --bin");
  assert_success("install hybrid --bin", &install);
  assert!(prefix.join("bin").join(exe_name("hybrid")).is_file());
  assert!(!prefix.join("lib/pkgconfig/hybrid.pc").exists());
  assert!(!prefix.join("lib/libhybrid.a").exists());
}

#[test]
fn explicit_lib_export_pc_false_blocks_generation_install_and_workspace_path() {
  let test_name = "explicit_lib_export_pc_false_blocks_generation_install_and_workspace_path";
  if !require_tools(test_name, &["g++", "ninja", "ar"]) {
    return;
  }
  let tmp = TempDir::new("disabled");
  let lib = tmp.path().join("nopc");
  write_file(
    &lib.join("Jekt.toml"),
    "[package]\nname = \"nopc\"\nversion = \"0.1.0\"\n\n[lib]\nexport-pc = false\n",
  );
  write_file(&lib.join("src/lib.cc"), "int nopc_value() { return 1; }\n");
  let generated = jekt(&lib).arg("generate").output().expect("generate nopc");
  assert_success("jekt generate export-pc false", &generated);
  assert!(!lib.join("target/dev/pkgconfig/nopc.pc").exists());

  let prefix = tmp.path().join("prefix");
  let install = jekt(&lib).args(["install", "--prefix"]).arg(&prefix).output().expect("install nopc");
  assert_success("install export-pc false", &install);
  assert!(prefix.join("lib/libnopc.a").is_file());
  assert!(!prefix.join("lib/pkgconfig/nopc.pc").exists());

  let consumer = tmp.path().join("consumer");
  write_consumer(&consumer, "nopc");
  let add = jekt(&consumer).args(["pkg-add", "--path", "../nopc"]).output().expect("pkg-add export-pc false");
  assert!(!add.status.success());
  assert!(output_text(&add).contains("does not export a .pc file"));
}

#[test]
fn binary_only_project_has_no_pc_and_is_rejected_by_workspace_path() {
  let test_name = "binary_only_project_has_no_pc_and_is_rejected_by_workspace_path";
  if !require_tools(test_name, &["ninja"]) {
    return;
  }
  let tmp = TempDir::new("binary");
  let project = tmp.path().join("binonly");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"binonly\"\nversion = \"0.1.0\"\n",
  );
  write_file(&project.join("src/main.cc"), "int main() { return 0; }\n");
  let generated = jekt(&project).arg("generate").output().expect("generate binonly");
  assert_success("jekt generate binary-only", &generated);
  let pkgconfig_dir = project.join("target/dev/pkgconfig");
  assert!(
    !pkgconfig_dir.exists() || fs::read_dir(&pkgconfig_dir).expect("read pkgconfig dir").next().is_none(),
    "binary-only project must not generate .pc files"
  );

  let consumer = tmp.path().join("consumer");
  write_consumer(&consumer, "binonly");
  let add = jekt(&consumer).args(["pkg-add", "--path", "../binonly"]).output().expect("pkg-add binary-only");
  assert!(!add.status.success());
  assert!(output_text(&add).contains("no library target"));
}
