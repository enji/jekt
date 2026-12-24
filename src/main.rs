use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Deserialize;
use walkdir::WalkDir;

const C_EXTS: &[&str] = &["c"];
const CPP_EXTS: &[&str] = &["cpp", "cc", "cxx", "c++", "C"];
const SOURCE_EXTS: &[&str] = &["c", "cpp", "cc", "cxx", "c++", "C"];
const HDR_EXTS: &[&str] = &["hpp", "hh", "hxx", "h++", "H", "h"];

#[derive(Parser, Debug)]
#[command(
  name = "jekt",
  version,
  about = "A Cargo-like C++ and C build system backed by pkgconf and Ninja"
)]
struct Cli {
  #[command(subcommand)]
  command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
  /// Create a new Jekt project in a new directory
  New(NewArgs),
  /// Initialize a Jekt project in the current directory
  Init(InitArgs),
  /// Compile the current project
  Build(BuildArgs),
  /// Build and run a binary or example target of the current project
  Run(RunArgs),
  /// Build and run all tests under tests/
  Test(CommonArgsOnly),
  /// Generate build.ninja and compile_commands.json without building
  Generate(CommonArgsOnly),
}

#[derive(ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
enum ProjectTemplate {
  /// C++ executable application (default)
  Bin,
  /// C++ library with pkg-config (.pc) export
  Lib,
  /// Header-only C++ library
  HeaderOnly,
  /// Qt Widgets C++ desktop application
  Qt,
  /// Pure C executable application
  CBin,
  /// Pure C library with pkg-config (.pc) export
  CLib,
  /// Hybrid C core library with a C++ application entry point
  Mixed,
}

#[derive(Args, Debug, Clone)]
struct ScaffoldOpts {
  /// Project template to generate
  #[arg(short, long, value_enum)]
  template: Option<ProjectTemplate>,
  /// Shortcut for creating a library project
  #[arg(long, conflicts_with = "header_only")]
  lib: bool,
  /// Shortcut for creating a header-only C++ library project
  #[arg(long, conflicts_with = "lib")]
  header_only: bool,
  /// Enable Qt Widgets configuration
  #[arg(long)]
  qt: bool,
  /// Shortcut for creating a pure C project
  #[arg(long)]
  c: bool,
  /// C++ language standard (e.g., c++20, c++23)
  #[arg(long, default_value = "c++23")]
  std: String,
  /// C language standard (e.g., c11, c17, c23)
  #[arg(long, default_value = "c17")]
  c_std: String,
}

impl ScaffoldOpts {
  fn resolve_template(&self) -> ProjectTemplate {
    if let Some(tpl) = self.template {
      return tpl;
    }
    if self.header_only {
      ProjectTemplate::HeaderOnly
    } else if self.lib && self.c {
      ProjectTemplate::CLib
    } else if self.lib {
      ProjectTemplate::Lib
    } else if self.c {
      ProjectTemplate::CBin
    } else if self.qt {
      ProjectTemplate::Qt
    } else {
      ProjectTemplate::Bin
    }
  }
}

#[derive(Args, Debug, Clone)]
struct NewArgs {
  /// Project directory and package name
  name: String,
  #[command(flatten)]
  scaffold: ScaffoldOpts,
}

#[derive(Args, Debug, Clone)]
struct InitArgs {
  /// Package name (defaults to current directory name)
  #[arg(long)]
  name: Option<String>,
  /// Overwrite existing files if present
  #[arg(long)]
  force: bool,
  #[command(flatten)]
  scaffold: ScaffoldOpts,
}

#[derive(Args, Debug, Clone)]
struct CommonBuildOpts {
  /// Build artifacts in release mode, with optimizations
  #[arg(long)]
  release: bool,
  /// Build artifacts with the specified profile
  #[arg(long)]
  profile: Option<String>,
  /// Comma-separated list of features to activate
  #[arg(long, value_delimiter = ',')]
  features: Vec<String>,
  /// Do not activate the `default` feature
  #[arg(long)]
  no_default_features: bool,
  /// Force regeneration of build.ninja and compile_commands.json
  #[arg(long)]
  force: bool,
  /// Path or name of the pkgconf executable
  #[arg(long, default_value = "pkgconf")]
  pkgconf: String,
  /// Path or name of the C compiler (overrides Jekt.toml and $CC)
  #[arg(long)]
  cc: Option<String>,
  /// Path or name of the C++ compiler (overrides Jekt.toml and $CXX)
  #[arg(long)]
  cxx: Option<String>,
}

#[derive(Args, Debug, Clone)]
struct CommonArgsOnly {
  #[command(flatten)]
  common: CommonBuildOpts,
}

#[derive(Args, Debug, Clone)]
struct BuildArgs {
  #[command(flatten)]
  common: CommonBuildOpts,
  /// Build only the specified example target
  #[arg(long, conflicts_with = "examples")]
  example: Option<String>,
  /// Build all example targets under examples/
  #[arg(long, conflicts_with = "example")]
  examples: bool,
}

#[derive(Args, Debug, Clone)]
struct RunArgs {
  #[command(flatten)]
  common: CommonBuildOpts,
  /// Name of the binary target to run
  #[arg(long, conflicts_with = "example")]
  bin: Option<String>,
  /// Name of the example target to run
  #[arg(long, conflicts_with = "bin")]
  example: Option<String>,
  /// Arguments passed to the executed binary
  #[arg(last = true)]
  args: Vec<String>,
}

#[derive(Debug, Clone)]
struct ResolvedBuildConfig {
  profile: String,
  features: Vec<String>,
  no_default_features: bool,
  force_regen: bool,
  pkgconf_bin: String,
  cli_cc: Option<String>,
  cli_cxx: Option<String>,
}

impl From<&CommonBuildOpts> for ResolvedBuildConfig {
  fn from(opts: &CommonBuildOpts) -> Self {
    let profile = if opts.release {
      "release".to_string()
    } else {
      opts.profile.clone().unwrap_or_else(|| "dev".to_string())
    };

    Self {
      profile,
      features: opts.features.clone(),
      no_default_features: opts.no_default_features,
      force_regen: opts.force,
      pkgconf_bin: opts.pkgconf.clone(),
      cli_cc: opts.cc.clone(),
      cli_cxx: opts.cxx.clone(),
    }
  }
}

#[derive(Debug, Deserialize)]
struct Manifest {
  package: PackageConfig,
  lib: Option<LibConfig>,
  bin: Option<Vec<BinConfig>>,
  example: Option<Vec<TargetEntryConfig>>,
  test: Option<Vec<TargetEntryConfig>>,
  build: Option<BuildConfig>,
  toolchain: Option<ToolchainConfig>,
  qt: Option<QtConfig>,
  dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "private-dependencies")]
  private_dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "workspace-dependencies")]
  workspace_dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "dev-dependencies")]
  dev_dependencies: Option<BTreeMap<String, DepValue>>,
  features: Option<BTreeMap<String, Vec<String>>>,
  profile: Option<BTreeMap<String, ProfileConfig>>,
}

#[derive(Debug, Deserialize)]
struct PackageConfig {
  name: String,
  #[serde(default = "default_version")]
  version: String,
  #[serde(default = "default_std")]
  std: String,
  #[serde(rename = "c-std", default = "default_c_std")]
  c_std: String,
  description: Option<String>,
  #[allow(dead_code)]
  license: Option<String>,
  #[allow(dead_code)]
  authors: Option<Vec<String>>,
  #[serde(rename = "default-run")]
  default_run: Option<String>,
}

fn default_version() -> String {
  "0.1.0".to_string()
}

fn default_std() -> String {
  "c++23".to_string()
}

fn default_c_std() -> String {
  "c17".to_string()
}

#[derive(Debug, Deserialize, Default, Clone)]
struct LibConfig {
  name: Option<String>,
  #[serde(default = "default_lib_kind")]
  kind: String, // "static" | "shared" | "header-only"
  #[serde(rename = "export-pc", default = "default_true")]
  export_pc: bool,
}

fn default_lib_kind() -> String {
  "static".to_string()
}

fn default_true() -> bool {
  true
}

