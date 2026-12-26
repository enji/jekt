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
    let path = std::env::temp_dir().join(format!("jekt-pkg-{tag}-{}-{id}-{nanos}", std::process::id()));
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
fn write_executable(path: &Path, contents: &str) {
  use std::os::unix::fs::PermissionsExt;
  write_file(path, contents);
  let mut permissions = fs::metadata(path).expect("metadata").permissions();
  permissions.set_mode(0o755);
  fs::set_permissions(path, permissions).expect("set executable permissions");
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

#[cfg(unix)]
fn write_fake_pkgconf(path: &Path) {
  write_executable(
    path,
    r#"#!/bin/sh
if [ -n "$EXPECTED_PKG_CONFIG_PATH" ] && [ "$PKG_CONFIG_PATH" != "$EXPECTED_PKG_CONFIG_PATH" ]; then
  echo "unexpected PKG_CONFIG_PATH: $PKG_CONFIG_PATH" >&2
  exit 1
fi
cmd="$1"
shift
case "$cmd" in
  --list-all) printf 'zlib Zlib compression\n\nfoo Foo package\nfoo Foo duplicate\nalpha Alpha description\n' ;;
  --modversion) if [ "$1" = "missing" ]; then echo "Package missing not found" >&2; exit 1; fi; echo "1.2.3" ;;
  --cflags) echo "-I/fake/include" ;;
  --libs) if [ "$1" = "--static" ]; then echo "-lfoo -lz"; else echo "-lfoo"; fi ;;
  --print-requires) printf 'zlib >= 1.2\nbar = 2\n' ;;
  --print-requires-private) printf 'private >= 1.0\n' ;;
  --path) echo "/fake/pkg.pc" ;;
  *) echo "unexpected arguments: $cmd $*" >&2; exit 1 ;;
esac
"#,
  );
}

fn assert_no_build_writes(cwd: &Path) {
  assert!(!cwd.join("target").exists(), "pkg query command created target/");
  assert!(
    !cwd.join("compile_commands.json").exists(),
    "pkg query command created compile_commands.json"
  );
}

#[test]
#[cfg(unix)]
fn fake_pkgconf_pkg_list_and_with_path_order() {
  let tmp = TempDir::new("fake-list");
  let fake = tmp.path().join("fake-pkgconf");
  write_fake_pkgconf(&fake);
  let dir_a = tmp.path().join("dir-a");
  let dir_b = tmp.path().join("dir-b");
  let ambient = tmp.path().join("ambient");
  fs::create_dir_all(&dir_a).expect("dir a");
  fs::create_dir_all(&dir_b).expect("dir b");
  fs::create_dir_all(&ambient).expect("ambient");
  let expected = std::env::join_paths([&dir_a, &dir_b, &ambient]).expect("join expected paths");

  let output = jekt(tmp.path())
    .args(["pkg-list", "--pkgconf"])
    .arg(&fake)
    .args(["--with-path"])
    .arg(&dir_a)
    .args(["--with-path"])
    .arg(&dir_b)
    .env("PKG_CONFIG_PATH", &ambient)
    .env("EXPECTED_PKG_CONFIG_PATH", expected)
    .output()
    .expect("run jekt pkg-list");
  assert_success("jekt pkg-list", &output);
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("alpha  Alpha description"), "stdout:\n{stdout}");
  assert!(stdout.contains("foo    Foo package"), "stdout:\n{stdout}");
  assert!(stdout.contains("zlib   Zlib compression"), "stdout:\n{stdout}");
  assert!(!stdout.contains("Foo duplicate"), "stdout:\n{stdout}");
  assert_no_build_writes(tmp.path());

  let output = jekt(tmp.path())
    .args(["pkg-list", "--pkgconf"])
    .arg(&fake)
    .arg("--names-only")
    .output()
    .expect("run jekt pkg-list --names-only");
  assert_success("jekt pkg-list --names-only", &output);
  assert_eq!(String::from_utf8_lossy(&output.stdout), "alpha\nfoo\nzlib\n");
  assert_no_build_writes(tmp.path());
}

