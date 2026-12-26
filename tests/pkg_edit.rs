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
    let path = std::env::temp_dir().join(format!("jekt-pkg-edit-{tag}-{}-{id}-{nanos}", std::process::id()));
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

#[cfg(unix)]
fn write_fake_pkgconf(path: &Path) {
  use std::os::unix::fs::PermissionsExt;
  write_file(
    path,
    r#"#!/bin/sh
case "$1" in
  --modversion)
    case "$2" in
      epochpkg) echo "1:1.2.3" ;;
      datepkg) echo "20240501" ;;
      twopkg) echo "6.8" ;;
      suffixpkg) echo "3.0p1" ;;
      semverpkg) echo "11.0.2" ;;
      missingpkg) echo "Package missingpkg not found" >&2; exit 1 ;;
      *) echo "1.5.0" ;;
    esac
    ;;
  *) exit 0 ;;
esac
"#,
  );
  let mut permissions = fs::metadata(path).expect("fake metadata").permissions();
  permissions.set_mode(0o755);
  fs::set_permissions(path, permissions).expect("chmod fake pkgconf");
}

#[test]
fn pkg_add_tables_comments_special_keys_and_duplicates() {
  let tmp = TempDir::new("add-basic");
  let project = tmp.path().join("project");
  let manifest_path = project.join("Jekt.toml");
  write_file(
    &manifest_path,
    "[package]\nname = \"editapp\"\n\n# keep top comment\n[dependencies]\nfoo = \">= 1.0\"\n",
  );
  #[cfg(unix)]
  let fake = tmp.path().join("fake-pkgconf");
  #[cfg(unix)]
  write_fake_pkgconf(&fake);

  let output = jekt(&project).args(["pkg-add", "zlib", "--no-verify"]).output().expect("pkg-add zlib");
  assert_success("pkg-add zlib", &output);
  let output = jekt(&project).args(["pkg-add", "devpkg", "--dev", "--no-verify"]).output().expect("pkg-add devpkg");
  assert_success("pkg-add --dev", &output);
  let output = jekt(&project)
    .args(["pkg-add", "privpkg", "--private", "--no-verify"])
    .output()
    .expect("pkg-add privpkg");
  assert_success("pkg-add --private", &output);
  let output = jekt(&project)
    .args(["pkg-add", "optpkg", "--optional", "--no-verify"])
    .output()
    .expect("pkg-add optional");
  assert_success("pkg-add --optional", &output);
  let output = jekt(&project)
    .args(["pkg-add", "gtk+-3.0@>= 3.0", "--no-verify"])
    .output()
    .expect("pkg-add special key");
  assert_success("pkg-add special key", &output);
  let output = jekt(&project)
    .args(["pkg-add", "libfoo.2@>= 2.0", "--no-verify"])
    .output()
    .expect("pkg-add dotted key");
  assert_success("pkg-add dotted key", &output);

  let text = fs::read_to_string(&manifest_path).expect("read manifest");
  assert!(text.contains("# keep top comment"), "text:\n{text}");
  assert!(text.contains("zlib = \"\""), "text:\n{text}");
  assert!(text.contains("[dev-dependencies]"), "text:\n{text}");
  assert!(text.contains("[private-dependencies]"), "text:\n{text}");
  assert!(text.contains("optpkg = { optional = true }"), "text:\n{text}");
  assert!(text.contains("'gtk+-3.0' = \">= 3.0\""), "text:\n{text}");
  assert!(text.contains("'libfoo.2' = \">= 2.0\""), "text:\n{text}");
  assert!(!text.contains("[dependencies.gtk"), "text:\n{text}");

  let update = jekt(&project).args(["pkg-add", "foo@>= 2.0", "--no-verify"]).output().expect("update foo");
  assert_success("pkg-add update", &update);
  assert!(String::from_utf8_lossy(&update.stdout).contains("Updated foo"));
  let same = jekt(&project).args(["pkg-add", "foo@>= 2.0", "--no-verify"]).output().expect("idempotent foo");
  assert_success("pkg-add idempotent", &same);
  assert!(String::from_utf8_lossy(&same.stdout).contains("Already up to date"));
  let conflict = jekt(&project)
    .args(["pkg-add", "zlib", "--dev", "--no-verify"])
    .output()
    .expect("cross-table conflict");
  assert!(!conflict.status.success());
  assert!(output_text(&conflict).contains("[dependencies]"));
}