#[derive(Debug, Deserialize, Clone)]
struct BinConfig {
  name: String,
  path: String,
  #[serde(default)]
  cflags: Vec<String>,
  #[serde(default)]
  cxxflags: Vec<String>,
  #[serde(default)]
  ldflags: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct TargetEntryConfig {
  name: String,
  path: String,
}

#[derive(Debug, Deserialize, Default, Clone)]
struct BuildConfig {
  #[serde(default)]
  werror: bool,
  #[serde(default)]
  pedantic: bool,
  #[serde(default)]
  cflags: Vec<String>,
  #[serde(default)]
  cxxflags: Vec<String>,
  #[serde(default)]
  ldflags: Vec<String>,
  #[serde(default)]
  defines: BTreeMap<String, String>,
  #[serde(rename = "include-dirs", default)]
  include_dirs: Vec<String>,
  #[serde(default)]
  exclude: Vec<String>,
}

#[derive(Debug, Deserialize, Default, Clone)]
struct ToolchainConfig {
  cc: Option<String>,
  cxx: Option<String>,
  ar: Option<String>,
  linker: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
struct QtConfig {
  #[serde(default = "default_true")]
  enabled: bool,
  #[serde(default = "default_qt_version")]
  version: String, // "6" or "5"
  #[serde(default = "default_qt_modules")]
  modules: Vec<String>,
}

fn default_qt_version() -> String {
  "6".to_string()
}

fn default_qt_modules() -> Vec<String> {
  vec!["Widgets".to_string()]
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
enum DepValue {
  Simple(String),
  Detailed(DepDetail),
}

#[derive(Debug, Deserialize, Clone)]
struct DepDetail {
  version: Option<String>,
  #[serde(default)]
  modules: Vec<String>,
  #[serde(default)]
  optional: bool,
  path: Option<String>,
  #[serde(default = "default_true")]
  pkgconf: bool,
  #[serde(default)]
  cflags: Vec<String>,
  #[serde(default)]
  libs: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
enum OptLevel {
  Num(u8),
  Str(String),
}

impl OptLevel {
  fn as_flag(&self) -> String {
    match self {
      OptLevel::Num(n) => format!("-O{n}"),
      OptLevel::Str(s) => format!("-O{s}"),
    }
  }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
enum LtoSetting {
  Bool(bool),
  Mode(String),
}

impl LtoSetting {
  fn is_enabled(&self) -> bool {
    match self {
      LtoSetting::Bool(value) => *value,
      LtoSetting::Mode(mode) => mode != "off" && mode != "false",
    }
  }

  fn as_flag(&self, is_clang: bool) -> Option<String> {
    match self {
      LtoSetting::Bool(true) => Some("-flto".to_string()),
      LtoSetting::Bool(false) => None,
      LtoSetting::Mode(m) if m == "off" || m == "false" => None,
      LtoSetting::Mode(m) if m == "thin" => Some(if is_clang { "-flto=thin" } else { "-flto" }.to_string()),
      LtoSetting::Mode(m) if m == "auto" => Some(if is_clang { "-flto" } else { "-flto=auto" }.to_string()),
      LtoSetting::Mode(_) => Some("-flto".to_string()),
    }
  }
}

#[derive(Debug, Deserialize, Clone, Default)]
struct ProfileConfig {
  #[serde(rename = "opt-level")]
  opt_level: Option<OptLevel>,
  debug: Option<bool>,
  #[serde(default)]
  sanitizers: Vec<String>,
  lto: Option<LtoSetting>,
  #[serde(default)]
  strip: bool,
  #[serde(default)]
  rpath: bool,
  #[serde(default)]
  defines: Vec<String>,
  #[serde(default)]
  cflags: Vec<String>,
  #[serde(default)]
  cxxflags: Vec<String>,
  #[serde(default)]
  ldflags: Vec<String>,
}

#[derive(Debug, Clone)]
struct DepSpec {
  name: String,
  version: Option<String>,
  modules: Vec<String>,
  optional: bool,
  path: Option<String>,
  use_pkgconf: bool,
  extra_cflags: Vec<String>,
  extra_libs: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct ResolvedFlags {
  cflags: Vec<String>,
  libs: Vec<String>,
}

#[derive(Debug, Default)]
struct ProjectFiles {
  src_sources: Vec<PathBuf>,            // src/**/*.{c,cc,cpp,cxx,...}
  bin_convention_sources: Vec<PathBuf>, // src/bin/*.{c,cc,cpp,cxx,...}
  moc_headers: Vec<PathBuf>,            // Headers containing Q_OBJECT / Q_GADGET / Q_NAMESPACE
  moc_inline: Vec<(PathBuf, String)>,   // C++ sources with Q_OBJECT and #include "<stem>.moc"
  ui_files: Vec<PathBuf>,               // *.ui
  qrc_files: Vec<PathBuf>,              // *.qrc
  example_sources: Vec<PathBuf>,        // examples/*.{c,cc,...} and examples/*/main.{c,cc,...}
  test_sources: Vec<PathBuf>,           // tests/**/*.{c,cc,cpp,cxx,...}
}

#[derive(Debug, Clone)]
struct QtToolchain {
  moc: PathBuf,
  uic: PathBuf,
  rcc: PathBuf,
}

fn sanitize_ident(name: &str) -> String {
  let mut out = String::new();
  for (idx, ch) in name.chars().enumerate() {
    if ch.is_ascii_alphanumeric() || ch == '_' {
      if idx == 0 && ch.is_ascii_digit() {
        out.push('_');
      }
      out.push(ch);
    } else {
      out.push('_');
    }
  }
  if out.is_empty() { "project".to_string() } else { out }
}

fn write_scaffold_file(path: &Path, content: &str, overwrite: bool) -> Result<(), String> {
  if path.exists() && !overwrite {
    println!("Skipping existing file: {}", path.display());
    return Ok(());
  }
  if let Some(parent) = path.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;
  }
  fs::write(path, content).map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

fn scaffold_new_project(args: &NewArgs) -> Result<(), String> {
  let project_dir = PathBuf::from(&args.name);
  if project_dir.exists() {
    let is_non_empty = fs::read_dir(&project_dir).map(|mut d| d.next().is_some()).unwrap_or(true);
    if is_non_empty {
      return Err(format!(
        "Destination '{}' already exists and is not empty",
        project_dir.display()
      ));
    }
  }

  let pkg_name = project_dir
    .file_name()
    .and_then(|n| n.to_str())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| format!("Invalid project name: '{}'", args.name))?
    .to_string();

  fs::create_dir_all(&project_dir).map_err(|e| format!("Failed to create project directory: {e}"))?;

  populate_project_files(&project_dir, &pkg_name, &args.scaffold, true)
}

fn scaffold_init_project(args: &InitArgs) -> Result<(), String> {
  let project_dir = env::current_dir().map_err(|e| e.to_string())?;
  let toml_path = project_dir.join("Jekt.toml");
  if toml_path.exists() && !args.force {
    return Err("Jekt.toml already exists in this directory (use --force to overwrite)".to_string());
  }

  let pkg_name = if let Some(ref explicit) = args.name {
    explicit.clone()
  } else {
    project_dir
      .file_name()
      .and_then(|n| n.to_str())
      .filter(|s| !s.is_empty())
      .unwrap_or("app")
      .to_string()
  };

  populate_project_files(&project_dir, &pkg_name, &args.scaffold, args.force)
}

fn populate_project_files(project_dir: &Path, pkg_name: &str, opts: &ScaffoldOpts, overwrite: bool) -> Result<(), String> {
  let template = opts.resolve_template();
  let enable_qt = opts.qt || template == ProjectTemplate::Qt;
  let ident = sanitize_ident(pkg_name);
  let upper_guard = ident.to_ascii_uppercase();

  let inc_pkg_dir = project_dir.join("include").join(pkg_name);
  let src_dir = project_dir.join("src");
  let examples_dir = project_dir.join("examples");
  let tests_dir = project_dir.join("tests");

  fs::create_dir_all(&inc_pkg_dir).map_err(|e| format!("Failed to create include/: {e}"))?;
  fs::create_dir_all(&tests_dir).map_err(|e| format!("Failed to create tests/: {e}"))?;

  // .gitignore
  let gitignore = "/target/\n/compile_commands.json\n";
  write_scaffold_file(&project_dir.join(".gitignore"), gitignore, overwrite)?;

  // Build Jekt.toml
  let mut manifest_lines = vec![
    "[package]".to_string(),
    format!("name = \"{pkg_name}\""),
    "version = \"0.1.0\"".to_string(),
    format!("std = \"{}\"", opts.std),
    format!("c-std = \"{}\"", opts.c_std),
    String::new(),
  ];

  match template {
    ProjectTemplate::HeaderOnly => {
      manifest_lines.extend([
        "[lib]".to_string(),
        "kind = \"header-only\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    ProjectTemplate::Lib | ProjectTemplate::CLib => {
      manifest_lines.extend([
        "[lib]".to_string(),
        "kind = \"static\"".to_string(),
        "export-pc = true".to_string(),
        String::new(),
      ]);
    }
    _ => {}
  }

  if enable_qt {
    manifest_lines.extend([
      "[qt]".to_string(),
      "enabled = true".to_string(),
      "version = \"6\"".to_string(),
      "modules = [\"Widgets\", \"Gui\", \"Core\"]".to_string(),
      String::new(),
    ]);
  }

  manifest_lines.extend([
    "[build]".to_string(),
    "pedantic = false".to_string(),
    "werror = false".to_string(),
    String::new(),
    "[dependencies]".to_string(),
    String::new(),
    "[profile.dev]".to_string(),
    "opt-level = 0".to_string(),
    "debug = true".to_string(),
    String::new(),
    "[profile.release]".to_string(),
    "opt-level = 3".to_string(),
    "lto = true".to_string(),
    "strip = true".to_string(),
    String::new(),
  ]);

  write_scaffold_file(&project_dir.join("Jekt.toml"), &manifest_lines.join("\n"), overwrite)?;

  // Populate template-specific files
  match template {
    ProjectTemplate::Bin => {
      let header_hh = format!(
        "#pragma once\n\n#include <string>\n\nnamespace {ident} {{\n\nstd::string greeting();\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nnamespace {ident} {{\n\nstd::string greeting() {{\n    return \"Hello from {pkg_name}!\";\n}}\n\n}}  // namespace {ident}\n\nint main() {{\n    std::cout << {ident}::greeting() << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;

      let test_cc = "#include <cassert>\n\nint main() {\n    assert(1 + 1 == 2);\n    return 0;\n}\n";
      write_scaffold_file(&tests_dir.join("basic_test.cc"), test_cc, overwrite)?;
    }
    ProjectTemplate::Lib => {
      let header_hh = format!("#pragma once\n\nnamespace {ident} {{\n\nint add(int a, int b);\n\n}}  // namespace {ident}\n");
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let lib_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\nnamespace {ident} {{\n\nint add(int a, int b) {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&src_dir.join("lib.cc"), &lib_cc, overwrite)?;

      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"add(2, 3) = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.cc"), &example_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    assert({ident}::add(2, 3) == 5);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
    ProjectTemplate::HeaderOnly => {
      let header_hh = format!(
        "#pragma once\n\nnamespace {ident} {{\n\nconstexpr int add(int a, int b) noexcept {{\n    return a + b;\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.hh")), &header_hh, overwrite)?;

      let example_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <iostream>\n\nint main() {{\n    std::cout << \"{pkg_name}: 2 + 3 = \" << {ident}::add(2, 3) << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.cc"), &example_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/{pkg_name}.hh\"\n\n#include <cassert>\n\nint main() {{\n    static_assert({ident}::add(2, 3) == 5);\n    assert({ident}::add(-1, 1) == 0);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
    ProjectTemplate::Qt => {
      let win_hh = format!(
        "#pragma once\n\n#include <QMainWindow>\n\nnamespace {ident} {{\n\nclass MainWindow : public QMainWindow {{\n    Q_OBJECT\n\npublic:\n    explicit MainWindow(QWidget* parent = nullptr);\n    ~MainWindow() override = default;\n}};\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&inc_pkg_dir.join("main_window.hh"), &win_hh, overwrite)?;

      let win_cc = format!(
        "#include \"{pkg_name}/main_window.hh\"\n\n#include <QLabel>\n\nnamespace {ident} {{\n\nMainWindow::MainWindow(QWidget* parent) : QMainWindow(parent) {{\n    setWindowTitle(\"{pkg_name}\");\n    resize(640, 400);\n\n    auto* label = new QLabel(\"Hello from {pkg_name}!\", this);\n    label->setAlignment(Qt::AlignCenter);\n    setCentralWidget(label);\n}}\n\n}}  // namespace {ident}\n"
      );
      write_scaffold_file(&src_dir.join("main_window.cc"), &win_cc, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/main_window.hh\"\n\n#include <QApplication>\n\nint main(int argc, char* argv[]) {{\n    QApplication app(argc, argv);\n    {ident}::MainWindow window;\n    window.show();\n    return app.exec();\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;
    }
    ProjectTemplate::CBin => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nconst char* {ident}_greeting(void);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.h")), &header_h, overwrite)?;

      let main_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nconst char* {ident}_greeting(void) {{\n    return \"Hello from {pkg_name}!\";\n}}\n\nint main(void) {{\n    printf(\"%s\\n\", {ident}_greeting());\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.c"), &main_c, overwrite)?;

      let test_c = "#include <assert.h>\n\nint main(void) {\n    assert(1 + 1 == 2);\n    return 0;\n}\n";
      write_scaffold_file(&tests_dir.join("basic_test.c"), test_c, overwrite)?;
    }
    ProjectTemplate::CLib => {
      let header_h = format!(
        "#ifndef {upper_guard}_H\n#define {upper_guard}_H\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nint {ident}_add(int a, int b);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join(format!("{pkg_name}.h")), &header_h, overwrite)?;

      let lib_c = format!("#include \"{pkg_name}/{pkg_name}.h\"\n\nint {ident}_add(int a, int b) {{\n    return a + b;\n}}\n");
      write_scaffold_file(&src_dir.join("lib.c"), &lib_c, overwrite)?;

      let example_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <stdio.h>\n\nint main(void) {{\n    printf(\"%d\\n\", {ident}_add(2, 3));\n    return 0;\n}}\n"
      );
      write_scaffold_file(&examples_dir.join("basic.c"), &example_c, overwrite)?;

      let test_c = format!(
        "#include \"{pkg_name}/{pkg_name}.h\"\n\n#include <assert.h>\n\nint main(void) {{\n    assert({ident}_add(2, 3) == 5);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.c"), &test_c, overwrite)?;
    }
    ProjectTemplate::Mixed => {
      let header_h = format!(
        "#ifndef {upper_guard}_CORE_H\n#define {upper_guard}_CORE_H\n\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len);\n\n#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {upper_guard}_CORE_H */\n"
      );
      write_scaffold_file(&inc_pkg_dir.join("core.h"), &header_h, overwrite)?;

      let core_c = format!(
        "#include \"{pkg_name}/core.h\"\n\nuint64_t {ident}_fnv1a64(const void* data, uint64_t len) {{\n    const uint8_t* bytes = (const uint8_t*)data;\n    uint64_t hash = 14695981039346656037ULL;\n    for (uint64_t i = 0; i < len; ++i) {{\n        hash ^= (uint64_t)bytes[i];\n        hash *= 1099511628211ULL;\n    }}\n    return hash;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("core.c"), &core_c, overwrite)?;

      let main_cc = format!(
        "#include \"{pkg_name}/core.h\"\n\n#include <iomanip>\n#include <iostream>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view msg = \"Hello from C + C++23!\";\n    const auto h = {ident}_fnv1a64(msg.data(), msg.size());\n    std::cout << msg << \" -> 0x\" << std::hex << h << '\\n';\n    return 0;\n}}\n"
      );
      write_scaffold_file(&src_dir.join("main.cc"), &main_cc, overwrite)?;

      let test_cc = format!(
        "#include \"{pkg_name}/core.h\"\n\n#include <cassert>\n#include <string_view>\n\nint main() {{\n    constexpr std::string_view empty = \"\";\n    assert({ident}_fnv1a64(empty.data(), empty.size()) == 14695981039346656037ULL);\n    return 0;\n}}\n"
      );
      write_scaffold_file(&tests_dir.join("basic_test.cc"), &test_cc, overwrite)?;
    }
  }

  // Initialize git repository if git is available and not already inside a repository
  let inside_git = Command::new("git")
    .args(["rev-parse", "--is-inside-work-tree"])
    .current_dir(project_dir)
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|s| s.success())
    .unwrap_or(false);

  if !inside_git {
    let _ = Command::new("git")
      .arg("init")
      .current_dir(project_dir)
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .status();
  }

  let kind_label = match template {
    ProjectTemplate::Bin => "C++ binary (application)",
    ProjectTemplate::Lib => "C++ library",
    ProjectTemplate::HeaderOnly => "header-only C++ library",
    ProjectTemplate::Qt => "Qt Widgets C++ application",
    ProjectTemplate::CBin => "C binary (application)",
    ProjectTemplate::CLib => "C library",
    ProjectTemplate::Mixed => "hybrid C/C++ application",
  };
  println!("Created {kind_label} `{pkg_name}` package");
  Ok(())
}

fn has_ext(path: &Path, exts: &[&str]) -> bool {
  path.extension().and_then(|e| e.to_str()).map(|ext| exts.contains(&ext)).unwrap_or(false)
}

fn is_c_file(path: &Path) -> bool {
  has_ext(path, C_EXTS)
}

fn is_cpp_file(path: &Path) -> bool {
  has_ext(path, CPP_EXTS)
}

fn compile_rule_for(path: &Path) -> &'static str {
  if is_c_file(path) { "c_compile" } else { "cxx_compile" }
}

fn link_rule_for(uses_cxx: bool) -> &'static str {
  if uses_cxx { "link_cxx" } else { "link_c" }
}

fn contains_qt_macro(path: &Path) -> bool {
  let Ok(content) = fs::read_to_string(path) else {
    return false;
  };
  content.lines().any(|line| {
    let trimmed = line.trim();
    !trimmed.starts_with("//")
      && (trimmed.contains("Q_OBJECT") || trimmed.contains("Q_GADGET") || trimmed.contains("Q_NAMESPACE"))
  })
}

fn looks_like_char_literal(chars: &std::iter::Peekable<std::str::Chars<'_>>) -> bool {
  let mut lookahead = chars.clone();
  match lookahead.next() {
    None | Some('\n') | Some('\r') => return false,
    Some('\\') => {
      if lookahead.next().is_none() {
        return false;
      }
    }
    Some(_) => {}
  }
  matches!(lookahead.next(), Some('\''))
}

fn scan_cpp_source(content: &str) -> (String, String) {
  let mut include_code = String::with_capacity(content.len());
  let mut macro_code = String::with_capacity(content.len());
  let mut chars = content.chars().peekable();
  while let Some(ch) = chars.next() {
    if ch == '/' {
      match chars.peek().copied() {
        Some('/') => {
          chars.next();
          for c in chars.by_ref() {
            if c == '\n' {
              include_code.push('\n');
              macro_code.push('\n');
              break;
            }
          }
        }
        Some('*') => {
          chars.next();
          let mut prev = None;
          for c in chars.by_ref() {
            if prev == Some('*') && c == '/' {
              break;
            }
            if c == '\n' {
              include_code.push('\n');
              macro_code.push('\n');
            } else {
              include_code.push(' ');
              macro_code.push(' ');
            }
            prev = Some(c);
          }
        }
        _ => {
          include_code.push(ch);
          macro_code.push(ch);
        }
      }
    } else if ch == '"' {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      for c in chars.by_ref() {
        include_code.push(c);
        if c == '\n' {
          macro_code.push('\n');
        } else {
          macro_code.push(' ');
        }
        if escaped {
          escaped = false;
        } else if c == '\\' {
          escaped = true;
        } else if c == '"' {
          break;
        }
      }
    } else if ch == '\'' && looks_like_char_literal(&chars) {
      include_code.push(ch);
      macro_code.push(' ');
      let mut escaped = false;
      for c in chars.by_ref() {
        include_code.push(c);
        if c == '\n' {
          macro_code.push('\n');
        } else {
          macro_code.push(' ');
        }
        if escaped {
          escaped = false;
        } else if c == '\\' {
          escaped = true;
        } else if c == '\'' {
          break;
        }
      }
    } else {
      include_code.push(ch);
      macro_code.push(ch);
    }
  }
  (include_code, macro_code)
}

fn is_qt_macro_ident(ident: &str) -> bool {
  matches!(ident, "Q_OBJECT" | "Q_GADGET" | "Q_NAMESPACE")
}

fn has_qt_macro_in_code(code: &str) -> bool {
  let mut ident = String::new();
  for ch in code.chars() {
    if ch.is_alphanumeric() || ch == '_' {
      ident.push(ch);
    } else if !ident.is_empty() {
      if is_qt_macro_ident(&ident) {
        return true;
      }
      ident.clear();
    }
  }
  is_qt_macro_ident(&ident)
}

fn find_inline_moc_include(code: &str, stem: &str) -> Option<String> {
  let expected = format!("{stem}.moc");
  for line in code.lines() {
    let line = line.trim_start();
    let Some(rest) = line.strip_prefix('#') else {
      continue;
    };
    let rest = rest.trim_start();
    let Some(after_include) = rest.strip_prefix("include") else {
      continue;
    };
    if after_include.chars().next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
      continue;
    }
    let rest = after_include.trim_start();
    let Some(after_quote) = rest.strip_prefix('"') else {
      continue;
    };
    let Some(end) = after_quote.find('"') else {
      continue;
    };
    if expected.as_str() == &after_quote[..end] {
      return Some(expected);
    }
  }
  None
}

fn detect_inline_moc(path: &Path) -> Option<String> {
  let content = fs::read_to_string(path).ok()?;
  let stem = path.file_stem().and_then(|s| s.to_str())?;
  let (include_code, macro_code) = scan_cpp_source(&content);
  let included = find_inline_moc_include(&include_code, stem)?;
  if has_qt_macro_in_code(&macro_code) { Some(included) } else { None }
}

fn normalize_glob_path(raw: &str) -> String {
  let sep = raw.replace('\\', "/");
  let mut parts = Vec::new();
  for part in sep.split('/') {
    if part.is_empty() || part == "." {
      continue;
    }
    parts.push(part);
  }
  parts.join("/")
}

fn glob_match(pattern: &str, path: &str) -> bool {
  fn matches(pat: &[char], text: &[char], i: usize, j: usize, memo: &mut [Vec<Option<bool>>]) -> bool {
    if let Some(result) = memo[i][j] {
      return result;
    }
    let result = if i == pat.len() {
      j == text.len()
    } else if pat[i] == '*' && i + 1 < pat.len() && pat[i + 1] == '*' {
      if i + 2 < pat.len() && pat[i + 2] == '/' {
        let mut matched = matches(pat, text, i + 3, j, memo);
        if !matched && let Some(slash) = text[j..].iter().position(|&ch| ch == '/') {
          matched = matches(pat, text, i, j + slash + 1, memo);
        }
        matched
      } else {
        matches(pat, text, i + 2, j, memo) || (j < text.len() && matches(pat, text, i, j + 1, memo))
      }
    } else if pat[i] == '*' {
      matches(pat, text, i + 1, j, memo) || (j < text.len() && text[j] != '/' && matches(pat, text, i, j + 1, memo))
    } else if pat[i] == '?' {
      j < text.len() && text[j] != '/' && matches(pat, text, i + 1, j + 1, memo)
    } else {
      j < text.len() && text[j] == pat[i] && matches(pat, text, i + 1, j + 1, memo)
    };
    memo[i][j] = Some(result);
    result
  }

  let pat: Vec<char> = pattern.chars().collect();
  let text: Vec<char> = path.chars().collect();
  let mut memo = vec![vec![None; text.len() + 1]; pat.len() + 1];
  matches(&pat, &text, 0, 0, &mut memo)
}

fn matches_dir_prefix(pattern: &str, path: &str) -> bool {
  if glob_match(pattern, path) {
    return true;
  }
  path.match_indices('/').any(|(idx, _)| glob_match(pattern, &path[..idx]))
}

fn is_path_excluded(project_dir: &Path, path: &Path, excludes: &[String]) -> bool {
  if excludes.is_empty() {
    return false;
  }
  let Ok(rel) = path.strip_prefix(project_dir) else {
    return false;
  };
  let rel = normalize_glob_path(&rel.to_string_lossy());
  if rel.is_empty() {
    return false;
  }
  excludes.iter().any(|pat| {
    let pat = pat.replace('\\', "/");
    let dir_prefix = pat.ends_with('/');
    let normalized = normalize_glob_path(&pat);
    if normalized.is_empty() || normalized == "." {
      return false;
    }
    if dir_prefix { matches_dir_prefix(&normalized, &rel) } else { glob_match(&normalized, &rel) }
  })
}

/// Discovers Cargo-style examples:
/// - `examples/<name>.{c,cc,cpp,cxx,...}` -> name = `<name>`
/// - `examples/<name>/main.{c,cc,cpp,cxx,...}` -> name = `<name>`
fn discover_example_targets(project_dir: &Path, target_dir: &Path, excludes: &[String]) -> Vec<(String, PathBuf, PathBuf)> {
  let examples_dir = project_dir.join("examples");
  if !examples_dir.exists() {
    return Vec::new();
  }

  let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
  let Ok(entries) = fs::read_dir(&examples_dir) else {
    return Vec::new();
  };

  for entry in entries.filter_map(Result::ok) {
    let p = entry.path();
    if is_path_excluded(project_dir, &p, excludes) {
      continue;
    }
    if p.is_file() && has_ext(&p, SOURCE_EXTS) {
      if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
        found.insert(stem.to_string(), p);
      }
    } else if p.is_dir() {
      if let Some(dir_name) = p.file_name().and_then(|s| s.to_str()) {
        for ext in SOURCE_EXTS {
          let main_candidate = p.join(format!("main.{ext}"));
          if main_candidate.is_file() && !is_path_excluded(project_dir, &main_candidate, excludes) {
            found.entry(dir_name.to_string()).or_insert(main_candidate);
            break;
          }
        }
      }
    }
  }

  found
    .into_iter()
    .map(|(name, src_path)| {
      let out_bin = target_dir.join("examples").join(&name);
      (name, src_path, out_bin)
    })
    .collect()
}

fn scan_project_files(project_dir: &Path, excludes: &[String]) -> ProjectFiles {
  let mut files = ProjectFiles::default();

  let is_ignored = |p: &Path| {
    p.file_name()
      .and_then(|n| n.to_str())
      .map(|n| matches!(n, "target" | ".git" | "build"))
      .unwrap_or(false)
      || is_path_excluded(project_dir, p, excludes)
  };

  // 1. Scan src/
  let src_dir = project_dir.join("src");
  let src_bin_dir = src_dir.join("bin");
  if src_dir.exists() {
    for entry in WalkDir::new(&src_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if !p.is_file() {
        continue;
      }
      if has_ext(p, SOURCE_EXTS) {
        if p.parent() == Some(src_bin_dir.as_path()) {
          files.bin_convention_sources.push(p.to_path_buf());
        } else {
          files.src_sources.push(p.to_path_buf());
        }
        if is_cpp_file(p)
          && let Some(included) = detect_inline_moc(p)
        {
          files.moc_inline.push((p.to_path_buf(), included));
        }
      } else if has_ext(p, HDR_EXTS) {
        if contains_qt_macro(p) {
          files.moc_headers.push(p.to_path_buf());
        }
      } else if has_ext(p, &["ui"]) {
        files.ui_files.push(p.to_path_buf());
      } else if has_ext(p, &["qrc"]) {
        files.qrc_files.push(p.to_path_buf());
      }
    }
  }

  // 2. Scan include/ for Qt MOC headers
  let inc_dir = project_dir.join("include");
  if inc_dir.exists() {
    for entry in WalkDir::new(&inc_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if p.is_file() && has_ext(p, HDR_EXTS) && contains_qt_macro(p) {
        files.moc_headers.push(p.to_path_buf());
      }
    }
  }

  // 3. Scan ui/ and resources/
  for extra_dir in ["ui", "resources"] {
    let dir = project_dir.join(extra_dir);
    if dir.exists() {
      for entry in WalkDir::new(&dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
        let p = entry.path();
        if !p.is_file() {
          continue;
        }
        if has_ext(p, &["ui"]) {
          files.ui_files.push(p.to_path_buf());
        } else if has_ext(p, &["qrc"]) {
          files.qrc_files.push(p.to_path_buf());
        }
      }
    }
  }

  // 4. Scan examples/
  let dummy_target = project_dir.join("target").join("dev");
  files.example_sources = discover_example_targets(project_dir, &dummy_target, excludes)
    .into_iter()
    .map(|(_, src, _)| src)
    .collect();

  // 5. Scan tests/
  let tests_dir = project_dir.join("tests");
  if tests_dir.exists() {
    for entry in WalkDir::new(&tests_dir).into_iter().filter_entry(|e| !is_ignored(e.path())).filter_map(Result::ok) {
      let p = entry.path();
      if p.is_file() && has_ext(p, SOURCE_EXTS) {
        files.test_sources.push(p.to_path_buf());
      }
    }
  }

  files.src_sources.sort();
  files.bin_convention_sources.sort();
  files.moc_headers.sort();
  files.moc_inline.sort();
  files.moc_inline.dedup_by(|a, b| a.0 == b.0);
  files.ui_files.sort();
  files.qrc_files.sort();
  files.example_sources.sort();
  files.test_sources.sort();
  files
}

fn resolve_bin_targets(project_dir: &Path, manifest: &Manifest, files: &ProjectFiles) -> Vec<BinConfig> {
  let mut bin_cfgs: Vec<BinConfig> = manifest.bin.clone().unwrap_or_default();
  if bin_cfgs.is_empty() {
    for p in &files.src_sources {
      if p.file_stem().and_then(|s| s.to_str()) == Some("main") {
        let rel = p.strip_prefix(project_dir).unwrap_or(p);
        bin_cfgs.push(BinConfig {
          name: manifest.package.name.clone(),
          path: rel.display().to_string(),
          cflags: Vec::new(),
          cxxflags: Vec::new(),
          ldflags: Vec::new(),
        });
      }
    }
  }
  for p in &files.bin_convention_sources {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("app");
    let rel = p.strip_prefix(project_dir).unwrap_or(p);
    bin_cfgs.push(BinConfig {
      name: stem.to_string(),
      path: rel.display().to_string(),
      cflags: Vec::new(),
      cxxflags: Vec::new(),
      ldflags: Vec::new(),
    });
  }
  bin_cfgs
}

fn resolve_example_targets(
  project_dir: &Path,
  target_dir: &Path,
  manifest: &Manifest,
  excludes: &[String],
) -> BTreeMap<String, (PathBuf, PathBuf)> {
  let mut example_entries: BTreeMap<String, (PathBuf, PathBuf)> = BTreeMap::new();
  for (ex_name, ex_src, ex_out) in discover_example_targets(project_dir, target_dir, excludes) {
    example_entries.insert(ex_name, (ex_src, ex_out));
  }
  if let Some(ref explicit_examples) = manifest.example {
    for ex in explicit_examples {
      let ex_src = project_dir.join(&ex.path);
      let ex_out = target_dir.join("examples").join(&ex.name);
      example_entries.insert(ex.name.clone(), (ex_src, ex_out));
    }
  }
  example_entries
}

fn resolve_test_targets(
  project_dir: &Path,
  target_dir: &Path,
  manifest: &Manifest,
  files: &ProjectFiles,
) -> BTreeMap<String, (PathBuf, PathBuf)> {
  let mut test_entries: BTreeMap<String, (PathBuf, PathBuf)> = BTreeMap::new();
  for t_src in &files.test_sources {
    let stem = t_src.file_stem().and_then(|s| s.to_str()).unwrap_or("test").to_string();
    let t_out = target_dir.join("tests").join(&stem);
    test_entries.insert(stem, (t_src.clone(), t_out));
  }
  if let Some(ref explicit_tests) = manifest.test {
    for t in explicit_tests {
      let t_src = project_dir.join(&t.path);
      let t_out = target_dir.join("tests").join(&t.name);
      test_entries.insert(t.name.clone(), (t_src, t_out));
    }
  }
  test_entries
}

fn read_manifest_excludes(project_dir: &Path) -> Vec<String> {
  let Ok(raw) = fs::read_to_string(project_dir.join("Jekt.toml")) else {
    return Vec::new();
  };
  toml::from_str::<Manifest>(&raw).ok().and_then(|m| m.build).map(|b| b.exclude).unwrap_or_default()
}

fn compute_state_fingerprint(
  root_dir: &Path,
  cfg: &ResolvedBuildConfig,
  visited: &mut HashSet<PathBuf>,
) -> Result<String, String> {
  let mut hasher = DefaultHasher::new();
  cfg.profile.hash(&mut hasher);
  cfg.features.hash(&mut hasher);
  cfg.no_default_features.hash(&mut hasher);
  cfg.cli_cc.hash(&mut hasher);
  cfg.cli_cxx.hash(&mut hasher);
  cfg.pkgconf_bin.hash(&mut hasher);

  fn hash_project_tree(dir: &Path, hasher: &mut DefaultHasher, visited: &mut HashSet<PathBuf>) -> Result<(), String> {
    let canon = fs::canonicalize(dir).map_err(|e| format!("Failed to resolve path ({}): {e}", dir.display()))?;
    if !visited.insert(canon.clone()) {
      return Ok(());
    }

    let toml_path = canon.join("Jekt.toml");
    let toml_text =
      fs::read_to_string(&toml_path).map_err(|e| format!("Failed to read Jekt.toml ({}): {e}", toml_path.display()))?;
    canon.hash(hasher);
    toml_text.hash(hasher);

    let manifest_opt = toml::from_str::<Manifest>(&toml_text).ok();
    let excludes = manifest_opt.as_ref().and_then(|m| m.build.as_ref()).map(|b| b.exclude.clone()).unwrap_or_default();

    let files = scan_project_files(&canon, &excludes);
    files.src_sources.hash(hasher);
    files.bin_convention_sources.hash(hasher);
    files.moc_headers.hash(hasher);
    files.moc_inline.hash(hasher);
    files.ui_files.hash(hasher);
    files.qrc_files.hash(hasher);
    files.example_sources.hash(hasher);
    files.test_sources.hash(hasher);

    if let Some(manifest) = manifest_opt {
      if let Some(ws) = manifest.workspace_dependencies {
        for dep in ws.values() {
          if let DepValue::Detailed(detail) = dep {
            if let Some(rel_path) = &detail.path {
              hash_project_tree(&canon.join(rel_path), hasher, visited)?;
            }
          }
        }
      }
    }
    Ok(())
  }

  hash_project_tree(root_dir, &mut hasher, visited)?;
  Ok(format!("{:016x}", hasher.finish()))
}

fn escape_ninja(s: &str) -> String {
  s.replace('$', "$$").replace(' ', "$ ")
}

fn quote_ninja_shell_arg(value: &str) -> String {
  let shell_quoted = format!("'{}'", value.replace('\'', "'\\''"));
  shell_quoted.replace('$', "$$")
}

fn format_ninja_shell_flags(tokens: &[String]) -> String {
  tokens
    .iter()
    .map(|token| {
      let needs_quotes = token.is_empty()
        || token.chars().any(|ch| {
          ch.is_whitespace()
            || matches!(
              ch,
              '\'' | '"' | '\\' | '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' | '*' | '?' | '#' | '~' | '!'
            )
        });
      if needs_quotes { quote_ninja_shell_arg(token) } else { token.clone() }
    })
    .collect::<Vec<_>>()
    .join(" ")
}

fn append_order_only_dep(order_dep: &str, extra: &Path) -> String {
  let extra = escape_ninja(&extra.display().to_string());
  if order_dep.is_empty() { format!(" || {extra}") } else { format!("{order_dep} {extra}") }
}

fn compiler_is_clang(bin: &str) -> bool {
  let Ok(output) = Command::new(bin).arg("--version").output() else {
    return false;
  };
  let mut text = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
  text.push_str(&String::from_utf8_lossy(&output.stderr).to_ascii_lowercase());
  text.contains("clang")
}

fn is_executable_file(path: &Path) -> bool {
  if !path.is_file() {
    return false;
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    if path.metadata().map(|m| m.permissions().mode() & 0o111 == 0).unwrap_or(true) {
      return false;
    }
  }
  true
}

fn find_in_path(name: &str) -> Option<PathBuf> {
  if name.contains('/') {
    let path = PathBuf::from(name);
    return is_executable_file(&path).then_some(path);
  }
  let path_var = env::var_os("PATH")?;
  for dir in env::split_paths(&path_var) {
    let candidate = dir.join(name);
    if is_executable_file(&candidate) {
      return Some(candidate);
    }
  }
  None
}

fn load_manifest(project_dir: &Path) -> Result<Manifest, String> {
  let raw = fs::read_to_string(project_dir.join("Jekt.toml")).map_err(|e| format!("Failed to read Jekt.toml: {e}"))?;
  toml::from_str(&raw).map_err(|e| format!("Failed to parse Jekt.toml: {e}"))
}

fn split_shell_flags(raw: &str) -> Result<Vec<String>, String> {
  #[derive(Clone, Copy, PartialEq, Eq)]
  enum QuoteState {
    Unquoted,
    Single,
    Double,
  }

  let mut tokens = Vec::new();
  let mut current = String::new();
  let mut in_token = false;
  let mut state = QuoteState::Unquoted;
  let mut chars = raw.chars();

  while let Some(ch) = chars.next() {
    match state {
      QuoteState::Unquoted => match ch {
        ch if ch.is_whitespace() => {
          if in_token {
            tokens.push(std::mem::take(&mut current));
            in_token = false;
          }
        }
        '\'' => {
          state = QuoteState::Single;
          in_token = true;
        }
        '"' => {
          state = QuoteState::Double;
          in_token = true;
        }
        '\\' => match chars.next() {
          Some(next) => {
            current.push(next);
            in_token = true;
          }
          None => return Err("unterminated backslash escape in shell flags".to_string()),
        },
        _ => {
          current.push(ch);
          in_token = true;
        }
      },
      QuoteState::Single => {
        if ch == '\'' {
          state = QuoteState::Unquoted;
        } else {
          current.push(ch);
        }
      }
      QuoteState::Double => match ch {
        '"' => state = QuoteState::Unquoted,
        '\\' => match chars.next() {
          Some(next) => {
            if matches!(next, '"' | '\\' | '$' | '`') {
              current.push(next);
            } else {
              current.push('\\');
              current.push(next);
            }
          }
          None => return Err("unterminated backslash escape in double-quoted shell flags".to_string()),
        },
        _ => current.push(ch),
      },
    }
  }

  match state {
    QuoteState::Single => Err("unterminated single quote in shell flags".to_string()),
    QuoteState::Double => Err("unterminated double quote in shell flags".to_string()),
    QuoteState::Unquoted => {
      if in_token {
        tokens.push(current);
      }
      Ok(tokens)
    }
  }
}

fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
  let mut seen = HashSet::new();
  items.into_iter().filter(|item| seen.insert(item.clone())).collect()
}

fn translate_version_req(req: Option<&str>) -> Vec<String> {
  let Some(req) = req else {
    return Vec::new();
  };
  let mut clauses = Vec::new();
  for part in req.split(',').map(str::trim).filter(|s| !s.is_empty()) {
    if let Some(ver) = part.strip_prefix('^') {
      let ver = ver.trim();
      let nums: Vec<u64> = ver.split(['.', '-']).filter_map(|n| n.parse::<u64>().ok()).collect();
      if let Some(&major) = nums.first() {
        let minor = nums.get(1).copied().unwrap_or(0);
        clauses.push(format!(">= {ver}"));
        if major > 0 {
          clauses.push(format!("< {}.0.0", major + 1));
        } else {
          clauses.push(format!("< 0.{}.0", minor + 1));
        }
      }
    } else if let Some(rest) = part.strip_prefix(">=") {
      clauses.push(format!(">= {}", rest.trim()));
    } else if let Some(rest) = part.strip_prefix("<=") {
      clauses.push(format!("<= {}", rest.trim()));
    } else if let Some(rest) = part.strip_prefix('>') {
      clauses.push(format!("> {}", rest.trim()));
    } else if let Some(rest) = part.strip_prefix('<') {
      clauses.push(format!("< {}", rest.trim()));
    } else if let Some(rest) = part.strip_prefix('=') {
      clauses.push(format!("= {}", rest.trim()));
    } else {
      clauses.push(format!("= {part}"));
    }
  }
  clauses
}

fn parse_dep_map(raw: Option<BTreeMap<String, DepValue>>) -> BTreeMap<String, DepSpec> {
  let mut out = BTreeMap::new();
  let Some(map) = raw else {
    return out;
  };
  for (name, val) in map {
    match val {
      DepValue::Simple(ver) => {
        out.insert(
          name.clone(),
          DepSpec {
            name,
            version: Some(ver),
            modules: Vec::new(),
            optional: false,
            path: None,
            use_pkgconf: true,
            extra_cflags: Vec::new(),
            extra_libs: Vec::new(),
          },
        );
      }
      DepValue::Detailed(d) => {
        out.insert(
          name.clone(),
          DepSpec {
            name,
            version: d.version,
            modules: d.modules,
            optional: d.optional,
            path: d.path,
            use_pkgconf: d.pkgconf,
            extra_cflags: d.cflags,
            extra_libs: d.libs,
          },
        );
      }
    }
  }
  out
}

struct PkgConfResolver {
  bin: String,
  extra_pc_dirs: Vec<PathBuf>,
}

impl PkgConfResolver {
  fn pkg_config_path_env(&self) -> String {
    let mut parts: Vec<String> = self.extra_pc_dirs.iter().map(|p| p.display().to_string()).collect();
    if let Ok(existing) = env::var("PKG_CONFIG_PATH") {
      if !existing.is_empty() {
        parts.push(existing);
      }
    }
    parts.join(":")
  }

  fn query(&self, dep: &DepSpec, static_link: bool) -> Result<ResolvedFlags, String> {
    if !dep.use_pkgconf {
      return Ok(ResolvedFlags {
        cflags: dep.extra_cflags.clone(),
        libs: dep.extra_libs.clone(),
      });
    }

    let targets: Vec<String> = if dep.modules.is_empty() { vec![dep.name.clone()] } else { dep.modules.clone() };
    let clauses = translate_version_req(dep.version.as_deref());
    let env_path = self.pkg_config_path_env();

    for target in &targets {
      for clause in &clauses {
        let expr = format!("{target} {clause}");
        let output = Command::new(&self.bin)
          .args(["--exists", "--print-errors", &expr])
          .env("PKG_CONFIG_PATH", &env_path)
          .output()
          .map_err(|e| format!("Failed to execute '{}': {e}", self.bin))?;
        if !output.status.success() {
          return Err(format!(
            "Failed to resolve dependency '{expr}':\n{}",
            String::from_utf8_lossy(&output.stderr).trim()
          ));
        }
      }
    }

    let cflags_out = Command::new(&self.bin)
      .arg("--cflags")
      .args(&targets)
      .env("PKG_CONFIG_PATH", &env_path)
      .output()
      .map_err(|e| format!("pkgconf --cflags failed: {e}"))?;
    if !cflags_out.status.success() {
      return Err(String::from_utf8_lossy(&cflags_out.stderr).trim().to_string());
    }

    let mut libs_args = vec!["--libs"];
    if static_link {
      libs_args.push("--static");
    }
    let libs_out = Command::new(&self.bin)
      .args(&libs_args)
      .args(&targets)
      .env("PKG_CONFIG_PATH", &env_path)
      .output()
      .map_err(|e| format!("pkgconf --libs failed: {e}"))?;
    if !libs_out.status.success() {
      return Err(String::from_utf8_lossy(&libs_out.stderr).trim().to_string());
    }

    let mut cflags = split_shell_flags(&String::from_utf8_lossy(&cflags_out.stdout))?;
    cflags.extend(dep.extra_cflags.clone());
    let mut libs = split_shell_flags(&String::from_utf8_lossy(&libs_out.stdout))?;
    libs.extend(dep.extra_libs.clone());

    Ok(ResolvedFlags { cflags, libs })
  }

  fn query_variable(&self, pkg: &str, var: &str) -> Option<String> {
    let out = Command::new(&self.bin)
      .args([&format!("--variable={var}"), pkg])
      .env("PKG_CONFIG_PATH", self.pkg_config_path_env())
      .output()
      .ok()?;
    if !out.status.success() {
      return None;
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if val.is_empty() { None } else { Some(val) }
  }
}

fn resolve_qt_toolchain(resolver: &PkgConfResolver, qt_major: &str) -> Result<QtToolchain, String> {
  let core_pkg = format!("Qt{qt_major}Core");
  let mut candidate_dirs: Vec<PathBuf> = Vec::new();

  for var in ["libexecdir", "host_bins", "bindir"] {
    if let Some(dir) = resolver.query_variable(&core_pkg, var) {
      candidate_dirs.push(PathBuf::from(dir));
    }
  }

  let find_tool = |name: &str| -> Option<PathBuf> {
    for dir in &candidate_dirs {
      let p = dir.join(name);
      if is_executable_file(&p) {
        return Some(p);
      }
    }
    for alt in [format!("{name}-qt{qt_major}"), name.to_string()] {
      if let Some(path) = find_in_path(&alt) {
        return Some(path);
      }
    }
    None
  };

  let moc = find_tool("moc")
    .ok_or_else(|| format!("Could not find Qt{qt_major} 'moc' (verify qt{qt_major}-base or equivalent is installed)"))?;
  let uic = find_tool("uic").ok_or_else(|| format!("Could not find Qt{qt_major} 'uic'"))?;
  let rcc = find_tool("rcc").ok_or_else(|| format!("Could not find Qt{qt_major} 'rcc'"))?;

  Ok(QtToolchain { moc, uic, rcc })
}

#[derive(Clone)]
struct GeneratedProject {
  ninja_path: PathBuf,
  lib_output: Option<PathBuf>,
  lib_uses_cxx: bool,
  bin_outputs: Vec<(String, PathBuf)>,
  default_bin_name: Option<String>,
  example_outputs: Vec<(String, PathBuf)>,
  test_outputs: Vec<PathBuf>,
}

fn generate_project(
  project_dir: &Path,
  cfg: &ResolvedBuildConfig,
  shared_pc_dirs: &mut Vec<PathBuf>,
  is_root: bool,
  workspace_stack: &mut Vec<PathBuf>,
  workspace_cache: &mut BTreeMap<PathBuf, GeneratedProject>,
  included_subninjas: &mut HashSet<PathBuf>,
) -> Result<GeneratedProject, String> {
  let canonical = fs::canonicalize(project_dir)
    .map_err(|e| format!("Failed to resolve project directory ({}): {e}", project_dir.display()))?;
  if let Some(pos) = workspace_stack.iter().position(|p| p == &canonical) {
    let mut chain: Vec<String> = workspace_stack[pos..].iter().map(|p| p.display().to_string()).collect();
    chain.push(canonical.display().to_string());
    return Err(format!("Cyclic workspace dependency detected: {}", chain.join(" -> ")));
  }
  if let Some(cached) = workspace_cache.get(&canonical) {
    return Ok(cached.clone());
  }
  workspace_stack.push(canonical.clone());
  let result = generate_project_inner(
    &canonical,
    cfg,
    shared_pc_dirs,
    is_root,
    workspace_stack,
    workspace_cache,
    included_subninjas,
  );
  workspace_stack.pop();
  if let Ok(ref project) = result {
    workspace_cache.insert(canonical, project.clone());
  }
  result
}

fn generate_project_inner(
  project_dir: &Path,
  cfg: &ResolvedBuildConfig,
  shared_pc_dirs: &mut Vec<PathBuf>,
  is_root: bool,
  workspace_stack: &mut Vec<PathBuf>,
  workspace_cache: &mut BTreeMap<PathBuf, GeneratedProject>,
  included_subninjas: &mut HashSet<PathBuf>,
) -> Result<GeneratedProject, String> {
  let project_dir = fs::canonicalize(project_dir)
    .map_err(|e| format!("Failed to resolve project directory ({}): {e}", project_dir.display()))?;
  let toml_path = project_dir.join("Jekt.toml");
  let toml_raw = fs::read_to_string(&toml_path).map_err(|e| format!("Failed to read Jekt.toml: {e}"))?;
  let manifest: Manifest = toml::from_str(&toml_raw).map_err(|e| format!("Failed to parse Jekt.toml: {e}"))?;

  let pkg_name = &manifest.package.name;
  let build_cfg = manifest.build.clone().unwrap_or_default();
  let tc_cfg = manifest.toolchain.clone().unwrap_or_default();
  let profiles = manifest.profile.clone().unwrap_or_default();
  let prof = profiles.get(&cfg.profile).cloned().unwrap_or_else(|| {
    if cfg.profile == "release" {
      ProfileConfig {
        opt_level: Some(OptLevel::Num(3)),
        debug: Some(false),
        defines: vec!["NDEBUG".to_string()],
        ..Default::default()
      }
    } else {
      ProfileConfig {
        opt_level: Some(OptLevel::Num(0)),
        debug: Some(true),
        ..Default::default()
      }
    }
  });

  let cc_bin = cfg
    .cli_cc
    .clone()
    .or(tc_cfg.cc.clone())
    .or_else(|| env::var("CC").ok())
    .unwrap_or_else(|| "gcc".to_string());
  let cxx_bin = cfg
    .cli_cxx
    .clone()
    .or(tc_cfg.cxx.clone())
    .or_else(|| env::var("CXX").ok())
    .unwrap_or_else(|| "g++".to_string());
  let lto_enabled = prof.lto.as_ref().is_some_and(LtoSetting::is_enabled);
  let (is_clang_cc, is_clang_cxx) =
    if lto_enabled { (compiler_is_clang(&cc_bin), compiler_is_clang(&cxx_bin)) } else { (false, false) };
  let ar_bin = if let Some(ref ar) = tc_cfg.ar {
    ar.clone()
  } else if lto_enabled {
    let (primary, secondary) = if is_clang_cc || is_clang_cxx { ("llvm-ar", "gcc-ar") } else { ("gcc-ar", "llvm-ar") };
    [primary, secondary]
      .into_iter()
      .find(|tool| find_in_path(tool).is_some())
      .map(str::to_string)
      .unwrap_or_else(|| "ar".to_string())
  } else {
    "ar".to_string()
  };

  let target_dir = project_dir.join("target").join(&cfg.profile);
  let pc_dir = target_dir.join("pkgconfig");
  let obj_dir = target_dir.join("obj").join(pkg_name);
  let qt_gen_dir = target_dir.join("qt");

  fs::create_dir_all(&pc_dir).map_err(|e| e.to_string())?;
  fs::create_dir_all(&obj_dir).map_err(|e| e.to_string())?;

  let mut pub_deps = parse_dep_map(manifest.dependencies.clone());
  let mut priv_deps = parse_dep_map(manifest.private_dependencies.clone());
  let ws_deps = parse_dep_map(manifest.workspace_dependencies.clone());
  let dev_deps = parse_dep_map(manifest.dev_dependencies.clone());

  // Resolve feature graph
  let features_map = manifest.features.clone().unwrap_or_default();
  let mut queue = Vec::new();
  if !cfg.no_default_features {
    if let Some(defs) = features_map.get("default") {
      queue.extend(defs.clone());
    }
  }
  queue.extend(cfg.features.clone());

  let mut active_features = BTreeSet::new();
  while let Some(feat) = queue.first().cloned() {
    queue.remove(0);
    if !active_features.insert(feat.clone()) {
      continue;
    }
    if let Some(items) = features_map.get(&feat) {
      for item in items {
        if features_map.contains_key(item) {
          queue.push(item.clone());
        } else if let Some(d) = pub_deps.get_mut(item) {
          d.optional = false;
        } else if let Some(d) = priv_deps.get_mut(item) {
          d.optional = false;
        }
      }
    }
  }

  // Auto-detect Qt configuration from [qt] or Qt5/Qt6 dependency names
  let qt_cfg = manifest.qt.clone().or_else(|| {
    let has_qt_dep = pub_deps.keys().chain(priv_deps.keys()).any(|k| k.starts_with("Qt6") || k.starts_with("Qt5"));
    if has_qt_dep {
      Some(QtConfig {
        enabled: true,
        version: if pub_deps.keys().chain(priv_deps.keys()).any(|k| k.starts_with("Qt5")) {
          "5".to_string()
        } else {
          "6".to_string()
        },
        modules: Vec::new(),
      })
    } else {
      None
    }
  });

  if let Some(ref qt) = qt_cfg {
    if qt.enabled {
      for module in &qt.modules {
        let pkg_id = format!("Qt{}{}", qt.version, module);
        pub_deps.entry(pkg_id.clone()).or_insert_with(|| DepSpec {
          name: pkg_id,
          version: None,
          modules: Vec::new(),
          optional: false,
          path: None,
          use_pkgconf: true,
          extra_cflags: Vec::new(),
          extra_libs: Vec::new(),
        });
      }
    }
  }

  let mut active_pub_deps: Vec<DepSpec> = pub_deps.into_values().filter(|d| !d.optional).collect();
  let active_priv_deps: Vec<DepSpec> = priv_deps.into_values().filter(|d| !d.optional).collect();

  // Recursively resolve workspace dependencies
  shared_pc_dirs.push(pc_dir.clone());
  let mut subninja_files = Vec::new();
  let mut ws_outputs = Vec::new();
  let mut ws_uses_cxx = false;

  for ws in ws_deps.values() {
    let Some(ref rel) = ws.path else { continue };
    let sub_dir = project_dir.join(rel);
    let sub_res = generate_project(
      &sub_dir,
      cfg,
      shared_pc_dirs,
      false,
      workspace_stack,
      workspace_cache,
      included_subninjas,
    )?;
    if included_subninjas.insert(sub_res.ninja_path.clone()) {
      subninja_files.push(sub_res.ninja_path.clone());
    }
    if sub_res.lib_uses_cxx {
      ws_uses_cxx = true;
    }
    if let Some(lib_out) = sub_res.lib_output {
      ws_outputs.push(lib_out);
    }
    active_pub_deps.push(DepSpec {
      name: ws.name.clone(),
      version: ws.version.clone(),
      modules: Vec::new(),
      optional: false,
      path: None,
      use_pkgconf: true,
      extra_cflags: Vec::new(),
      extra_libs: Vec::new(),
    });
  }

  let resolver = PkgConfResolver {
    bin: cfg.pkgconf_bin.clone(),
    extra_pc_dirs: shared_pc_dirs.clone(),
  };

  let qt_tools = if let Some(ref qt) = qt_cfg {
    if qt.enabled { Some(resolve_qt_toolchain(&resolver, &qt.version)?) } else { None }
  } else {
    None
  };

  // Discover sources and targets
  let files = scan_project_files(&project_dir, &build_cfg.exclude);
  let has_explicit_lib = manifest.lib.is_some();
  let lib_cfg = manifest.lib.clone().unwrap_or_default();
  let lib_base_name = lib_cfg.name.as_deref().unwrap_or(pkg_name);
  let has_lib_entry = files.src_sources.iter().any(|p| p.file_stem().and_then(|s| s.to_str()) == Some("lib"));
  let has_lib = has_explicit_lib || has_lib_entry;
  let lib_kind = if has_lib { lib_cfg.kind.as_str() } else { "none" };

  let bin_cfgs = resolve_bin_targets(&project_dir, &manifest, &files);

  let bin_entry_set: HashSet<PathBuf> =
    bin_cfgs.iter().filter_map(|b| fs::canonicalize(project_dir.join(&b.path)).ok()).collect();

  let lib_output: Option<PathBuf> = match lib_kind {
    "static" => Some(target_dir.join(format!("lib{lib_base_name}.a"))),
    "shared" => Some(target_dir.join(format!("lib{lib_base_name}.so"))),
    _ => None,
  };

  // Generate .pc file for library target (only for pkgconf-backed dependencies)
  if has_lib && lib_cfg.export_pc {
    let pc_pub: Vec<DepSpec> = active_pub_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
    let pc_priv: Vec<DepSpec> = active_priv_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
    let manual_cflags: Vec<String> =
      active_pub_deps.iter().filter(|d| !d.use_pkgconf).flat_map(|d| d.extra_cflags.clone()).collect();
    let manual_libs: Vec<String> =
      active_pub_deps.iter().filter(|d| !d.use_pkgconf).flat_map(|d| d.extra_libs.clone()).collect();

    write_pc_file(
      &pc_dir,
      &target_dir,
      &project_dir,
      lib_base_name,
      manifest.package.description.as_deref(),
      &manifest.package.version,
      lib_kind,
      lib_output.as_deref(),
      &pc_pub,
      &pc_priv,
      &manual_cflags,
      &manual_libs,
    )?;
  }

  // Resolve compiler and linker flags via pkgconf
  let mut pub_flags = Vec::new();
  for d in &active_pub_deps {
    pub_flags.push(resolver.query(d, false)?);
  }
  let mut priv_flags = Vec::new();
  for d in &active_priv_deps {
    priv_flags.push(resolver.query(d, false)?);
  }
  let mut bin_link_flags = Vec::new();
  for d in active_pub_deps.iter().chain(active_priv_deps.iter()) {
    bin_link_flags.push(resolver.query(d, true)?);
  }
  let mut dev_flags = Vec::new();
  for d in dev_deps.values() {
    dev_flags.push(resolver.query(d, true)?);
  }

  // Profile & build flags (separated into C flags, C++ flags, and linker flags)
  let opt_flag = prof.opt_level.as_ref().map(OptLevel::as_flag).unwrap_or_else(|| "-O0".to_string());

  let mut common_compile_flags = vec!["-Wall".to_string(), "-Wextra".to_string(), opt_flag];
  if build_cfg.pedantic {
    common_compile_flags.push("-Wpedantic".to_string());
  }
  if build_cfg.werror {
    common_compile_flags.push("-Werror".to_string());
  }
  if prof.debug.unwrap_or(false) {
    common_compile_flags.push("-g".to_string());
  }
  if lib_kind == "shared" {
    common_compile_flags.push("-fPIC".to_string());
  }

  let mut ldflags = Vec::new();
  if let Some(ref linker) = tc_cfg.linker {
    if linker.starts_with('-') {
      ldflags.push(linker.clone());
    } else {
      ldflags.push(format!("-fuse-ld={linker}"));
    }
  }
  for san in &prof.sanitizers {
    common_compile_flags.push(format!("-fsanitize={san}"));
    ldflags.push(format!("-fsanitize={san}"));
  }
  let (lto_cc, lto_cxx) = if let Some(ref lto) = prof.lto {
    let cc_flag = lto.as_flag(is_clang_cc);
    let cxx_flag = lto.as_flag(is_clang_cxx);
    if matches!(lto, LtoSetting::Mode(mode) if mode == "thin")
      && (cc_flag.as_deref() == Some("-flto") || cxx_flag.as_deref() == Some("-flto"))
    {
      eprintln!("warning: lto = \"thin\" is not supported by GCC; falling back to -flto");
    }
    (cc_flag, cxx_flag)
  } else {
    (None, None)
  };
  match (&lto_cc, &lto_cxx) {
    (Some(cc_lto), Some(cxx_lto)) if cc_lto == cxx_lto => ldflags.push(cc_lto.clone()),
    (Some(_), Some(_)) => ldflags.push("-flto".to_string()),
    (Some(cc_lto), None) => ldflags.push(cc_lto.clone()),
    (None, Some(cxx_lto)) => ldflags.push(cxx_lto.clone()),
    (None, None) => {}
  }
  if prof.strip {
    ldflags.push("-Wl,--strip-all".to_string());
  }
  if prof.rpath {
    ldflags.push("-Wl,-rpath,$ORIGIN".to_string());
  }
  ldflags.extend(build_cfg.ldflags.clone());
  ldflags.extend(prof.ldflags.clone());

  let mut cflags = vec![format!("-std={}", manifest.package.c_std)];
  cflags.extend(common_compile_flags.clone());
  if let Some(ref flag) = lto_cc {
    cflags.push(flag.clone());
  }
  cflags.extend(build_cfg.cflags.clone());
  cflags.extend(prof.cflags.clone());

  let mut cxxflags = vec![format!("-std={}", manifest.package.std)];
  cxxflags.extend(common_compile_flags);
  if let Some(ref flag) = lto_cxx {
    cxxflags.push(flag.clone());
  }
  cxxflags.extend(build_cfg.cxxflags.clone());
  cxxflags.extend(prof.cxxflags.clone());

  // Preprocessor defines
  let mut defines: Vec<String> = active_features
    .iter()
    .map(|f| {
      let norm: String = f.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
      format!("-DFEATURE_{norm}=1")
    })
    .collect();

  for (key, val) in &build_cfg.defines {
    if val.is_empty() {
      defines.push(format!("-D{key}"));
    } else {
      defines.push(format!("-D{key}={val}"));
    }
  }
  for def in &prof.defines {
    defines.push(format!("-D{def}"));
  }
  let defines = dedup_preserve_order(defines);

  // Include directories
  let mut includes = Vec::new();
  let inc_dir = project_dir.join("include");
  if inc_dir.exists() {
    includes.push(format!("-I{}", inc_dir.display()));
  }
  let src_dir = project_dir.join("src");
  if src_dir.exists() {
    includes.push(format!("-I{}", src_dir.display()));
  }
  for extra_inc in &build_cfg.include_dirs {
    let p = project_dir.join(extra_inc);
    includes.push(format!("-I{}", p.display()));
  }
  let qt_ui_out_dir = qt_gen_dir.join("ui");
  if qt_tools.is_some() && !files.ui_files.is_empty() {
    includes.push(format!("-I{}", qt_ui_out_dir.display()));
  }
  for fl in pub_flags.iter().chain(priv_flags.iter()) {
    includes.extend(fl.cflags.clone());
  }
  let includes = dedup_preserve_order(includes);

  // Emit build.ninja
  let mut ninja = Vec::new();
  ninja.push(format!("# Auto-generated by Jekt for {pkg_name} ({})", cfg.profile));
  ninja.push("ninja_required_version = 1.5".to_string());
  ninja.push(String::new());

  if is_root {
    let self_exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("jekt")).display().to_string();
    ninja.push(format!("cc = {cc_bin}"));
    ninja.push(format!("cxx = {cxx_bin}"));
    ninja.push(format!("ar = {ar_bin}"));
    ninja.push(format!("self_exe = {}", escape_ninja(&self_exe)));
    ninja.push(String::new());

    ninja.push("rule c_compile".to_string());
    ninja.push("  command = $cc -MMD -MF $out.d $cflags $includes $defines -c $in -o $out".to_string());
    ninja.push("  depfile = $out.d".to_string());
    ninja.push("  deps = gcc".to_string());
    ninja.push("  description = CC $out".to_string());
    ninja.push(String::new());

    ninja.push("rule cxx_compile".to_string());
    ninja.push("  command = $cxx -MMD -MF $out.d $cxxflags $includes $defines -c $in -o $out".to_string());
    ninja.push("  depfile = $out.d".to_string());
    ninja.push("  deps = gcc".to_string());
    ninja.push("  description = CXX $out".to_string());
    ninja.push(String::new());

    ninja.push("rule archive_static".to_string());
    ninja.push("  command = rm -f $out && $ar rcs $out $in".to_string());
    ninja.push("  description = AR $out".to_string());
    ninja.push(String::new());

    ninja.push("rule link_c".to_string());
    ninja.push("  command = $cc $in -o $out $ldflags $libs".to_string());
    ninja.push("  description = LINK (C) $out".to_string());
    ninja.push(String::new());

    ninja.push("rule link_cxx".to_string());
    ninja.push("  command = $cxx $in -o $out $ldflags $libs".to_string());
    ninja.push("  description = LINK (C++) $out".to_string());
    ninja.push(String::new());

    ninja.push("rule regenerate_ninja".to_string());
    let mut regen_args = vec![
      "$self_exe".to_string(),
      "generate".to_string(),
      "--profile".to_string(),
      quote_ninja_shell_arg(&cfg.profile),
      "--force".to_string(),
      "--pkgconf".to_string(),
      quote_ninja_shell_arg(&cfg.pkgconf_bin),
    ];
    if !cfg.features.is_empty() {
      regen_args.push("--features".to_string());
      regen_args.push(quote_ninja_shell_arg(&cfg.features.join(",")));
    }
    if cfg.no_default_features {
      regen_args.push("--no-default-features".to_string());
    }
    if let Some(ref cc) = cfg.cli_cc {
      regen_args.push("--cc".to_string());
      regen_args.push(quote_ninja_shell_arg(cc));
    }
    if let Some(ref cxx) = cfg.cli_cxx {
      regen_args.push("--cxx".to_string());
      regen_args.push(quote_ninja_shell_arg(cxx));
    }
    ninja.push(format!("  command = {}", regen_args.join(" ")));
    ninja.push("  generator = 1".to_string());
    ninja.push("  description = REGENERATE build.ninja".to_string());
    ninja.push(String::new());
  }

  if let Some(ref qt) = qt_tools {
    let prefix = pkg_name.replace('-', "_");
    ninja.push(format!("rule qt_moc_{prefix}"));
    ninja.push(format!(
      "  command = {} $defines $includes $in -o $out",
      escape_ninja(&qt.moc.display().to_string())
    ));
    ninja.push("  description = MOC $out".to_string());
    ninja.push(String::new());

    ninja.push(format!("rule qt_uic_{prefix}"));
    ninja.push(format!(
      "  command = {} $in -o $out",
      escape_ninja(&qt.uic.display().to_string())
    ));
    ninja.push("  description = UIC $out".to_string());
    ninja.push(String::new());

    ninja.push(format!("rule qt_rcc_{prefix}"));
    ninja.push(format!(
      "  command = {} $in -o $out",
      escape_ninja(&qt.rcc.display().to_string())
    ));
    ninja.push("  description = RCC $out".to_string());
    ninja.push(String::new());
  }

  for sub in &subninja_files {
    ninja.push(format!("subninja {}", escape_ninja(&sub.display().to_string())));
  }
  if !subninja_files.is_empty() {
    ninja.push(String::new());
  }

  ninja.push(format!("cflags = {}", format_ninja_shell_flags(&cflags)));
  ninja.push(format!("cxxflags = {}", format_ninja_shell_flags(&cxxflags)));
  ninja.push(format!("ldflags = {}", format_ninja_shell_flags(&ldflags)));
  ninja.push(format!("includes = {}", format_ninja_shell_flags(&includes)));
  ninja.push(format!("defines = {}", format_ninja_shell_flags(&defines)));
  ninja.push(String::new());

  let prefix = pkg_name.replace('-', "_");
  let mut generated_ui_headers: Vec<PathBuf> = Vec::new();
  let mut extra_qt_objs: Vec<PathBuf> = Vec::new();
  let mut inline_moc_info: BTreeMap<PathBuf, (PathBuf, PathBuf)> = BTreeMap::new();

  // Qt code generation steps (UIC / MOC / RCC)
  if qt_tools.is_some() {
    for ui in &files.ui_files {
      let stem = ui.file_stem().and_then(|s| s.to_str()).unwrap_or("form");
      let out_h = qt_ui_out_dir.join(format!("ui_{stem}.h"));
      ninja.push(format!(
        "build {}: qt_uic_{prefix} {}",
        escape_ninja(&out_h.display().to_string()),
        escape_ninja(&ui.display().to_string())
      ));
      generated_ui_headers.push(out_h);
    }

    let ui_order_dep = if generated_ui_headers.is_empty() {
      String::new()
    } else {
      let list: Vec<String> = generated_ui_headers.iter().map(|p| escape_ninja(&p.display().to_string())).collect();
      format!(" || {}", list.join(" "))
    };

    for hdr in &files.moc_headers {
      let rel = hdr.strip_prefix(&project_dir).unwrap_or(hdr);
      let flat_id = rel.with_extension("").display().to_string().replace(['/', '\\', '-'], "_");
      let moc_cc = qt_gen_dir.join("moc").join(format!("moc_{flat_id}.cc"));
      let moc_obj = obj_dir.join("qt_moc").join(format!("moc_{flat_id}.o"));

      ninja.push(format!(
        "build {}: qt_moc_{prefix} {}",
        escape_ninja(&moc_cc.display().to_string()),
        escape_ninja(&hdr.display().to_string())
      ));
      ninja.push(format!(
        "build {}: cxx_compile {}{ui_order_dep}",
        escape_ninja(&moc_obj.display().to_string()),
        escape_ninja(&moc_cc.display().to_string())
      ));
      extra_qt_objs.push(moc_obj);
    }

    for (src, included) in &files.moc_inline {
      let rel = src.strip_prefix(&project_dir).unwrap_or(src);
      let flat_id = rel.with_extension("").display().to_string().replace(['/', '\\', '-'], "_");
      let moc_dir = qt_gen_dir.join("moc_inline").join(&flat_id);
      let moc_out = moc_dir.join(included.as_str());
      ninja.push(format!(
        "build {}: qt_moc_{prefix} {}",
        escape_ninja(&moc_out.display().to_string()),
        escape_ninja(&src.display().to_string())
      ));
      let key = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
      inline_moc_info.insert(key, (moc_out, moc_dir));
    }

    for qrc in &files.qrc_files {
      let rel = qrc.strip_prefix(&project_dir).unwrap_or(qrc);
      let flat_id = rel.with_extension("").display().to_string().replace(['/', '\\', '-'], "_");
      let qrc_cc = qt_gen_dir.join("rcc").join(format!("qrc_{flat_id}.cc"));
      let qrc_obj = obj_dir.join("qt_rcc").join(format!("qrc_{flat_id}.o"));

      ninja.push(format!(
        "build {}: qt_rcc_{prefix} {}",
        escape_ninja(&qrc_cc.display().to_string()),
        escape_ninja(&qrc.display().to_string())
      ));
      ninja.push(format!(
        "build {}: cxx_compile {}{ui_order_dep}",
        escape_ninja(&qrc_obj.display().to_string()),
        escape_ninja(&qrc_cc.display().to_string())
      ));
      extra_qt_objs.push(qrc_obj);
    }

    if !files.ui_files.is_empty()
      || !files.moc_headers.is_empty()
      || !files.moc_inline.is_empty()
      || !files.qrc_files.is_empty()
    {
      ninja.push(String::new());
    }
  }

  let ui_order_dep = if generated_ui_headers.is_empty() {
    String::new()
  } else {
    let list: Vec<String> = generated_ui_headers.iter().map(|p| escape_ninja(&p.display().to_string())).collect();
    format!(" || {}", list.join(" "))
  };

  // Compile all non-bin source files under src/ once (C or C++ per file extension)
  let mut shared_src_objs = Vec::new();
  let mut shared_has_cxx = qt_tools.is_some() || ws_uses_cxx;
  for src in &files.src_sources {
    if let Ok(canon) = fs::canonicalize(src) {
      if bin_entry_set.contains(&canon) {
        continue;
      }
    }
    if is_cpp_file(src) {
      shared_has_cxx = true;
    }
    let rel = src.strip_prefix(&project_dir).unwrap_or(src);
    let obj = obj_dir.join(rel.with_extension("o"));
    let rule = compile_rule_for(src);
    let src_key = fs::canonicalize(src).unwrap_or_else(|_| src.clone());
    let inline_moc = inline_moc_info.get(&src_key);
    let order_dep = match inline_moc {
      Some((moc_out, _)) => append_order_only_dep(&ui_order_dep, moc_out),
      None => ui_order_dep.clone(),
    };
    ninja.push(format!(
      "build {}: {rule} {}{order_dep}",
      escape_ninja(&obj.display().to_string()),
      escape_ninja(&src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = includes.clone();
      merged_includes.push(format!("-I{}", moc_dir.display()));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    }
    shared_src_objs.push(obj);
  }
  if !shared_src_objs.is_empty() {
    ninja.push(String::new());
  }

  let mut default_targets = Vec::new();
  let mut lib_objs = Vec::new();
  let ws_order_dep = if ws_outputs.is_empty() {
    String::new()
  } else {
    let ws_s: Vec<String> = ws_outputs.iter().map(|p| escape_ninja(&p.display().to_string())).collect();
    format!(" || {}", ws_s.join(" "))
  };

  // Archive or link [lib] if present
  if matches!(lib_kind, "static" | "shared") {
    lib_objs.extend(shared_src_objs.clone());
    lib_objs.extend(extra_qt_objs.clone());

    if let Some(ref lib_out) = lib_output {
      if !lib_objs.is_empty() {
        let objs_str: Vec<String> = lib_objs.iter().map(|p| escape_ninja(&p.display().to_string())).collect();

        if lib_kind == "static" {
          ninja.push(format!(
            "build {}: archive_static {}{ws_order_dep}",
            escape_ninja(&lib_out.display().to_string()),
            objs_str.join(" ")
          ));
        } else {
          let so_libs = dedup_preserve_order(pub_flags.iter().chain(priv_flags.iter()).flat_map(|f| f.libs.clone()).collect());
          let lrule = link_rule_for(shared_has_cxx);
          ninja.push(format!(
            "build {}: {lrule} {}{ws_order_dep}",
            escape_ninja(&lib_out.display().to_string()),
            objs_str.join(" ")
          ));
          ninja.push(format!("  ldflags = {} -shared", format_ninja_shell_flags(&ldflags)));
          ninja.push(format!("  libs = {}", format_ninja_shell_flags(&so_libs)));
        }
        default_targets.push(escape_ninja(&lib_out.display().to_string()));
        ninja.push(String::new());
      }
    }
  }

  // Compile and link [[bin]]
  let all_bin_libs = dedup_preserve_order(bin_link_flags.iter().flat_map(|f| f.libs.clone()).collect());
  let mut bin_outputs = Vec::new();
  let has_built_lib = lib_output.is_some() && !lib_objs.is_empty();

  for b in &bin_cfgs {
    let b_src = project_dir.join(&b.path);
    let b_obj = obj_dir.join(Path::new(&b.path).with_extension("o"));
    let b_out = target_dir.join(&b.name);
    let crule = compile_rule_for(&b_src);
    let bin_uses_cxx = shared_has_cxx || is_cpp_file(&b_src);
    let b_src_key = fs::canonicalize(&b_src).unwrap_or_else(|_| b_src.clone());
    let inline_moc = inline_moc_info.get(&b_src_key);
    let order_dep = match inline_moc {
      Some((moc_out, _)) => append_order_only_dep(&ui_order_dep, moc_out),
      None => ui_order_dep.clone(),
    };

    ninja.push(format!(
      "build {}: {crule} {}{order_dep}",
      escape_ninja(&b_obj.display().to_string()),
      escape_ninja(&b_src.display().to_string())
    ));
    if let Some((_, moc_dir)) = inline_moc {
      let mut merged_includes = includes.clone();
      merged_includes.push(format!("-I{}", moc_dir.display()));
      let merged_includes = dedup_preserve_order(merged_includes);
      ninja.push(format!("  includes = {}", format_ninja_shell_flags(&merged_includes)));
    }
    if !b.cflags.is_empty() {
      let mut merged = cflags.clone();
      merged.extend(b.cflags.clone());
      ninja.push(format!("  cflags = {}", format_ninja_shell_flags(&merged)));
    }
    if !b.cxxflags.is_empty() {
      let mut merged = cxxflags.clone();
      merged.extend(b.cxxflags.clone());
      ninja.push(format!("  cxxflags = {}", format_ninja_shell_flags(&merged)));
    }

    let mut link_inputs = vec![escape_ninja(&b_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(bin_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&b_out.display().to_string()),
      link_inputs.join(" ")
    ));
    if !b.ldflags.is_empty() {
      let mut merged = ldflags.clone();
      merged.extend(b.ldflags.clone());
      ninja.push(format!("  ldflags = {}", format_ninja_shell_flags(&merged)));
    }
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&all_bin_libs)));
    default_targets.push(escape_ninja(&b_out.display().to_string()));
    bin_outputs.push((b.name.clone(), b_out));
    ninja.push(String::new());
  }

  let dev_includes =
    dedup_preserve_order(includes.iter().cloned().chain(dev_flags.iter().flat_map(|f| f.cflags.clone())).collect());
  let dev_libs =
    dedup_preserve_order(all_bin_libs.iter().cloned().chain(dev_flags.iter().flat_map(|f| f.libs.clone())).collect());

  // Compile and link examples/ (auto-discovered + explicit [[example]])
  let example_entries = resolve_example_targets(&project_dir, &target_dir, &manifest, &build_cfg.exclude);

  let mut example_outputs = Vec::new();
  for (ex_name, (ex_src, ex_out)) in example_entries {
    let rel = ex_src.strip_prefix(&project_dir).unwrap_or(&ex_src);
    let ex_obj = obj_dir.join(rel.with_extension("o"));
    let crule = compile_rule_for(&ex_src);
    let ex_uses_cxx = shared_has_cxx || is_cpp_file(&ex_src);

    ninja.push(format!(
      "build {}: {crule} {}{ui_order_dep}",
      escape_ninja(&ex_obj.display().to_string()),
      escape_ninja(&ex_src.display().to_string())
    ));
    ninja.push(format!("  includes = {}", format_ninja_shell_flags(&dev_includes)));

    let mut link_inputs = vec![escape_ninja(&ex_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(ex_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&ex_out.display().to_string()),
      link_inputs.join(" ")
    ));
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&dev_libs)));
    example_outputs.push((ex_name, ex_out));
    ninja.push(String::new());
  }

  if is_root && !example_outputs.is_empty() {
    let ex_list: Vec<String> = example_outputs.iter().map(|(_, p)| escape_ninja(&p.display().to_string())).collect();
    ninja.push(format!("build examples: phony {}", ex_list.join(" ")));
    ninja.push(String::new());
  }

  // Compile and link tests/ (auto-discovered + explicit [[test]])
  let test_entries = resolve_test_targets(&project_dir, &target_dir, &manifest, &files);

  let mut test_outputs = Vec::new();
  for (_t_name, (t_src, t_out)) in test_entries {
    let rel = t_src.strip_prefix(&project_dir).unwrap_or(&t_src);
    let t_obj = obj_dir.join(rel.with_extension("o"));
    let crule = compile_rule_for(&t_src);
    let test_uses_cxx = shared_has_cxx || is_cpp_file(&t_src);

    ninja.push(format!(
      "build {}: {crule} {}{ui_order_dep}",
      escape_ninja(&t_obj.display().to_string()),
      escape_ninja(&t_src.display().to_string())
    ));
    ninja.push(format!("  includes = {}", format_ninja_shell_flags(&dev_includes)));

    let mut link_inputs = vec![escape_ninja(&t_obj.display().to_string())];
    if has_built_lib {
      link_inputs.push(escape_ninja(&lib_output.as_ref().unwrap().display().to_string()));
    } else {
      for obj in shared_src_objs.iter().chain(extra_qt_objs.iter()) {
        link_inputs.push(escape_ninja(&obj.display().to_string()));
      }
    }

    let lrule = link_rule_for(test_uses_cxx);
    ninja.push(format!(
      "build {}: {lrule} {}{ws_order_dep}",
      escape_ninja(&t_out.display().to_string()),
      link_inputs.join(" ")
    ));
    ninja.push(format!("  libs = {}", format_ninja_shell_flags(&dev_libs)));
    test_outputs.push(t_out);
    ninja.push(String::new());
  }

  let ninja_path = target_dir.join("build.ninja");
  if is_root {
    ninja.push(format!(
      "build {}: regenerate_ninja {}",
      escape_ninja(&ninja_path.display().to_string()),
      escape_ninja(&toml_path.display().to_string())
    ));
    if !default_targets.is_empty() {
      ninja.push(format!("default {}", default_targets.join(" ")));
    } else {
      ninja.push("build all: phony".to_string());
      ninja.push("default all".to_string());
    }
    ninja.push(String::new());
  }

  fs::write(&ninja_path, ninja.join("\n")).map_err(|e| format!("Failed to write build.ninja: {e}"))?;

  Ok(GeneratedProject {
    ninja_path,
    lib_output: if has_built_lib { lib_output } else { None },
    lib_uses_cxx: shared_has_cxx,
    bin_outputs,
    default_bin_name: manifest.package.default_run.clone(),
    example_outputs,
    test_outputs,
  })
}

fn sync_compile_commands(root_dir: &Path, target_dir: &Path, ninja_path: &Path, profile: &str) -> Result<(), String> {
  let compdb_path = target_dir.join("compile_commands.json");
  let output = Command::new("ninja")
    .arg("-f")
    .arg(ninja_path)
    .args(["-t", "compdb", "c_compile", "cxx_compile"])
    .output()
    .map_err(|e| format!("Failed to generate compile_commands.json via ninja: {e}"))?;

  if !output.status.success() {
    return Err(format!(
      "ninja -t compdb failed:\n{}",
      String::from_utf8_lossy(&output.stderr).trim()
    ));
  }

  fs::write(&compdb_path, &output.stdout).map_err(|e| format!("Failed to write compile_commands.json: {e}"))?;

  let root_link = root_dir.join("compile_commands.json");
  let rel_target = PathBuf::from("target").join(profile).join("compile_commands.json");

  if let Ok(meta) = fs::symlink_metadata(&root_link) {
    if meta.file_type().is_symlink() || meta.is_file() {
      fs::remove_file(&root_link).map_err(|e| format!("Failed to replace existing compile_commands.json at root: {e}"))?;
    }
  }

  #[cfg(unix)]
  std::os::unix::fs::symlink(&rel_target, &root_link)
    .map_err(|e| format!("Failed to symlink {} -> {}: {e}", root_link.display(), rel_target.display()))?;

  #[cfg(windows)]
  std::os::windows::fs::symlink_file(&rel_target, &root_link)
    .map_err(|e| format!("Failed to symlink {} -> {}: {e}", root_link.display(), rel_target.display()))?;

  Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_pc_file(
  pc_dir: &Path,
  target_dir: &Path,
  project_dir: &Path,
  pkg_name: &str,
  description: Option<&str>,
  pkg_version: &str,
  lib_kind: &str,
  lib_output: Option<&Path>,
  pub_deps: &[DepSpec],
  priv_deps: &[DepSpec],
  manual_cflags: &[String],
  manual_libs: &[String],
) -> Result<(), String> {
  let pc_path = pc_dir.join(format!("{pkg_name}.pc"));
  let format_req = |deps: &[DepSpec]| -> String {
    deps
      .iter()
      .map(|d| {
        let clauses = translate_version_req(d.version.as_deref());
        if clauses.is_empty() { d.name.clone() } else { format!("{} {}", d.name, clauses.join(" ")) }
      })
      .collect::<Vec<_>>()
      .join(", ")
  };

  let inc_dir = project_dir.join("include");
  let mut cflags_parts = Vec::new();
  if inc_dir.exists() {
    cflags_parts.push(format!("-I{}", inc_dir.display()));
  }
  cflags_parts.extend(manual_cflags.iter().cloned());

  let mut libs_parts = Vec::new();
  if matches!(lib_kind, "static" | "shared") && lib_output.is_some() {
    libs_parts.push(format!("-L{} -l{pkg_name}", target_dir.display()));
  }
  libs_parts.extend(manual_libs.iter().cloned());

  let desc = description.map(str::to_string).unwrap_or_else(|| format!("Generated by Jekt for {pkg_name}"));

  let mut lines = vec![
    format!("prefix={}", target_dir.display()),
    format!("libdir={}", target_dir.display()),
    format!("includedir={}", inc_dir.display()),
    String::new(),
    format!("Name: {pkg_name}"),
    format!("Description: {desc}"),
    format!("Version: {pkg_version}"),
  ];
  let req = format_req(pub_deps);
  if !req.is_empty() {
    lines.push(format!("Requires: {req}"));
  }
  let req_priv = format_req(priv_deps);
  if !req_priv.is_empty() {
    lines.push(format!("Requires.private: {req_priv}"));
  }
  lines.push(format!("Cflags: {}", cflags_parts.join(" ")));
  lines.push(format!("Libs: {}", libs_parts.join(" ")));

  fs::write(&pc_path, lines.join("\n") + "\n").map_err(|e| format!("Failed to write .pc file: {e}"))
}

fn format_missing_example_error(wanted: &str, available: &[(String, PathBuf)]) -> String {
  if available.is_empty() {
    format!("Example target '{wanted}' not found (no examples found under examples/)")
  } else {
    let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
    format!(
      "Example target '{wanted}' not found. Available examples: {}",
      names.join(", ")
    )
  }
}

fn main() {
  if let Err(err) = run() {
    eprintln!("error: {err}");
    std::process::exit(1);
  }
}

fn run() -> Result<(), String> {
  let cli = Cli::parse();

  let (common_opts, mode) = match &cli.command {
    Commands::New(new_args) => return scaffold_new_project(new_args),
    Commands::Init(init_args) => return scaffold_init_project(init_args),
    Commands::Build(b) => (&b.common, "build"),
    Commands::Run(r) => (&r.common, "run"),
    Commands::Test(t) => (&t.common, "test"),
    Commands::Generate(g) => (&g.common, "generate"),
  };

  let cfg = ResolvedBuildConfig::from(common_opts);
  let root_dir = env::current_dir().map_err(|e| e.to_string())?;
  let target_dir = root_dir.join("target").join(&cfg.profile);
  let ninja_path = target_dir.join("build.ninja");
  let compdb_path = target_dir.join("compile_commands.json");
  let root_compdb_link = root_dir.join("compile_commands.json");
  let state_path = target_dir.join(".build_state");

  // 1. Check fingerprint for file additions, deletions, or Jekt.toml updates
  let mut visited = HashSet::new();
  let current_fp = compute_state_fingerprint(&root_dir, &cfg, &mut visited)?;
  let prev_fp = fs::read_to_string(&state_path).unwrap_or_default();

  let need_regen = cfg.force_regen || !ninja_path.exists() || prev_fp.trim() != current_fp;

  let mut shared_pc_dirs = Vec::new();
  let generated = if need_regen {
    let mut workspace_stack = Vec::new();
    let mut workspace_cache = BTreeMap::new();
    let mut included_subninjas = HashSet::new();
    let res = generate_project(
      &root_dir,
      &cfg,
      &mut shared_pc_dirs,
      true,
      &mut workspace_stack,
      &mut workspace_cache,
      &mut included_subninjas,
    )?;
    fs::write(&state_path, format!("{current_fp}\n")).map_err(|e| e.to_string())?;
    Some(res)
  } else {
    None
  };

  // 2. Refresh compile_commands.json and keep project-root symlink synced to active profile
  if need_regen || !compdb_path.exists() || fs::symlink_metadata(&root_compdb_link).is_err() {
    sync_compile_commands(&root_dir, &target_dir, &ninja_path, &cfg.profile)?;
  }

  if mode == "generate" {
    return Ok(());
  }

  // 3. Invoke Ninja
  let mut ninja_cmd = Command::new("ninja");
  ninja_cmd.arg("-f").arg(&ninja_path);
  let excludes = read_manifest_excludes(&root_dir);

  if mode == "test" {
    let test_targets: Vec<PathBuf> = if let Some(project) = &generated {
      project.test_outputs.clone()
    } else {
      let manifest = load_manifest(&root_dir)?;
      let files = scan_project_files(&root_dir, &excludes);
      resolve_test_targets(&root_dir, &target_dir, &manifest, &files)
        .into_values()
        .map(|(_, out)| out)
        .collect()
    };
    if test_targets.is_empty() {
      println!("No test files found (place test sources under tests/)");
      return Ok(());
    }
    ninja_cmd.args(&test_targets);
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Test build failed".to_string());
    }
    for bin in test_targets {
      println!("Running test: {}", bin.display());
      let t_status = Command::new(&bin).status().map_err(|e| format!("Failed to run test ({}): {e}", bin.display()))?;
      if !t_status.success() {
        return Err(format!("Test failed: {}", bin.display()));
      }
    }
  } else if mode == "build" {
    let build_args = match &cli.command {
      Commands::Build(b) => b,
      _ => unreachable!(),
    };

    if build_args.example.is_some() || build_args.examples {
      let examples: Vec<(String, PathBuf)> = if let Some(project) = &generated {
        project.example_outputs.clone()
      } else {
        let manifest = load_manifest(&root_dir)?;
        resolve_example_targets(&root_dir, &target_dir, &manifest, &excludes)
          .into_iter()
          .map(|(name, (_, out))| (name, out))
          .collect()
      };

      if let Some(ref wanted) = build_args.example {
        let target_ex = examples
          .iter()
          .find(|(name, _)| name == wanted)
          .map(|(_, path)| path)
          .ok_or_else(|| format_missing_example_error(wanted, &examples))?;
        ninja_cmd.arg(target_ex);
      } else if build_args.examples {
        if examples.is_empty() {
          println!("No example files found (place example sources under examples/)");
          return Ok(());
        }
        for (_, path) in &examples {
          ninja_cmd.arg(path);
        }
      }
    }

    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }
  } else {
    // mode == "run"
    let run_args = match &cli.command {
      Commands::Run(r) => r,
      _ => unreachable!(),
    };

    let target_bin: PathBuf = if let Some(ref wanted_example) = run_args.example {
      let examples: Vec<(String, PathBuf)> = if let Some(project) = &generated {
        project.example_outputs.clone()
      } else {
        let manifest = load_manifest(&root_dir)?;
        resolve_example_targets(&root_dir, &target_dir, &manifest, &excludes)
          .into_iter()
          .map(|(name, (_, out))| (name, out))
          .collect()
      };

      examples
        .iter()
        .find(|(name, _)| name == wanted_example)
        .map(|(_, path)| path.clone())
        .ok_or_else(|| format_missing_example_error(wanted_example, &examples))?
    } else {
      let (bins, default_run): (Vec<(String, PathBuf)>, Option<String>) = if let Some(project) = &generated {
        (project.bin_outputs.clone(), project.default_bin_name.clone())
      } else {
        let manifest = load_manifest(&root_dir)?;
        let files = scan_project_files(&root_dir, &excludes);
        let bin_list: Vec<(String, PathBuf)> = resolve_bin_targets(&root_dir, &manifest, &files)
          .into_iter()
          .map(|b| {
            let path = target_dir.join(&b.name);
            (b.name, path)
          })
          .collect();
        (bin_list, manifest.package.default_run.clone())
      };

      let wanted = run_args.bin.as_ref().or(default_run.as_ref());
      if let Some(target_name) = wanted {
        bins
          .iter()
          .find(|(name, _)| name == target_name)
          .map(|(_, path)| path.clone())
          .ok_or_else(|| format!("Binary target '{target_name}' not found"))?
      } else {
        bins
          .first()
          .map(|(_, path)| path.clone())
          .ok_or_else(|| "No executable binary target found".to_string())?
      }
    };

    ninja_cmd.arg(&target_bin);
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }

    let r_status = Command::new(&target_bin)
      .args(&run_args.args)
      .status()
      .map_err(|e| format!("Failed to execute binary: {e}"))?;
    if !r_status.success() {
      return Err(format!("Process exited with non-zero status: {r_status}"));
    }
  }

  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_nanos();
      let pid = std::process::id();
      let path = env::temp_dir().join(format!("jekt-test-{tag}-{pid}-{nanos}"));
      fs::create_dir_all(&path).expect("create temp dir");
      Self(path)
    }