#[test]
#[cfg(unix)]
fn fake_pkgconf_pkg_search_behavior() {
  let tmp = TempDir::new("fake-search");
  let fake = tmp.path().join("fake-pkgconf");
  write_fake_pkgconf(&fake);

  let output = jekt(tmp.path())
    .args(["pkg-search", "COMPRESS", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-search by description");
  assert_success("jekt pkg-search description", &output);
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("zlib"), "stdout:\n{stdout}");
  assert!(!stdout.contains("alpha"), "stdout:\n{stdout}");

  let output = jekt(tmp.path())
    .args(["pkg-search", "ALPHA", "--pkgconf"])
    .arg(&fake)
    .arg("--names-only")
    .output()
    .expect("run jekt pkg-search by name");
  assert_success("jekt pkg-search name", &output);
  assert_eq!(String::from_utf8_lossy(&output.stdout), "alpha\n");

  let output = jekt(tmp.path())
    .args(["pkg-search", "nomatch", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-search no matches");
  assert_success("jekt pkg-search no matches", &output);
  assert!(output.stdout.is_empty());
  assert!(String::from_utf8_lossy(&output.stderr).contains("No packages matching 'nomatch'"));

  let output = jekt(tmp.path())
    .args(["pkg-search", "   ", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-search empty query");
  assert!(!output.status.success());
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(combined.to_lowercase().contains("empty"), "output:\n{combined}");
  assert_no_build_writes(tmp.path());
}

#[test]
#[cfg(unix)]
fn fake_pkgconf_pkg_info_and_missing() {
  let tmp = TempDir::new("fake-info");
  let fake = tmp.path().join("fake-pkgconf");
  write_fake_pkgconf(&fake);

  let output = jekt(tmp.path())
    .args(["pkg-info", "foo", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-info");
  assert_success("jekt pkg-info", &output);
  let stdout = String::from_utf8_lossy(&output.stdout);
  assert!(stdout.contains("Name: foo"), "stdout:\n{stdout}");
  assert!(stdout.contains("Version: 1.2.3"), "stdout:\n{stdout}");
  assert!(stdout.contains("Description: Foo package"), "stdout:\n{stdout}");
  assert!(stdout.contains("Path: /fake/pkg.pc"), "stdout:\n{stdout}");
  assert!(stdout.contains("Cflags: -I/fake/include"), "stdout:\n{stdout}");
  assert!(stdout.contains("Libs: -lfoo"), "stdout:\n{stdout}");
  assert!(stdout.contains("Requires: zlib >= 1.2, bar = 2"), "stdout:\n{stdout}");
  assert!(stdout.contains("Requires.private: private >= 1.0"), "stdout:\n{stdout}");

  let output = jekt(tmp.path())
    .args(["pkg-info", "foo", "--pkgconf"])
    .arg(&fake)
    .arg("--static")
    .output()
    .expect("run jekt pkg-info --static");
  assert_success("jekt pkg-info --static", &output);
  assert!(String::from_utf8_lossy(&output.stdout).contains("Libs: -lfoo -lz"));

  let output = jekt(tmp.path())
    .args(["pkg-info", "missing", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-info missing");
  assert!(!output.status.success());
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(combined.contains("missing"), "output:\n{combined}");
  assert_no_build_writes(tmp.path());
}

#[test]
#[cfg(unix)]
fn fake_pkgconf_manifest_lookup_and_explicit_override() {
  let tmp = TempDir::new("fake-override");
  let fake = tmp.path().join("fake-pkgconf");
  let other = tmp.path().join("other-pkgconf");
  write_fake_pkgconf(&fake);
  write_executable(&other, "#!/bin/sh\necho other-binary >&2\nexit 1\n");

  write_file(
    &tmp.path().join("Jekt.toml"),
    &format!(
      "[package]\nname = \"queryapp\"\n\n[toolchain]\npkgconf = \"{}\"\n",
      fake.display()
    ),
  );
  let output = jekt(tmp.path())
    .args(["pkg-list", "--names-only"])
    .output()
    .expect("run jekt pkg-list via manifest pkgconf");
  assert_success("jekt pkg-list via Jekt.toml", &output);
  assert_eq!(String::from_utf8_lossy(&output.stdout), "alpha\nfoo\nzlib\n");

  write_file(
    &tmp.path().join("Jekt.toml"),
    &format!(
      "[package]\nname = \"queryapp\"\n\n[toolchain]\npkgconf = \"{}\"\n",
      other.display()
    ),
  );
  let output = jekt(tmp.path())
    .args(["pkg-list", "--names-only", "--pkgconf"])
    .arg(&fake)
    .output()
    .expect("run jekt pkg-list with explicit override");
  assert_success("jekt pkg-list explicit --pkgconf override", &output);
  assert_eq!(String::from_utf8_lossy(&output.stdout), "alpha\nfoo\nzlib\n");
  assert_no_build_writes(tmp.path());
}

#[test]
fn real_pkgconf_smoke_with_temp_pc_files() {
  if !command_available("pkgconf") {
    println!("SKIP: real_pkgconf_smoke_with_temp_pc_files - missing required tool: pkgconf");
    return;
  }
  let tmp = TempDir::new("real-smoke");
  let pc_dir = tmp.path().join("pc");
  write_file(
    &pc_dir.join("jekt_alpha_probe.pc"),
    "prefix=/opt/jekt-probe\nexec_prefix=${prefix}\nlibdir=${exec_prefix}/lib\nincludedir=${prefix}/include\n\nName: jekt_alpha_probe\nDescription: Jekt Alpha Probe\nVersion: 1.0\nCflags: -I${includedir}\nLibs: -L${libdir} -ljekt_alpha_probe\n",
  );
  write_file(
    &pc_dir.join("jekt_beta_probe.pc"),
    "prefix=/opt/jekt-probe\nexec_prefix=${prefix}\nlibdir=${exec_prefix}/lib\nincludedir=${prefix}/include\n\nName: jekt_beta_probe\nDescription: Jekt Beta Probe\nVersion: 2.0\nRequires: jekt_alpha_probe >= 1.0\nRequires.private: jekt_alpha_probe\nCflags: -I${includedir}/beta\nLibs: -L${libdir} -ljekt_beta_probe\nLibs.private: -lm\n",
  );

  let output = jekt(tmp.path())
    .args(["pkg-list", "--with-path"])
    .arg(&pc_dir)
    .env("PKG_CONFIG_PATH", "")
    .output()
    .expect("run jekt pkg-list with real pkgconf");
  assert_success("real pkgconf pkg-list", &output);
  let list_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(list_stdout.contains("jekt_alpha_probe"), "stdout:\n{list_stdout}");
  assert!(list_stdout.contains("Jekt Alpha Probe"), "stdout:\n{list_stdout}");
  assert!(list_stdout.contains("jekt_beta_probe"), "stdout:\n{list_stdout}");

  let output = jekt(tmp.path())
    .args(["pkg-search", "Jekt Beta Probe", "--with-path"])
    .arg(&pc_dir)
    .env("PKG_CONFIG_PATH", "")
    .output()
    .expect("run jekt pkg-search with real pkgconf");
  assert_success("real pkgconf pkg-search", &output);
  let search_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(search_stdout.contains("jekt_beta_probe"), "stdout:\n{search_stdout}");
  assert!(search_stdout.contains("Jekt Beta Probe"), "stdout:\n{search_stdout}");

  let output = jekt(tmp.path())
    .args(["pkg-info", "jekt_beta_probe", "--with-path"])
    .arg(&pc_dir)
    .env("PKG_CONFIG_PATH", "")
    .output()
    .expect("run jekt pkg-info with real pkgconf");
  assert_success("real pkgconf pkg-info", &output);
  let info_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(info_stdout.contains("Name: jekt_beta_probe"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Version: 2.0"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Description: "), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Jekt Beta Probe"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Path: "), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("jekt_beta_probe.pc"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Cflags: -I"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("Libs: -L"), "stdout:\n{info_stdout}");
  assert!(info_stdout.contains("-ljekt_beta_probe"), "stdout:\n{info_stdout}");
  assert!(
    info_stdout.contains("Requires: jekt_alpha_probe >= 1.0"),
    "stdout:\n{info_stdout}"
  );
  assert!(
    info_stdout.contains("Requires.private: jekt_alpha_probe"),
    "stdout:\n{info_stdout}"
  );

  let output = jekt(tmp.path())
    .args(["pkg-info", "jekt_beta_probe", "--with-path"])
    .arg(&pc_dir)
    .arg("--static")
    .env("PKG_CONFIG_PATH", "")
    .output()
    .expect("run jekt pkg-info --static with real pkgconf");
  assert_success("real pkgconf pkg-info --static", &output);
  let static_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(static_stdout.contains("-lm"), "stdout:\n{static_stdout}");
  assert_no_build_writes(tmp.path());
}