#[test]
#[cfg(unix)]
fn pkg_add_non_semver_and_explicit_requirements() {
  let tmp = TempDir::new("versions");
  let project = tmp.path().join("project");
  write_file(&project.join("Jekt.toml"), "[package]\nname = \"versions\"\n");
  write_file(&project.join("src/main.cc"), "int main() { return 0; }\n");
  let fake = tmp.path().join("fake-pkgconf");
  write_fake_pkgconf(&fake);

  for (name, expected) in [("semverpkg", ">= 11.0.2"), ("twopkg", ">= 6.8"), ("suffixpkg", ">= 3.0p1")] {
    let output = jekt(&project)
      .args(["pkg-add", name, "--pkgconf"])
      .arg(&fake)
      .output()
      .expect("pkg-add auto version");
    assert_success("pkg-add auto version", &output);
    let text = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
    assert!(text.contains(&format!("{name} = \"{expected}\"")), "text:\n{text}");
  }
  for name in ["epochpkg", "datepkg"] {
    let output = jekt(&project)
      .args(["pkg-add", name, "--pkgconf"])
      .arg(&fake)
      .output()
      .expect("pkg-add fallback version");
    assert_success("pkg-add fallback version", &output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("unconstrained"));
    let text = fs::read_to_string(project.join("Jekt.toml")).expect("read manifest");
    assert!(text.contains(&format!("{name} = \"\"")), "text:\n{text}");
  }
  let output = jekt(&project)
    .args(["pkg-add", "explicitpkg@>= 1.0", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("pkg-add explicit req");
  assert_success("pkg-add explicit req", &output);
  assert!(String::from_utf8_lossy(&output.stdout).contains("1.5.0"));
  assert!(
    fs::read_to_string(project.join("Jekt.toml"))
      .expect("read manifest")
      .contains("explicitpkg = \">= 1.0\"")
  );

  for bad in ["bad@", "@1.0", "explicitpkg@>= 1.0@2"] {
    let output = jekt(&project).args(["pkg-add", bad, "--no-verify"]).output().expect("invalid spec");
    assert!(!output.status.success(), "spec {bad} should fail");
  }
  let missing = jekt(&project)
    .args(["pkg-add", "missingpkg", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("missing package");
  assert!(!missing.status.success());
  let noverify = jekt(&project).args(["pkg-add", "missingpkg", "--no-verify"]).output().expect("missing no-verify");
  assert_success("pkg-add --no-verify", &noverify);
  if command_available("ninja") {
    let generate = jekt(&project).args(["generate", "--pkgconf"]).arg(&fake).output().expect("generate after pkg-add");
    assert_success("jekt generate after pkg-add", &generate);
  }
}

#[test]
fn pkg_add_workspace_path_and_rejections() {
  let test_name = "pkg_add_workspace_path_and_rejections";
  if !require_tools(test_name, &["g++", "ninja", "pkgconf", "ar"]) {
    return;
  }
  let tmp = TempDir::new("workspace");
  let lib = tmp.path().join("mylib");
  write_file(
    &lib.join("Jekt.toml"),
    "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\n\n[lib]\nkind = \"static\"\nexport-pc = true\n",
  );
  write_file(&lib.join("include/mylib.hh"), "int mylib_value();\n");
  write_file(
    &lib.join("src/lib.cc"),
    "#include \"mylib.hh\"\nint mylib_value() { return 7; }\n",
  );
  let consumer = tmp.path().join("consumer");
  write_file(
    &consumer.join("Jekt.toml"),
    "[package]\nname = \"consumer\"\nversion = \"0.1.0\"\n",
  );
  write_file(
    &consumer.join("src/main.cc"),
    "#include <mylib.hh>\nint main() { return mylib_value() == 7 ? 0 : 1; }\n",
  );

  let output = jekt(&consumer).args(["pkg-add", "--path", "../mylib"]).output().expect("pkg-add --path");
  assert_success("pkg-add --path", &output);
  let text = fs::read_to_string(consumer.join("Jekt.toml")).expect("read consumer");
  assert!(text.contains("[workspace-dependencies]"), "text:\n{text}");
  assert!(text.contains("mylib = { path = \"../mylib\" }"), "text:\n{text}");
  let build = jekt(&consumer).arg("build").output().expect("build consumer");
  assert_success("consumer jekt build", &build);

  let missing = tmp.path().join("missing-project");
  fs::create_dir_all(&missing).expect("missing project dir");
  let error = jekt(&consumer).args(["pkg-add", "--path"]).arg(&missing).output().expect("missing target manifest");
  assert!(!error.status.success());
  assert!(output_text(&error).contains("accepts .pc-exporting Jekt projects only"));

  let self_dep = jekt(&consumer).args(["pkg-add", "--path", "."]).output().expect("self dependency");
  assert!(!self_dep.status.success());
  assert!(output_text(&self_dep).contains("own workspace dependency"));

  let binary_only = tmp.path().join("binary-only");
  write_file(&binary_only.join("Jekt.toml"), "[package]\nname = \"binary_only\"\n");
  write_file(&binary_only.join("src/main.cc"), "int main() { return 0; }\n");
  let error = jekt(&consumer).args(["pkg-add", "--path", "../binary-only"]).output().expect("binary only");
  assert!(!error.status.success());
  assert!(output_text(&error).contains("no library target"));

  let no_pc = tmp.path().join("no-pc");
  write_file(
    &no_pc.join("Jekt.toml"),
    "[package]\nname = \"no_pc\"\n\n[lib]\nexport-pc = false\n",
  );
  write_file(&no_pc.join("src/lib.cc"), "int no_pc_fn() { return 1; }\n");
  let error = jekt(&consumer).args(["pkg-add", "--path", "../no-pc"]).output().expect("export-pc false");
  assert!(!error.status.success());
  assert!(output_text(&error).contains("does not export a .pc file"));

  let mismatch = jekt(&consumer)
    .args(["pkg-add", "wrongname", "--path", "../mylib"])
    .output()
    .expect("name mismatch");
  assert!(!mismatch.status.success());
  assert!(output_text(&mismatch).contains("does not match"));

  let with_ver = jekt(&consumer)
    .args(["pkg-add", "mylib@>= 1.0", "--path", "../mylib"])
    .output()
    .expect("path with version");
  assert!(!with_ver.status.success());
  assert!(output_text(&with_ver).contains("@<version>"));

  let dev_path = jekt(&consumer).args(["pkg-add", "--path", "../mylib", "--dev"]).output().expect("path with dev");
  assert!(!dev_path.status.success());
}

#[test]
fn pkg_add_qt_warnings_and_pkg_remove_qt_hint() {
  let tmp = TempDir::new("qt");
  let project = tmp.path().join("qtproject");
  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtproject\"\n\n[qt]\nenabled = true\nversion = \"6\"\nmodules = [\"Widgets\"]\n",
  );
  let output = jekt(&project).args(["pkg-add", "Qt6Widgets", "--no-verify"]).output().expect("add Qt duplicate");
  assert_success("pkg-add Qt6Widgets", &output);
  assert!(String::from_utf8_lossy(&output.stderr).contains("duplicates [qt].modules"));

  let plain = tmp.path().join("plain");
  write_file(&plain.join("Jekt.toml"), "[package]\nname = \"plain\"\n");
  let output = jekt(&plain).args(["pkg-add", "Qt5Core", "--no-verify"]).output().expect("add Qt module");
  assert_success("pkg-add Qt5Core", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("[qt]") && stderr.contains("moc/uic/rcc"), "stderr:\n{stderr}");
  assert!(fs::read_to_string(plain.join("Jekt.toml")).expect("read plain").contains("Qt5Core = \"\""));

  let remove = jekt(&plain).args(["pkg-remove", "Qt5Core"]).output().expect("remove qt dependency");
  assert_success("pkg-remove Qt5Core", &remove);

  write_file(
    &project.join("Jekt.toml"),
    "[package]\nname = \"qtproject\"\n\n[qt]\nenabled = true\nversion = \"6\"\nmodules = [\"Widgets\"]\n",
  );
  let error = jekt(&project)
    .args(["pkg-remove", "Qt6Widgets"])
    .output()
    .expect("remove Qt module configured in [qt]");
  assert!(!error.status.success());
  assert!(output_text(&error).contains("[qt].modules"));
}

#[test]
fn pkg_remove_sections_pruning_alias_and_atomic_errors() {
  let tmp = TempDir::new("remove");
  let project = tmp.path().join("project");
  let manifest_path = project.join("Jekt.toml");
  write_file(
    &manifest_path,
    "[package]\nname = \"removeapp\"\n\n[dependencies]\na = \">= 1\"\nb = \">= 1\"\n\n[dev-dependencies]\nc = \">= 1\"\n\n[private-dependencies]\nd = \">= 1\"\n\n[workspace-dependencies]\nw = { path = \"../w\" }\n",
  );
  let output = jekt(&project).args(["pkg-remove", "a", "b"]).output().expect("remove a b");
  assert_success("pkg-remove a b", &output);
  let text = fs::read_to_string(&manifest_path).expect("read manifest");
  assert!(!text.contains("[dependencies]"), "text:\n{text}");
  assert!(text.contains("[dev-dependencies]"), "text:\n{text}");
  let output = jekt(&project).args(["pkg-rm", "c", "--dev"]).output().expect("pkg-rm alias");
  assert_success("pkg-rm alias", &output);
  let text = fs::read_to_string(&manifest_path).expect("read manifest");
  assert!(!text.contains("[dev-dependencies]"), "text:\n{text}");
  let output = jekt(&project).args(["pkg-remove", "d", "--private"]).output().expect("remove private");
  assert_success("pkg-remove --private", &output);
  let output = jekt(&project).args(["pkg-remove", "w", "--workspace"]).output().expect("remove workspace");
  assert_success("pkg-remove --workspace", &output);
  let text = fs::read_to_string(&manifest_path).expect("read manifest");
  assert!(!text.contains("private-dependencies"), "text:\n{text}");
  assert!(!text.contains("workspace-dependencies"), "text:\n{text}");

  write_file(
    &manifest_path,
    "[package]\nname = \"removeapp\"\n\n[dependencies]\na = \">= 1\"\nb = \">= 1\"\n",
  );
  let before = fs::read_to_string(&manifest_path).expect("read before");
  let error = jekt(&project).args(["pkg-remove", "a", "missing"]).output().expect("atomic remove");
  assert!(!error.status.success());
  assert_eq!(fs::read_to_string(&manifest_path).expect("read after"), before);
  let missing_section = jekt(&project).args(["pkg-remove", "a", "--dev"]).output().expect("missing in section");
  assert!(!missing_section.status.success());
}

#[test]
fn pkg_edit_dry_run_leaves_manifest_unchanged() {
  let tmp = TempDir::new("dry-run");
  let project = tmp.path().join("project");
  let manifest_path = project.join("Jekt.toml");
  write_file(
    &manifest_path,
    "[package]\nname = \"dryedit\"\n\n[dependencies]\nfoo = \">= 1.0\"\n",
  );
  let before = fs::read(&manifest_path).expect("read before");

  let add = jekt(&project)
    .args(["pkg-add", "bar@>= 2.0", "--no-verify", "--dry-run"])
    .output()
    .expect("dry-run add");
  assert_success("pkg-add --dry-run", &add);
  assert!(String::from_utf8_lossy(&add.stdout).contains("[dry-run] add bar"));
  assert_eq!(fs::read(&manifest_path).expect("after dry add"), before);

  let update = jekt(&project)
    .args(["pkg-add", "foo@>= 2.0", "--no-verify", "--dry-run"])
    .output()
    .expect("dry-run update");
  assert_success("pkg-add update --dry-run", &update);
  assert!(String::from_utf8_lossy(&update.stdout).contains("[dry-run] update foo"));
  assert_eq!(fs::read(&manifest_path).expect("after dry update"), before);

  let remove = jekt(&project).args(["pkg-remove", "foo", "--dry-run"]).output().expect("dry-run remove");
  assert_success("pkg-remove --dry-run", &remove);
  assert!(String::from_utf8_lossy(&remove.stdout).contains("[dry-run] remove foo"));
  assert_eq!(fs::read(&manifest_path).expect("after dry remove"), before);
}