    fn path(&self) -> &Path {
      &self.0
    }
  }

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn write_file(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
      fs::create_dir_all(parent).expect("create parent dir");
    }
    fs::write(path, contents).expect("write temp file");
  }

  fn parse_manifest(raw: &str) -> Manifest {
    toml::from_str(raw).expect("parse test manifest")
  }

  fn minimal_manifest(extra: &str) -> String {
    format!("[package]\nname = \"demo\"\nversion = \"0.1.0\"\nstd = \"c++23\"\nc-std = \"c17\"\n\n{extra}")
  }

  fn test_cfg(profile: &str) -> ResolvedBuildConfig {
    ResolvedBuildConfig {
      profile: profile.to_string(),
      features: Vec::new(),
      no_default_features: false,
      force_regen: false,
      pkgconf_bin: "pkgconf".to_string(),
      cli_cc: None,
      cli_cxx: None,
    }
  }

  fn generate_with_cfg(root: &Path, cfg: &ResolvedBuildConfig) -> Result<GeneratedProject, String> {
    let mut shared_pc_dirs = Vec::new();
    let mut workspace_stack = Vec::new();
    let mut workspace_cache = BTreeMap::new();
    let mut included_subninjas = HashSet::new();
    generate_project(
      root,
      cfg,
      &mut shared_pc_dirs,
      true,
      &mut workspace_stack,
      &mut workspace_cache,
      &mut included_subninjas,
    )
  }

  #[test]
  fn lto_flag_selection_matches_compiler_family() {
    assert_eq!(LtoSetting::Bool(false).as_flag(true), None);
    assert_eq!(LtoSetting::Bool(false).as_flag(false), None);
    assert_eq!(LtoSetting::Bool(true).as_flag(false).as_deref(), Some("-flto"));
    assert_eq!(LtoSetting::Mode("off".to_string()).as_flag(false), None);
    assert_eq!(LtoSetting::Mode("false".to_string()).as_flag(true), None);
    assert_eq!(
      LtoSetting::Mode("thin".to_string()).as_flag(true).as_deref(),
      Some("-flto=thin")
    );
    assert_eq!(LtoSetting::Mode("thin".to_string()).as_flag(false).as_deref(), Some("-flto"));
    assert_eq!(
      LtoSetting::Mode("auto".to_string()).as_flag(false).as_deref(),
      Some("-flto=auto")
    );
    assert_eq!(LtoSetting::Mode("auto".to_string()).as_flag(true).as_deref(), Some("-flto"));
    assert_eq!(LtoSetting::Mode("full".to_string()).as_flag(false).as_deref(), Some("-flto"));
  }

  #[test]
  fn gcc_thin_warning_child() {
    let Some(root) = env::var_os("JEKT_TEST_GCC_THIN_ROOT") else {
      return;
    };
    generate_with_cfg(&PathBuf::from(root), &test_cfg("release")).expect("generate thin LTO test project");
  }

  #[test]
  fn gcc_thin_falls_back_and_warns() {
    let tmp = TempDir::new("thin-warning");
    let manifest = minimal_manifest(
      "[profile.release]\nlto = \"thin\"\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n",
    );
    write_file(&tmp.path().join("Jekt.toml"), &manifest);

    let exe = env::current_exe().expect("current test executable");
    let output = Command::new(exe)
      .args(["--exact", "--nocapture", "tests::gcc_thin_warning_child"])
      .env("JEKT_TEST_GCC_THIN_ROOT", tmp.path())
      .output()
      .expect("run child test");
    assert!(
      output.status.success(),
      "child test failed: {}",
      String::from_utf8_lossy(&output.stderr)
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      stderr.contains("warning: lto = \"thin\" is not supported by GCC; falling back to -flto"),
      "expected thin LTO warning, got: {stderr}"
    );
    let ninja = fs::read_to_string(tmp.path().join("target/release/build.ninja")).expect("read build.ninja");
    assert!(ninja.contains("-flto"));
    assert!(!ninja.contains("-flto=thin"));
  }

  #[test]
  fn ar_selection_priority_after_profile_resolution() {
    let explicit = TempDir::new("ar-explicit");
    write_file(
      &explicit.path().join("Jekt.toml"),
      &minimal_manifest(
        "[profile.release]\nlto = true\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\nar = \"custom-ar\"\n",
      ),
    );
    let explicit_project = generate_with_cfg(explicit.path(), &test_cfg("release")).expect("generate explicit ar");
    let explicit_ninja = fs::read_to_string(explicit_project.ninja_path).expect("read explicit ar ninja");
    assert!(explicit_ninja.contains("\nar = custom-ar\n"));

    let lto = TempDir::new("ar-lto");
    write_file(
      &lto.path().join("Jekt.toml"),
      &minimal_manifest("[profile.release]\nlto = true\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n"),
    );
    let lto_project = generate_with_cfg(lto.path(), &test_cfg("release")).expect("generate LTO ar");
    let lto_ninja = fs::read_to_string(lto_project.ninja_path).expect("read LTO ar ninja");
    let expected_lto_ar = if find_in_path("gcc-ar").is_some() {
      "gcc-ar"
    } else if find_in_path("llvm-ar").is_some() {
      "llvm-ar"
    } else {
      "ar"
    };
    assert!(lto_ninja.contains(&format!("\nar = {expected_lto_ar}\n")));

    let no_lto = TempDir::new("ar-no-lto");
    write_file(
      &no_lto.path().join("Jekt.toml"),
      &minimal_manifest(
        "[profile.release]\nlto = false\n\n[toolchain]\ncc = \"jekt-missing-cc\"\ncxx = \"jekt-missing-cxx\"\n",
      ),
    );
    let no_lto_project = generate_with_cfg(no_lto.path(), &test_cfg("release")).expect("generate non-LTO ar");
    let no_lto_ninja = fs::read_to_string(no_lto_project.ninja_path).expect("read non-LTO ar ninja");
    assert!(no_lto_ninja.contains("\nar = ar\n"));
  }

  #[test]
  fn quote_ninja_shell_arg_preserves_spaces_and_escapes_specials() {
    assert_eq!(quote_ninja_shell_arg("plain"), "'plain'");
    assert_eq!(quote_ninja_shell_arg("two words"), "'two words'");
    assert_eq!(quote_ninja_shell_arg("a'b"), "'a'\\''b'");
    assert_eq!(quote_ninja_shell_arg("$HOME"), "'$$HOME'");
    assert_eq!(quote_ninja_shell_arg("x y$z'q"), "'x y$$z'\\''q'");
  }

  #[test]
  fn regenerate_ninja_quotes_forwarded_arguments() {
    let tmp = TempDir::new("regen-quote");
    write_file(&tmp.path().join("Jekt.toml"), &minimal_manifest(""));
    let cfg = ResolvedBuildConfig {
      profile: "dev".to_string(),
      features: vec!["feat one".to_string(), "two".to_string()],
      no_default_features: true,
      force_regen: false,
      pkgconf_bin: "pkg$conf".to_string(),
      cli_cc: Some("cc path$1".to_string()),
      cli_cxx: Some("cxx'tool".to_string()),
    };
    let project = generate_with_cfg(tmp.path(), &cfg).expect("generate regen test project");
    let ninja = fs::read_to_string(project.ninja_path).expect("read regen build.ninja");
    let expected = "command = $self_exe generate --profile 'dev' --force --pkgconf 'pkg$$conf' --features 'feat one,two' --no-default-features --cc 'cc path$$1' --cxx 'cxx'\\''tool'";
    assert!(ninja.contains(expected), "missing quoted regen command in:\n{ninja}");
  }

  #[test]
  fn resolve_bin_targets_merges_conventions_and_explicit_bins() {
    let project_dir = Path::new("/tmp/jekt-resolve-bins");
    let files = ProjectFiles {
      src_sources: vec![project_dir.join("src/main.cc")],
      bin_convention_sources: vec![project_dir.join("src/bin/tool.cc")],
      ..Default::default()
    };

    let inferred = resolve_bin_targets(project_dir, &parse_manifest("[package]\nname = \"demo\"\n"), &files);
    let inferred_names: Vec<&str> = inferred.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(inferred_names, vec!["demo", "tool"]);
    assert_eq!(inferred[0].path, "src/main.cc");
    assert_eq!(inferred[1].path, "src/bin/tool.cc");

    let explicit_manifest =
      parse_manifest("[package]\nname = \"demo\"\n\n[[bin]]\nname = \"custom\"\npath = \"src/custom.cc\"\n");
    let explicit = resolve_bin_targets(project_dir, &explicit_manifest, &files);
    let explicit_names: Vec<&str> = explicit.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(explicit_names, vec!["custom", "tool"]);
  }

  #[test]
  fn resolve_example_targets_includes_discovered_and_explicit_entries() {
    let tmp = TempDir::new("resolve-examples");
    write_file(&tmp.path().join("examples/auto.cc"), "int main() { return 0; }\n");
    write_file(&tmp.path().join("examples/nested/main.cc"), "int main() { return 0; }\n");
    write_file(&tmp.path().join("override.cc"), "int main() { return 1; }\n");
    write_file(&tmp.path().join("custom.cc"), "int main() { return 2; }\n");
    let manifest = parse_manifest(
      "[package]\nname = \"demo\"\n\n[[example]]\nname = \"custom\"\npath = \"custom.cc\"\n\n[[example]]\nname = \"auto\"\npath = \"override.cc\"\n",
    );
    let target_dir = tmp.path().join("target/dev");
    let entries = resolve_example_targets(tmp.path(), &target_dir, &manifest, &[]);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries["auto"].0, tmp.path().join("override.cc"));
    assert_eq!(entries["auto"].1, target_dir.join("examples/auto"));
    assert_eq!(entries["custom"].0, tmp.path().join("custom.cc"));
    assert_eq!(entries["nested"].0, tmp.path().join("examples/nested/main.cc"));
    assert_eq!(entries["nested"].1, target_dir.join("examples/nested"));
  }

  #[test]
  fn resolve_test_targets_includes_explicit_and_overrides_stem_entries() {
    let project_dir = Path::new("/tmp/jekt-resolve-tests");
    let target_dir = Path::new("/tmp/jekt-resolve-tests/target/dev");
    let files = ProjectFiles {
      test_sources: vec![project_dir.join("tests/basic_test.cc"), project_dir.join("tests/other.cc")],
      ..Default::default()
    };
    let manifest = parse_manifest(
      "[package]\nname = \"demo\"\n\n[[test]]\nname = \"explicit\"\npath = \"tests/custom.cc\"\n\n[[test]]\nname = \"basic_test\"\npath = \"tests/override.cc\"\n",
    );
    let entries = resolve_test_targets(project_dir, target_dir, &manifest, &files);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries["basic_test"].0, project_dir.join("tests/override.cc"));
    assert_eq!(entries["basic_test"].1, target_dir.join("tests/basic_test"));
    assert_eq!(entries["explicit"].0, project_dir.join("tests/custom.cc"));
    assert_eq!(entries["explicit"].1, target_dir.join("tests/explicit"));
    assert_eq!(entries["other"].0, project_dir.join("tests/other.cc"));
  }

  fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
  }

  fn write_file_with_mode(path: &Path, contents: &str, mode: u32) {
    write_file(path, contents);
    #[cfg(unix)]
    {
      use std::os::unix::fs::PermissionsExt;
      fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("set permissions");
    }
    #[cfg(not(unix))]
    {
      let _ = mode;
    }
  }

  #[test]
  fn is_executable_file_checks_file_type_and_permissions() {
    let tmp = TempDir::new("executable-file");
    let executable = tmp.path().join("run.sh");
    let plain = tmp.path().join("plain.txt");
    let directory = tmp.path().join("subdir");
    write_file_with_mode(&executable, "#!/bin/sh\n", 0o755);
    write_file_with_mode(&plain, "data\n", 0o644);
    fs::create_dir_all(&directory).expect("create directory");

    assert!(is_executable_file(&executable));
    assert!(!is_executable_file(&plain));
    assert!(!is_executable_file(&directory));
    assert!(!is_executable_file(&tmp.path().join("missing")));
  }

  #[test]
  fn find_in_path_handles_slash_paths_without_mutating_path() {
    let tmp = TempDir::new("find-in-path");
    let executable = tmp.path().join("tool-exe");
    let plain = tmp.path().join("tool-plain");
    write_file_with_mode(&executable, "#!/bin/sh\n", 0o755);
    write_file_with_mode(&plain, "data\n", 0o644);
    let executable_arg = executable.to_string_lossy().into_owned();
    let plain_arg = plain.to_string_lossy().into_owned();
    let missing_arg = tmp.path().join("missing").to_string_lossy().into_owned();

    assert_eq!(find_in_path(&executable_arg), Some(executable));
    assert_eq!(find_in_path(&plain_arg), None);
    assert_eq!(find_in_path(&missing_arg), None);
  }

  #[test]
  fn split_shell_flags_handles_quotes_escapes_and_errors() {
    assert_eq!(
      split_shell_flags(r#"-I"/a b" foo'bar baz'"#).expect("tokenize"),
      strings(&["-I/a b", "foobar baz"])
    );
    assert_eq!(
      split_shell_flags(r#"foo\ bar baz"#).expect("tokenize"),
      strings(&["foo bar", "baz"])
    );
    assert_eq!(split_shell_flags("\"\" '' ").expect("tokenize"), strings(&["", ""]));
    assert_eq!(split_shell_flags("a\"\"b").expect("tokenize"), strings(&["ab"]));
    assert_eq!(split_shell_flags(r#""a\"b""#).expect("tokenize"), strings(&["a\"b"]));
    assert_eq!(split_shell_flags(r#""a\\b""#).expect("tokenize"), strings(&["a\\b"]));
    assert_eq!(split_shell_flags(r#""a\$b""#).expect("tokenize"), strings(&["a$b"]));
    assert_eq!(split_shell_flags(r#""a\`b""#).expect("tokenize"), strings(&["a`b"]));
    assert_eq!(split_shell_flags(r#""a\xb""#).expect("tokenize"), strings(&["a\\xb"]));
    assert_eq!(
      split_shell_flags("héllo 世界 \"ç a\"").expect("tokenize"),
      strings(&["héllo", "世界", "ç a"])
    );
    assert!(split_shell_flags("   ").expect("tokenize").is_empty());

    let single = split_shell_flags("'unterminated").expect_err("unclosed single quote");
    assert!(single.contains("single quote"), "unexpected error: {single}");
    let double = split_shell_flags(r#""unterminated"#).expect_err("unclosed double quote");
    assert!(double.contains("double quote"), "unexpected error: {double}");
    let trailing = split_shell_flags(r#"foo\"#).expect_err("trailing backslash");
    assert!(trailing.contains("backslash"), "unexpected error: {trailing}");
    let trailing_double = split_shell_flags(r#""foo\"#).expect_err("trailing double-quoted backslash");
    assert!(trailing_double.contains("backslash"), "unexpected error: {trailing_double}");
  }

  #[test]
  fn format_ninja_shell_flags_quotes_only_when_needed() {
    let flags = strings(&["-O3", "-Wall", "-I/usr/include", "-I/a b", "-Wl,-rpath,$ORIGIN", "a'b", ""]);
    assert_eq!(
      format_ninja_shell_flags(&flags),
      "-O3 -Wall -I/usr/include '-I/a b' '-Wl,-rpath,$$ORIGIN' 'a'\\''b' ''"
    );
    for token in [
      "a\"b", "a\\b", "a$b", "a`b", "a;b", "a&b", "a|b", "a<b", "a>b", "a(b", "a)b", "a*b", "a?b", "a#b", "a~b", "a!b",
    ] {
      let formatted = format_ninja_shell_flags(&[token.to_string()]);
      assert!(
        formatted.starts_with('\'') && formatted.ends_with('\''),
        "token {token:?} was not quoted: {formatted}"
      );
    }
  }

  #[test]
  fn is_path_excluded_matches_project_relative_posix_globs() {
    let project_dir = Path::new("/proj");
    let excluded = |rel: &str, patterns: &[&str]| {
      let path = project_dir.join(rel);
      let excludes: Vec<String> = patterns.iter().map(|pattern| (*pattern).to_string()).collect();
      is_path_excluded(project_dir, &path, &excludes)
    };

    assert!(excluded("src/a.cc", &["src/*.cc"]));
    assert!(!excluded("src/sub/a.cc", &["src/*.cc"]));
    assert!(excluded("src/wip.cc", &["src/**/wip.cc"]));
    assert!(excluded("src/a/b/wip.cc", &["src/**/wip.cc"]));
    assert!(excluded("src/a/b/leaf.cc", &["src/**"]));
    assert!(!excluded("other/a/b/leaf.cc", &["src/**"]));
    assert!(excluded("src/foo.cc", &["src/f?o.cc"]));
    assert!(!excluded("src/fo.cc", &["src/f?o.cc"]));
    assert!(!excluded("src/f/oo.cc", &["src/f?o.cc"]));
    assert!(excluded("src/gen", &["src/gen/"]));
    assert!(excluded("src/gen/a.cc", &["src/gen/"]));
    assert!(!excluded("src/generated/a.cc", &["src/gen/"]));
    assert!(excluded("src/gen2", &["src/gen*/"]));
    assert!(excluded("src/generated/a.cc", &["src/gen*/"]));
    assert!(!excluded("src/builder.cc", &["build"]));
    assert!(!excluded("src/generated/a.cc", &["src/gen"]));
    assert!(!excluded("src/a.cc", &["", ".", "./"]));
    assert!(excluded(r"src\gen\file.cc", &["src/gen/"]));
    assert!(excluded("src/gen/file.cc", &[r"src\gen\"]));
    assert!(excluded("./src//gen//file.cc", &["src/gen/"]));
    assert!(excluded("src/日本語.cc", &["src/日本語.cc"]));
    assert!(excluded("src/日本語.cc", &["src/*.cc"]));
    assert!(excluded("src/日.cc", &["src/?.cc"]));
    assert!(!is_path_excluded(
      project_dir,
      Path::new("/other/src/a.cc"),
      &["**".to_string()]
    ));
  }

  #[test]
  fn inline_moc_detection_skips_comments_strings_and_word_fragments() {
    let tmp = TempDir::new("inline-moc-detect");
    let source = tmp.path().join("foo.cc");
    write_file(
      &source,
      "// Q_OBJECT\n/* Q_OBJECT */\nconst char* s = \"Q_OBJECT\";\n#include \"foo.moc\"\n",
    );
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { MY_Q_OBJECT Q_OBJECT_FAKE };\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { Q_OBJECT };\n  #   include   \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "class X { Q_GADGET };\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "namespace N { Q_NAMESPACE }\n#include \"foo.moc\"\n");
    assert_eq!(detect_inline_moc(&source), Some("foo.moc".to_string()));

    write_file(&source, "class X { Q_OBJECT };\n#include \"bar.moc\"\n");
    assert_eq!(detect_inline_moc(&source), None);

    write_file(&source, "class X { Q_OBJECT };\n#include \"moc_foo.cpp\"\n");
    assert_eq!(detect_inline_moc(&source), None);
  }

  #[test]
  fn scan_project_files_sorts_inline_moc_sources_and_ignores_headers_and_c_files() {
    let tmp = TempDir::new("inline-moc-scan");
    let root = tmp.path();
    write_file(
      &root.join("include/foo.hpp"),
      "#pragma once\nclass H { Q_OBJECT };\n#include \"foo.moc\"\n",
    );
    write_file(
      &root.join("src/z/widget.cc"),
      "class Z { Q_OBJECT };\n#include \"widget.moc\"\n",
    );
    write_file(
      &root.join("src/a/widget.cc"),
      "class A { Q_OBJECT };\n#include \"widget.moc\"\n",
    );
    write_file(
      &root.join("src/bin/tool.cc"),
      "class T { Q_OBJECT };\n#include \"tool.moc\"\n",
    );
    write_file(&root.join("src/ignore.c"), "Q_OBJECT\n#include \"ignore.moc\"\n");

    let files = scan_project_files(root, &[]);
    assert!(files.moc_headers.contains(&root.join("include/foo.hpp")));
    assert_eq!(
      files.moc_inline,
      vec![
        (root.join("src/a/widget.cc"), "widget.moc".to_string()),
        (root.join("src/bin/tool.cc"), "tool.moc".to_string()),
        (root.join("src/z/widget.cc"), "widget.moc".to_string()),
      ]
    );
  }
}
