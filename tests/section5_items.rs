use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

mod common;
#[cfg(not(windows))]
use common::exe_name;

static NEXT_TEMP_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
  path: PathBuf,
}

impl TempDir {
  fn new(tag: &str) -> Self {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock before epoch").as_nanos();
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("jekt-it-{tag}-{}-{id}-{nanos}", std::process::id()));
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

fn find_pkgconf() -> Option<String> {
  ["pkgconf", "pkg-config"].into_iter().find(|tool| command_available(tool)).map(str::to_string)
}

fn skip(test: &str, reason: &str) {
  println!("SKIP {test}: {reason}");
}

#[cfg(windows)]
fn clang_supports_gnu_toolchain() -> bool {
  Command::new("clang++")
    .arg("-dumpmachine")
    .output()
    .ok()
    .filter(|output| output.status.success())
    .map(|output| String::from_utf8_lossy(&output.stdout).to_ascii_lowercase().contains("gnu"))
    .unwrap_or(false)
}

#[cfg(not(windows))]
fn clang_supports_gnu_toolchain() -> bool {
  true
}

fn jekt(cwd: &Path) -> Command {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_jekt"));
  cmd.current_dir(cwd);
  let isolated_xdg = std::env::temp_dir().join(format!("jekt-it-no-xdg-{}", std::process::id()));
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

fn package_manifest(name: &str, extra: &str) -> String {
  format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nstd = \"c++23\"\nc-std = \"c17\"\n\n{extra}")
}

fn write_cpp_main(project_dir: &Path) {
  write_file(&project_dir.join("src/main.cc"), "int main() { return 0; }\n");
}

#[test]
fn gcc_lto_flags_and_ar_selection() {
  let test_name = "gcc_lto_flags_and_ar_selection";
  let missing: Vec<&str> = ["gcc", "g++", "gcc-ar", "ninja"].into_iter().filter(|tool| !command_available(tool)).collect();
  if !missing.is_empty() {
    skip(test_name, &format!("missing required tools: {}", missing.join(", ")));
    return;
  }

  let tmp = TempDir::new("lto");
  let project_dir = tmp.path().join("app");
  let manifest = package_manifest("lto_app", "[profile.release]\nlto = true\n");
  write_file(&project_dir.join("Jekt.toml"), &manifest);
  write_cpp_main(&project_dir);

  let output = jekt(&project_dir).args(["generate", "--release", "--force"]).output().expect("run jekt generate");
  assert_success("jekt generate --release (lto = true)", &output);
  let ninja_path = project_dir.join("target/release/build.ninja");
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja for lto = true");
  assert!(
    ninja.lines().any(|line| line == "ar = gcc-ar"),
    "expected gcc-ar in build.ninja:\n{ninja}"
  );
  assert!(ninja.contains("-flto"), "expected -flto in build.ninja:\n{ninja}");
  assert!(
    !ninja.contains("-flto=thin"),
    "unexpected -flto=thin in GCC build.ninja:\n{ninja}"
  );

  let thin_manifest = package_manifest("lto_app", "[profile.release]\nlto = \"thin\"\n");
  write_file(&project_dir.join("Jekt.toml"), &thin_manifest);
  let output = jekt(&project_dir).args(["generate", "--release", "--force"]).output().expect("run jekt generate");
  assert_success("jekt generate --release (lto = thin)", &output);
  let stderr = String::from_utf8_lossy(&output.stderr);
  let warning = "warning: lto = \"thin\" is not supported by GCC; falling back to -flto";
  assert_eq!(
    stderr.lines().filter(|line| *line == warning).count(),
    1,
    "expected exactly one thin LTO fallback warning on stderr, got:\n{stderr}"
  );
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja for lto = thin");
  assert!(ninja.contains("-flto"), "expected -flto fallback in build.ninja:\n{ninja}");
  assert!(
    !ninja.contains("-flto=thin"),
    "unexpected -flto=thin in GCC fallback build.ninja:\n{ninja}"
  );
}

#[test]
fn rpath_escaping_and_binary_runpath() {
  let test_name = "rpath_escaping_and_binary_runpath";
  if !command_available("ninja") {
    skip(test_name, "missing required tool: ninja");
    return;
  }

  let tmp = TempDir::new("rpath");
  let project_dir = tmp.path().join("app");
  let manifest = package_manifest("rpath_app", "[profile.release]\nopt-level = 3\nrpath = true\n");
  write_file(&project_dir.join("Jekt.toml"), &manifest);
  write_cpp_main(&project_dir);

  let output = jekt(&project_dir).args(["generate", "--release", "--force"]).output().expect("run jekt generate");
  assert_success("jekt generate --release (rpath)", &output);
  let ninja_path = project_dir.join("target/release/build.ninja");
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja for rpath");
  #[cfg(not(windows))]
  assert!(
    ninja.contains("'-Wl,-rpath,$$ORIGIN'"),
    "expected escaped rpath flag in build.ninja:\n{ninja}"
  );
  #[cfg(windows)]
  assert!(
    !ninja.contains("-Wl,-rpath"),
    "rpath must not be emitted on Windows:\n{ninja}"
  );

  #[cfg(not(windows))]
  {
    let missing_build_tools: Vec<&str> = ["g++", "readelf"].into_iter().filter(|tool| !command_available(tool)).collect();
    if !missing_build_tools.is_empty() {
      skip(
        test_name,
        &format!(
          "binary rpath check skipped; missing required tools: {}",
          missing_build_tools.join(", ")
        ),
      );
      return;
    }

    let output = jekt(&project_dir).args(["build", "--release"]).output().expect("run jekt build");
    assert_success("jekt build --release (rpath)", &output);
    let binary = project_dir.join("target/release").join(exe_name("rpath_app"));
    let output = Command::new("readelf").arg("-d").arg(&binary).output().expect("run readelf");
    assert_success("readelf -d", &output);
    let readelf_out = String::from_utf8_lossy(&output.stdout);
    let has_origin = readelf_out
      .lines()
      .filter(|line| line.contains("(RPATH)") || line.contains("(RUNPATH)"))
      .any(|line| line.contains("$ORIGIN"));
    assert!(
      has_origin,
      "expected $ORIGIN in RPATH/RUNPATH, readelf output:\n{readelf_out}"
    );
  }
  #[cfg(windows)]
  let _ = test_name;
}

#[test]
fn regenerate_ninja_forwards_quoted_flags() {
  let test_name = "regenerate_ninja_forwards_quoted_flags";
  if !command_available("ninja") {
    skip(test_name, "missing required tool: ninja");
    return;
  }

  let tmp = TempDir::new("regen");
  let project_dir = tmp.path().join("app");
  let manifest = package_manifest("regen_app", "");
  write_file(&project_dir.join("Jekt.toml"), &manifest);
  write_cpp_main(&project_dir);

  let output = jekt(&project_dir)
    .args([
      "generate",
      "--features",
      "foo,bar",
      "--no-default-features",
      "--cc",
      "cc path",
      "--cxx",
      "cxx'tool",
      "--pkgconf",
      "pkg$conf path",
      "--force",
    ])
    .output()
    .expect("run jekt generate with forwarded flags");
  assert_success("jekt generate with forwarded flags", &output);

  let ninja_path = project_dir.join("target/dev/build.ninja");
  let ninja_arg = PathBuf::from(common::norm_path(&ninja_path));
  #[cfg(windows)]
  let expected_command = "  command = $self_exe generate --profile \"dev\" --force --pkgconf \"pkg$$conf path\" --features \"foo,bar\" --no-default-features --cc \"cc path\" --cxx \"cxx'tool\"";
  #[cfg(not(windows))]
  let expected_command = "  command = $self_exe generate --profile 'dev' --force --pkgconf 'pkg$$conf path' --features 'foo,bar' --no-default-features --cc 'cc path' --cxx 'cxx'\\''tool'";
  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja after initial generate");
  assert!(
    ninja.contains(expected_command),
    "missing quoted regenerate command in:\n{ninja}"
  );
  assert!(ninja.contains("-DFEATURE_FOO=1"), "missing FOO feature define:\n{ninja}");
  assert!(ninja.contains("-DFEATURE_BAR=1"), "missing BAR feature define:\n{ninja}");

  thread::sleep(Duration::from_millis(1200));
  write_file(
    &project_dir.join("Jekt.toml"),
    &format!("{manifest}\n# trigger regeneration\n"),
  );
  let output = Command::new("ninja")
    .current_dir(&project_dir)
    .arg("-f")
    .arg(&ninja_arg)
    .arg(&ninja_arg)
    .output()
    .expect("run ninja regenerate");
  assert_success("ninja regenerate build.ninja", &output);
  let combined = format!(
    "{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  assert!(
    combined.contains("REGENERATE build.ninja"),
    "expected ninja to trigger regenerate_ninja, output:\n{combined}"
  );

  let ninja = fs::read_to_string(&ninja_path).expect("read build.ninja after regeneration");
  assert!(
    ninja.contains(expected_command),
    "forwarded flags changed after regeneration:\n{ninja}"
  );
  assert!(
    ninja.contains("-DFEATURE_FOO=1"),
    "missing FOO feature define after regeneration:\n{ninja}"
  );
  assert!(
    ninja.contains("-DFEATURE_BAR=1"),
    "missing BAR feature define after regeneration:\n{ninja}"
  );
}

#[test]
fn workspace_cycle_reports_clean_error() {
  let tmp = TempDir::new("cycle");
  let a = tmp.path().join("a");
  let b = tmp.path().join("b");
  write_file(
    &a.join("Jekt.toml"),
    "[package]\nname = \"cyc_a\"\nversion = \"0.1.0\"\n\n[workspace-dependencies]\nb = { path = \"../b\" }\n",
  );
  write_file(
    &b.join("Jekt.toml"),
    "[package]\nname = \"cyc_b\"\nversion = \"0.1.0\"\n\n[workspace-dependencies]\na = { path = \"../a\" }\n",
  );

  let output = jekt(&a).args(["generate"]).output().expect("run jekt generate with cyclic workspace");
  assert_eq!(
    output.status.code(),
    Some(1),
    "expected exit code 1, stdout:\n{}\nstderr:\n{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("Cyclic workspace dependency detected"),
    "expected cycle error message, stderr:\n{stderr}"
  );
  assert!(
    !stderr.contains("stack overflow"),
    "cyclic workspace caused stack overflow:\n{stderr}"
  );
}

#[test]
fn workspace_diamond_has_no_duplicate_subninja_and_loads() {
  let test_name = "workspace_diamond_has_no_duplicate_subninja_and_loads";
  let missing: Vec<&str> = ["ninja"].into_iter().filter(|tool| !command_available(tool)).collect();
  if !missing.is_empty() {
    skip(test_name, &format!("missing required tools: {}", missing.join(", ")));
    return;
  }
  let Some(pkgconf) = find_pkgconf() else {
    skip(test_name, "missing required tool: pkgconf (or pkg-config)");
    return;
  };

  let tmp = TempDir::new("diamond");
  let root = tmp.path().join("root");
  let alpha = tmp.path().join("alpha");
  let beta = tmp.path().join("beta");
  let core = tmp.path().join("core");

  write_file(
    &root.join("Jekt.toml"),
    "[package]\nname = \"root\"\nversion = \"0.1.0\"\n\n[workspace-dependencies]\nalpha = { path = \"../alpha\" }\nbeta = { path = \"../beta\" }\n",
  );
  write_file(
    &alpha.join("Jekt.toml"),
    "[package]\nname = \"alpha\"\nversion = \"0.1.0\"\n\n[lib]\nkind = \"static\"\n\n[workspace-dependencies]\ncore = { path = \"../core\" }\n",
  );
  write_file(
    &beta.join("Jekt.toml"),
    "[package]\nname = \"beta\"\nversion = \"0.1.0\"\n\n[lib]\nkind = \"static\"\n\n[workspace-dependencies]\ncore = { path = \"../core\" }\n",
  );
  write_file(
    &core.join("Jekt.toml"),
    "[package]\nname = \"core\"\nversion = \"0.1.0\"\n\n[lib]\nkind = \"static\"\n",
  );
  write_file(&core.join("src/lib.cc"), "int core_fn() { return 1; }\n");
  write_file(
    &alpha.join("src/lib.cc"),
    "int core_fn(); int alpha_fn() { return core_fn(); }\n",
  );
  write_file(
    &beta.join("src/lib.cc"),
    "int core_fn(); int beta_fn() { return core_fn(); }\n",
  );

  let output = jekt(&root)
    .args(["generate", "--pkgconf", &pkgconf, "--force"])
    .output()
    .expect("run jekt generate for diamond workspace");
  assert_success("jekt generate (diamond workspace)", &output);

  let build_files = [
    root.join("target/dev/build.ninja"),
    alpha.join("target/dev/build.ninja"),
    beta.join("target/dev/build.ninja"),
    core.join("target/dev/build.ninja"),
  ];
  let mut subninja_lines = Vec::new();
  for path in &build_files {
    let content = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    for line in content.lines().filter(|line| line.starts_with("subninja ")) {
      subninja_lines.push(line.to_string());
    }
  }
  let unique: HashSet<&str> = subninja_lines.iter().map(String::as_str).collect();
  assert_eq!(
    subninja_lines.len(),
    unique.len(),
    "duplicate subninja lines detected: {:?}",
    subninja_lines
  );

  let root_ninja = root.join("target/dev/build.ninja");
  let root_ninja_arg = PathBuf::from(common::norm_path(&root_ninja));
  let output = Command::new("ninja")
    .current_dir(&root)
    .arg("-f")
    .arg(&root_ninja_arg)
    .args(["-t", "targets"])
    .output()
    .expect("run ninja -t targets");
  assert_success("ninja -t targets (diamond graph)", &output);
}

#[test]
fn cache_hit_target_resolution_does_not_regenerate() {
  let test_name = "cache_hit_target_resolution_does_not_regenerate";
  let missing: Vec<&str> = ["ninja", "g++"].into_iter().filter(|tool| !command_available(tool)).collect();
  if !missing.is_empty() {
    skip(test_name, &format!("missing required tools: {}", missing.join(", ")));
    return;
  }

  let tmp = TempDir::new("cache");
  let output = jekt(tmp.path()).args(["new", "app"]).output().expect("run jekt new");
  assert_success("jekt new app", &output);
  let project_dir = tmp.path().join("app");

  write_file(
    &project_dir.join("src/bin/tool.cc"),
    "#include <iostream>\nint main() { std::cout << \"bin-ok\\n\"; return 0; }\n",
  );
  write_file(
    &project_dir.join("custom/exp.cc"),
    "#include <iostream>\nint main() { std::cout << \"example-ok\\n\"; return 0; }\n",
  );
  write_file(
    &project_dir.join("custom/tst.cc"),
    "#include <cassert>\nint main() { assert(1 + 1 == 2); return 0; }\n",
  );
  let manifest_path = project_dir.join("Jekt.toml");
  let mut manifest = fs::read_to_string(&manifest_path).expect("read scaffolded Jekt.toml");
  manifest.push_str(
    "\n[[example]]\nname = \"explicit_example\"\npath = \"custom/exp.cc\"\n\n[[test]]\nname = \"explicit_test\"\npath = \"custom/tst.cc\"\n",
  );
  write_file(&manifest_path, &manifest);

  let output = jekt(&project_dir).args(["generate"]).output().expect("run jekt generate");
  assert_success("jekt generate (cache-hit setup)", &output);
  let ninja_path = project_dir.join("target/dev/build.ninja");
  let before_mtime = fs::metadata(&ninja_path).expect("build.ninja metadata").modified().expect("build.ninja mtime");

  let output = jekt(&project_dir).args(["run", "--bin", "tool"]).output().expect("run jekt run --bin");
  assert_success("jekt run --bin tool", &output);
  assert!(
    String::from_utf8_lossy(&output.stdout).contains("bin-ok"),
    "expected bin-ok output, stdout:\n{}",
    String::from_utf8_lossy(&output.stdout)
  );
  assert_eq!(
    fs::metadata(&ninja_path).expect("build.ninja metadata").modified().expect("build.ninja mtime"),
    before_mtime,
    "build.ninja changed during run --bin cache-hit fallback"
  );

  let output = jekt(&project_dir)
    .args(["build", "--example", "explicit_example"])
    .output()
    .expect("run jekt build --example");
  assert_success("jekt build --example explicit_example", &output);
  assert_eq!(
    fs::metadata(&ninja_path).expect("build.ninja metadata").modified().expect("build.ninja mtime"),
    before_mtime,
    "build.ninja changed during build --example cache-hit fallback"
  );

  let output = jekt(&project_dir)
    .args(["run", "--example", "explicit_example"])
    .output()
    .expect("run jekt run --example");
  assert_success("jekt run --example explicit_example", &output);
  assert!(
    String::from_utf8_lossy(&output.stdout).contains("example-ok"),
    "expected example-ok output, stdout:\n{}",
    String::from_utf8_lossy(&output.stdout)
  );
  assert_eq!(
    fs::metadata(&ninja_path).expect("build.ninja metadata").modified().expect("build.ninja mtime"),
    before_mtime,
    "build.ninja changed during run --example cache-hit fallback"
  );

  let output = jekt(&project_dir).args(["test"]).output().expect("run jekt test");
  assert_success("jekt test", &output);
  let test_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(
    test_stdout.contains("explicit_test"),
    "expected explicit test to run, stdout:\n{test_stdout}"
  );
  assert_eq!(
    fs::metadata(&ninja_path).expect("build.ninja metadata").modified().expect("build.ninja mtime"),
    before_mtime,
    "build.ninja changed during test cache-hit fallback"
  );
}

#[test]
fn clang_thin_lto_live_build_and_ar_selection() {
  let test_name = "clang_thin_lto_live_build_and_ar_selection";
  let missing: Vec<&str> = ["clang", "clang++", "llvm-ar", "ninja", "pkgconf"]
    .into_iter()
    .filter(|tool| !command_available(tool))
    .collect();
  if !missing.is_empty() {
    println!("SKIP: {test_name} - missing required tools: {}", missing.join(", "));
    return;
  }
  if !clang_supports_gnu_toolchain() {
    skip(test_name, "clang++ does not target the GNU toolchain on this platform");
    return;
  }

  let tmp = TempDir::new("clang-thin-lto");
  let project_dir = tmp.path().join("project");
  let manifest = package_manifest(
    "clangthin",
    "[lib]\nkind = \"static\"\n\n[toolchain]\ncc = \"clang\"\ncxx = \"clang++\"\n\n[profile.release]\nopt-level = 3\nlto = \"thin\"\n",
  );
  write_file(&project_dir.join("Jekt.toml"), &manifest);
  write_file(&project_dir.join("src/lib.cc"), "int lib_value() { return 37; }\n");
  write_file(&project_dir.join("src/helper.c"), "int c_helper(void) { return 5; }\n");
  write_file(
    &project_dir.join("src/main.cc"),
    "#include <iostream>\nextern \"C\" int c_helper(void);\nint lib_value();\nint main() {\n  std::cout << (lib_value() + c_helper()) << std::endl;\n  return 0;\n}\n",
  );

  let output = jekt(&project_dir).args(["build", "--release"]).output().expect("run jekt build --release");
  assert_success("jekt build --release (Clang ThinLTO)", &output);
  let build_stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    !build_stderr.contains("falling back to -flto") && !build_stderr.contains("lto = \"thin\" requires Clang"),
    "unexpected GCC fallback warning on Clang stderr:\n{build_stderr}"
  );

