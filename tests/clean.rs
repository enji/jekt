use std::fs;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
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
    let path = std::env::temp_dir().join(format!("jekt-clean-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn make_project(root: &Path) {
  write_file(
    &root.join("Jekt.toml"),
    "[package]\nname = \"cleanapp\"\nversion = \"0.1.0\"\n",
  );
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

fn path_exists(path: &Path) -> bool {
  fs::symlink_metadata(path).is_ok()
}

#[test]
#[cfg(unix)]
fn clean_full_removes_target_and_compile_commands_symlink() {
  let tmp = TempDir::new("full");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  write_file(&project.join("target/release/build.ninja"), "release\n");
  symlink(
    Path::new("target/dev/compile_commands.json"),
    project.join("compile_commands.json"),
  )
  .expect("create compile_commands symlink");

  let output = jekt(&project).arg("clean").output().expect("run jekt clean");
  assert_success("jekt clean", &output);
  assert!(!path_exists(&project.join("target")));
  assert!(!path_exists(&project.join("compile_commands.json")));
}

#[test]
#[cfg(unix)]
fn clean_profile_dev_removes_only_dev_and_matching_symlink() {
  let tmp = TempDir::new("profile-dev");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  write_file(&project.join("target/release/build.ninja"), "release\n");
  symlink(
    Path::new("target/dev/compile_commands.json"),
    project.join("compile_commands.json"),
  )
  .expect("create dev compile_commands symlink");

  let output = jekt(&project).args(["clean", "--profile", "dev"]).output().expect("run jekt clean --profile dev");
  assert_success("jekt clean --profile dev", &output);
  assert!(!path_exists(&project.join("target/dev")));
  assert!(project.join("target/release/build.ninja").is_file());
  assert!(!path_exists(&project.join("compile_commands.json")));

  let other = tmp.path().join("other");
  make_project(&other);
  write_file(&other.join("target/dev/build.ninja"), "dev\n");
  write_file(&other.join("target/release/compile_commands.json"), "release\n");
  symlink(
    Path::new("target/release/compile_commands.json"),
    other.join("compile_commands.json"),
  )
  .expect("create release compile_commands symlink");
  let output = jekt(&other).args(["clean", "--profile", "dev"]).output().expect("run jekt clean --profile dev");
  assert_success("jekt clean --profile dev with foreign symlink", &output);
  assert!(!path_exists(&other.join("target/dev")));
  assert!(path_exists(&other.join("compile_commands.json")));
}

#[test]
fn clean_release_removes_only_release() {
  let tmp = TempDir::new("profile-release");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  write_file(&project.join("target/release/build.ninja"), "release\n");

  let output = jekt(&project).args(["clean", "--release"]).output().expect("run jekt clean --release");
  assert_success("jekt clean --release", &output);
  assert!(!path_exists(&project.join("target/release")));
  assert!(project.join("target/dev/build.ninja").is_file());
}

#[test]
fn clean_preserves_regular_compile_commands_file() {
  let tmp = TempDir::new("regular-file");
  let project = tmp.path();
  make_project(project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  let regular = project.join("compile_commands.json");
  write_file(&regular, "keep-me\n");

  let output = jekt(project).arg("clean").output().expect("run jekt clean");
  assert_success("jekt clean with regular compile_commands.json", &output);
  assert!(!path_exists(&project.join("target")));
  assert_eq!(fs::read_to_string(&regular).expect("read regular file"), "keep-me\n");
}

#[test]
#[cfg(windows)]
fn clean_windows_removes_matching_compile_commands_copy() {
  let tmp = TempDir::new("windows-copy");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  write_file(&project.join("target/dev/compile_commands.json"), "[]\n");
  write_file(&project.join("compile_commands.json"), "[]\n");

  let output = jekt(&project).arg("clean").output().expect("run jekt clean");
  assert_success("jekt clean (windows copy)", &output);
  assert!(!path_exists(&project.join("target")));
  assert!(!path_exists(&project.join("compile_commands.json")));
}

#[test]
#[cfg(windows)]
fn clean_windows_preserves_edited_compile_commands_copy() {
  let tmp = TempDir::new("windows-edited");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  write_file(&project.join("target/dev/compile_commands.json"), "[]\n");
  write_file(&project.join("compile_commands.json"), "edited\n");

  let output = jekt(&project).arg("clean").output().expect("run jekt clean");
  assert_success("jekt clean (windows edited copy)", &output);
  assert!(!path_exists(&project.join("target")));
  assert_eq!(
    fs::read_to_string(project.join("compile_commands.json")).expect("read root"),
    "edited\n"
  );
}

#[test]
#[cfg(unix)]
fn clean_dry_run_does_not_delete_files() {
  let tmp = TempDir::new("dry-run");
  let project = tmp.path().join("project");
  make_project(&project);
  write_file(&project.join("target/dev/build.ninja"), "dev\n");
  symlink(
    Path::new("target/dev/compile_commands.json"),
    project.join("compile_commands.json"),
  )
  .expect("create compile_commands symlink");

  let output = jekt(&project).args(["clean", "--dry-run"]).output().expect("run jekt clean --dry-run");
  assert_success("jekt clean --dry-run", &output);
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("[dry-run] remove"), "stdout:\n{stdout}");
  assert!(project.join("target/dev/build.ninja").is_file());
  assert!(path_exists(&project.join("compile_commands.json")));
}

#[test]
fn clean_outside_project_fails_without_deleting_target() {
  let tmp = TempDir::new("outside");
  let unrelated = tmp.path().join("target/dev/file.txt");
  write_file(&unrelated, "keep\n");
  let output = jekt(tmp.path()).arg("clean").output().expect("run jekt clean outside project");
  assert!(!output.status.success(), "expected failure outside a Jekt project");
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(combined.contains("Jekt.toml"), "unexpected output:\n{combined}");
  assert!(unrelated.is_file());
}

#[test]
fn clean_is_idempotent_when_target_absent() {
  let tmp = TempDir::new("idempotent");
  let project = tmp.path().join("project");
  make_project(&project);
  for _ in 0..2 {
    let output = jekt(&project).arg("clean").output().expect("run jekt clean");
    assert_success("jekt clean when target absent", &output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Nothing to clean"));
  }
}

#[test]
fn clean_rejects_invalid_profile_name() {
  let tmp = TempDir::new("invalid-profile");
  let project = tmp.path().join("project");
  make_project(&project);
  let keep = project.join("target/dev/build.ninja");
  write_file(&keep, "dev\n");
  let output = jekt(&project)
    .args(["clean", "--profile", "../foo"])
    .output()
    .expect("run jekt clean with invalid profile");
  assert!(!output.status.success(), "invalid profile should fail");
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(combined.contains("Invalid profile name"), "unexpected output:\n{combined}");
  assert!(keep.is_file());
}