  let ninja_path = project_dir.join("target/release/build.ninja");
  let ninja = fs::read_to_string(&ninja_path).expect("read Clang build.ninja");
  assert!(ninja.contains("-flto=thin"), "expected -flto=thin in build.ninja:\n{ninja}");
  let ar_line = ninja.lines().find(|line| line.starts_with("ar = ")).expect("missing ar assignment in build.ninja");
  assert!(
    ar_line == "ar = llvm-ar" || ar_line.ends_with("llvm-ar"),
    "expected llvm-ar selection, got: {ar_line}"
  );
  assert!(
    ninja.lines().any(|line| line.starts_with("cflags = ") && line.contains("-flto=thin")),
    "expected C flags to contain -flto=thin:\n{ninja}"
  );
  assert!(
    ninja.lines().any(|line| line.starts_with("cxxflags = ") && line.contains("-flto=thin")),
    "expected C++ flags to contain -flto=thin:\n{ninja}"
  );
  assert!(
    ninja.lines().any(|line| line.contains("src/helper.c") && line.contains(": c_compile")),
    "expected pure-C source compile edge:\n{ninja}"
  );

  let output = jekt(&project_dir).args(["run", "--release"]).output().expect("run jekt run --release");
  assert_success("jekt run --release (Clang ThinLTO)", &output);
  let run_stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    !run_stderr.contains("falling back to -flto") && !run_stderr.contains("lto = \"thin\" requires Clang"),
    "unexpected GCC fallback warning on Clang run stderr:\n{run_stderr}"
  );
  let run_stdout = String::from_utf8_lossy(&output.stdout);
  assert!(run_stdout.contains("42"), "expected program output 42, stdout:\n{run_stdout}");
}
