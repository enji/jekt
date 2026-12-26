use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::cli::ProjectTemplate;
use crate::scanner::{C_EXTS, CPP_EXTS};

pub(crate) const VALID_TEMPLATES: &[&str] = &[
  "bin",
  "lib",
  "header-only",
  "qt6-app",
  "qt6-lib",
  "qt5-app",
  "qt5-lib",
  "c-bin",
  "c-lib",
  "mixed",
];

pub(crate) const MAIN_TEMPLATES: &[&str] = &["bin", "c-bin", "mixed", "qt6-app", "qt5-app"];

pub(crate) const VALID_TEST_FRAMEWORKS: &[&str] = &["none", "doctest", "catch2", "gtest", "qt-test"];

pub(crate) const DEFAULT_TEST_FRAMEWORK: TestFramework = TestFramework::None;

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct UserConfig {
  #[serde(default)]
  pub(crate) new: Option<NewSection>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewSection {
  pub(crate) test_framework: Option<String>,
  pub(crate) main: Option<MainConfig>,
  #[serde(default)]
  pub(crate) files: Vec<ExtraFileConfig>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct MainConfig {
  pub(crate) extension: Option<String>,
  pub(crate) content: Option<String>,
  pub(crate) source: Option<String>,
  pub(crate) interpolate: Option<bool>,
  pub(crate) templates: Option<Vec<String>>,
  pub(crate) bin: Option<MainOverride>,
  #[serde(rename = "c-bin")]
  pub(crate) c_bin: Option<MainOverride>,
  pub(crate) mixed: Option<MainOverride>,
  #[serde(rename = "qt6-app")]
  pub(crate) qt6_app: Option<MainOverride>,
  #[serde(rename = "qt5-app")]
  pub(crate) qt5_app: Option<MainOverride>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct MainOverride {
  pub(crate) extension: Option<String>,
  pub(crate) content: Option<String>,
  pub(crate) source: Option<String>,
  pub(crate) interpolate: Option<bool>,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExtraFileConfig {
  pub(crate) path: String,
  pub(crate) content: Option<String>,
  pub(crate) source: Option<String>,
  pub(crate) templates: Option<Vec<String>>,
  #[serde(default)]
  pub(crate) executable: bool,
  pub(crate) when_exists: Option<String>,
  #[serde(default)]
  pub(crate) interpolate: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TemplateKind {
  Bin,
  Lib,
  HeaderOnly,
  Qt6App,
  Qt6Lib,
  Qt5App,
  Qt5Lib,
  CBin,
  CLib,
  Mixed,
}

impl TemplateKind {
  pub(crate) fn from_name(name: &str) -> Option<Self> {
    match name {
      "bin" => Some(Self::Bin),
      "lib" => Some(Self::Lib),
      "header-only" => Some(Self::HeaderOnly),
      "qt6-app" => Some(Self::Qt6App),
      "qt6-lib" => Some(Self::Qt6Lib),
      "qt5-app" => Some(Self::Qt5App),
      "qt5-lib" => Some(Self::Qt5Lib),
      "c-bin" => Some(Self::CBin),
      "c-lib" => Some(Self::CLib),
      "mixed" => Some(Self::Mixed),
      _ => None,
    }
  }

  pub(crate) fn as_str(self) -> &'static str {
    match self {
      Self::Bin => "bin",
      Self::Lib => "lib",
      Self::HeaderOnly => "header-only",
      Self::Qt6App => "qt6-app",
      Self::Qt6Lib => "qt6-lib",
      Self::Qt5App => "qt5-app",
      Self::Qt5Lib => "qt5-lib",
      Self::CBin => "c-bin",
      Self::CLib => "c-lib",
      Self::Mixed => "mixed",
    }
  }

  pub(crate) fn is_main_bearing(self) -> bool {
    matches!(self, Self::Bin | Self::CBin | Self::Mixed | Self::Qt6App | Self::Qt5App)
  }

  pub(crate) fn is_c(self) -> bool {
    matches!(self, Self::CBin | Self::CLib)
  }

  pub(crate) fn is_qt(self) -> bool {
    matches!(self, Self::Qt6App | Self::Qt6Lib | Self::Qt5App | Self::Qt5Lib)
  }

  pub(crate) fn qt_major(self) -> Option<&'static str> {
    match self {
      Self::Qt6App | Self::Qt6Lib => Some("6"),
      Self::Qt5App | Self::Qt5Lib => Some("5"),
      _ => None,
    }
  }

  pub(crate) fn default_main_extension(self) -> Option<&'static str> {
    if !self.is_main_bearing() {
      None
    } else if self.is_c() {
      Some("c")
    } else {
      Some("cc")
    }
  }
}

impl From<ProjectTemplate> for TemplateKind {
  fn from(template: ProjectTemplate) -> Self {
    match template {
      ProjectTemplate::Bin => Self::Bin,
      ProjectTemplate::Lib => Self::Lib,
      ProjectTemplate::HeaderOnly => Self::HeaderOnly,
      ProjectTemplate::Qt6App => Self::Qt6App,
      ProjectTemplate::Qt6Lib => Self::Qt6Lib,
      ProjectTemplate::Qt5App => Self::Qt5App,
      ProjectTemplate::Qt5Lib => Self::Qt5Lib,
      ProjectTemplate::CBin => Self::CBin,
      ProjectTemplate::CLib => Self::CLib,
      ProjectTemplate::Mixed => Self::Mixed,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TestFramework {
  None,
  Doctest,
  Catch2,
  Gtest,
  QtTest,
}

impl TestFramework {
  pub(crate) fn parse(raw: &str) -> Result<Self, String> {
    match raw {
      "none" => Ok(Self::None),
      "doctest" => Ok(Self::Doctest),
      "catch2" => Ok(Self::Catch2),
      "gtest" => Ok(Self::Gtest),
      "qt-test" => Ok(Self::QtTest),
      other => Err(format!(
        "Invalid test framework '{other}' (valid values: {})",
        VALID_TEST_FRAMEWORKS.join(", ")
      )),
    }
  }

  pub(crate) fn as_str(self) -> &'static str {
    match self {
      Self::None => "none",
      Self::Doctest => "doctest",
      Self::Catch2 => "catch2",
      Self::Gtest => "gtest",
      Self::QtTest => "qt-test",
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WhenExists {
  Error,
  Skip,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedMain {
  pub(crate) extension: String,
  pub(crate) content: Option<Vec<u8>>,
  pub(crate) customized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedExtraFile {
  pub(crate) path: String,
  pub(crate) content: Vec<u8>,
  pub(crate) executable: bool,
  pub(crate) when_exists: WhenExists,
}

#[derive(Debug, Clone)]
pub(crate) struct LoadedConfig {
  pub(crate) config: UserConfig,
  pub(crate) base_dir: PathBuf,
}

pub(crate) fn config_path(
  explicit: Option<&Path>,
  no_user_config: bool,
  xdg_config_home: Option<&OsStr>,
  home: Option<&OsStr>,
) -> Option<(PathBuf, bool)> {
  if let Some(path) = explicit {
    return Some((path.to_path_buf(), true));
  }
  if no_user_config {
    return None;
  }
  if let Some(xdg) = xdg_config_home.filter(|value| !value.is_empty()) {
    let xdg_path = Path::new(xdg);
    if xdg_path.is_absolute() {
      return Some((xdg_path.join("jekt").join("config.toml"), false));
    }
  }
  if let Some(home) = home.filter(|value| !value.is_empty()) {
    return Some((Path::new(home).join(".config").join("jekt").join("config.toml"), false));
  }
  None
}

pub(crate) fn load_config(
  explicit: Option<&Path>,
  no_user_config: bool,
  xdg_config_home: Option<&OsStr>,
  home: Option<&OsStr>,
) -> Result<Option<LoadedConfig>, String> {
  let Some((path, is_explicit)) = config_path(explicit, no_user_config, xdg_config_home, home) else {
    return Ok(None);
  };
  load_config_from(&path, is_explicit)
}

fn load_config_from(path: &Path, is_explicit: bool) -> Result<Option<LoadedConfig>, String> {
  match fs::symlink_metadata(path) {
    Ok(_) => {}
    Err(e) if e.kind() == ErrorKind::NotFound => {
      if is_explicit {
        return Err(format!("Config file '{}' does not exist", path.display()));
      }
      return Ok(None);
    }
    Err(e) => return Err(format!("Failed to read config file '{}': {e}", path.display())),
  }
  let metadata = fs::metadata(path).map_err(|e| format!("Failed to read config file '{}': {e}", path.display()))?;
  if !metadata.is_file() {
    return Err(format!("Config path '{}' is not a regular file", path.display()));
  }
  let raw = fs::read_to_string(path).map_err(|e| format!("Failed to read config file '{}': {e}", path.display()))?;
  let config: UserConfig =
    toml::from_str(&raw).map_err(|e| format!("Failed to parse config file '{}': {e}", path.display()))?;
  let canonical = fs::canonicalize(path).map_err(|e| format!("Failed to resolve config file '{}': {e}", path.display()))?;
  let base_dir = canonical.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
  Ok(Some(LoadedConfig { config, base_dir }))
}

fn expand_home_path(raw: &str, home: Option<&OsStr>) -> Result<PathBuf, String> {
  if raw == "~" || raw.starts_with("~/") {
    let Some(home) = home.filter(|value| !value.is_empty()) else {
      return Err(format!("Cannot expand '~' in '{raw}': HOME is not set or empty"));
    };
    let home_path = Path::new(home);
    if raw == "~" {
      return Ok(home_path.to_path_buf());
    }
    return Ok(home_path.join(&raw[2..]));
  }
  Ok(PathBuf::from(raw))
}

fn read_source_bytes(raw: &str, base_dir: &Path, home: Option<&OsStr>) -> Result<Vec<u8>, String> {
  let expanded = expand_home_path(raw, home)?;
  let path = if expanded.is_absolute() { expanded } else { base_dir.join(expanded) };
  let metadata = fs::metadata(&path).map_err(|e| format!("Failed to read source file '{}': {e}", path.display()))?;
  if !metadata.is_file() {
    return Err(format!("Source path '{}' is not a regular file", path.display()));
  }
  fs::read(&path).map_err(|e| format!("Failed to read source file '{}': {e}", path.display()))
}

fn interpolate_text(text: String, pkg_name: &str, interpolate: bool) -> String {
  if interpolate { text.replace("{{name}}", pkg_name) } else { text }
}

fn interpolate_bytes(bytes: Vec<u8>, raw_source: &str, pkg_name: &str, interpolate: bool) -> Result<Vec<u8>, String> {
  if !interpolate {
    return Ok(bytes);
  }
  let text = String::from_utf8(bytes)
    .map_err(|_| format!("Source file '{raw_source}' is not valid UTF-8 (required for interpolate = true)"))?;
  Ok(text.replace("{{name}}", pkg_name).into_bytes())
}

fn normalize_extension(raw: &str, context: &str) -> Result<String, String> {
  let stripped = raw.strip_prefix('.').unwrap_or(raw);
  if stripped.is_empty()
    || stripped.starts_with('.')
    || stripped.contains('.')
    || stripped.contains('/')
    || stripped.contains('\\')
    || stripped.chars().any(char::is_whitespace)
  {
    return Err(format!("Invalid extension '{raw}' in {context}"));
  }
  if !C_EXTS.contains(&stripped) && !CPP_EXTS.contains(&stripped) {
    return Err(format!(
      "Unsupported extension '{raw}' in {context} (supported C: {}; C++: {})",
      C_EXTS.join(", "),
      CPP_EXTS.join(", ")
    ));
  }
  Ok(stripped.to_string())
}

fn is_c_extension(ext: &str) -> bool {
  C_EXTS.contains(&ext)
}

pub(crate) fn normalize_file_path(raw: &str) -> Result<String, String> {
  if raw.is_empty() {
    return Err("Invalid [[new.files]] path: path must not be empty".to_string());
  }
  if raw.contains('\0') {
    return Err(format!("Invalid [[new.files]] path '{raw}': NUL bytes are not allowed"));
  }
  let normalized = raw.replace('\\', "/");
  let bytes = normalized.as_bytes();
  if normalized.starts_with('/') {
    return Err(format!("Invalid [[new.files]] path '{raw}': path must be relative"));
  }
  if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
    return Err(format!(
      "Invalid [[new.files]] path '{raw}': Windows drive prefixes are not allowed"
    ));
  }
  if normalized.ends_with('/') {
    return Err(format!("Invalid [[new.files]] path '{raw}': path must not end with '/'"));
  }
  let mut components = Vec::new();
  for part in normalized.split('/') {
    if part.is_empty() {
      return Err(format!("Invalid [[new.files]] path '{raw}': empty path segment"));
    }
    if part == "." {
      return Err(format!(
        "Invalid [[new.files]] path '{raw}': '.' path segments are not allowed"
      ));
    }
    if part.contains("..") {
      return Err(format!("Invalid [[new.files]] path '{raw}': '..' is not allowed"));
    }
    if part == ".git" {
      return Err(format!("Invalid [[new.files]] path '{raw}': .git is not allowed"));
    }
    components.push(part);
  }
  Ok(components.join("/"))
}

fn main_override_for(main: &MainConfig, template: TemplateKind) -> Option<&MainOverride> {
  match template {
    TemplateKind::Bin => main.bin.as_ref(),
    TemplateKind::CBin => main.c_bin.as_ref(),
    TemplateKind::Mixed => main.mixed.as_ref(),
    TemplateKind::Qt6App => main.qt6_app.as_ref(),
    TemplateKind::Qt5App => main.qt5_app.as_ref(),
    _ => None,
  }
}

fn main_overrides(main: &MainConfig) -> Vec<(TemplateKind, &MainOverride)> {
  let mut out = Vec::new();
  if let Some(cfg) = main.bin.as_ref() {
    out.push((TemplateKind::Bin, cfg));
  }
  if let Some(cfg) = main.c_bin.as_ref() {
    out.push((TemplateKind::CBin, cfg));
  }
  if let Some(cfg) = main.mixed.as_ref() {
    out.push((TemplateKind::Mixed, cfg));
  }
  if let Some(cfg) = main.qt6_app.as_ref() {
    out.push((TemplateKind::Qt6App, cfg));
  }
  if let Some(cfg) = main.qt5_app.as_ref() {
    out.push((TemplateKind::Qt5App, cfg));
  }
  out
}

pub(crate) fn validate_config(config: &UserConfig) -> Result<(), String> {
  let Some(new) = config.new.as_ref() else {
    return Ok(());
  };
  if let Some(raw_framework) = new.test_framework.as_deref() {
    TestFramework::parse(raw_framework)?;
  }
  if let Some(main) = new.main.as_ref() {
    validate_main_config(main)?;
  }
  let mut seen_paths = BTreeSet::new();
  for file in &new.files {
    let path = normalize_file_path(&file.path)?;
    if !seen_paths.insert(path.clone()) {
      return Err(format!("Duplicate [[new.files]] path '{path}'"));
    }
    if file.content.is_some() && file.source.is_some() {
      return Err(format!(
        "Invalid [[new.files]] entry '{path}': `content` and `source` are mutually exclusive"
      ));
    }
    if file.content.is_none() && file.source.is_none() {
      return Err(format!(
        "Invalid [[new.files]] entry '{path}': one of `content` or `source` is required"
      ));
    }
    if let Some(ref templates) = file.templates {
      for name in templates {
        if !VALID_TEMPLATES.contains(&name.as_str()) {
          return Err(format!(
            "Invalid template '{name}' in [[new.files]] path '{path}' (valid templates: {})",
            VALID_TEMPLATES.join(", ")
          ));
        }
      }
    }
    if let Some(ref when_exists) = file.when_exists
      && when_exists != "error"
      && when_exists != "skip"
    {
      return Err(format!(
        "Invalid when_exists value '{when_exists}' for [[new.files]] path '{path}' (valid values: error, skip)"
      ));
    }
  }
  Ok(())
}

fn validate_main_config(main: &MainConfig) -> Result<(), String> {
  if main.content.is_some() && main.source.is_some() {
    return Err("[new.main]: `content` and `source` are mutually exclusive".to_string());
  }
  let normalized_ext = match main.extension.as_deref() {
    Some(raw) => Some(normalize_extension(raw, "[new.main]")?),
    None => None,
  };
  let explicit_templates: Option<Vec<TemplateKind>> = match main.templates.as_ref() {
    Some(list) => {
      let mut kinds = Vec::new();
      for name in list {
        let Some(kind) = TemplateKind::from_name(name) else {
          return Err(format!(
            "Invalid template '{name}' in [new.main].templates (valid main-bearing templates: {})",
            MAIN_TEMPLATES.join(", ")
          ));
        };
        if !kind.is_main_bearing() {
          return Err(format!(
            "Template '{name}' in [new.main].templates is library-only and cannot customize src/main.* (valid main-bearing templates: {})",
            MAIN_TEMPLATES.join(", ")
          ));
        }
        kinds.push(kind);
      }
      Some(kinds)
    }
    None => None,
  };
  if let (Some(ext), Some(kinds)) = (normalized_ext.as_deref(), explicit_templates.as_ref()) {
    let ext_is_c = is_c_extension(ext);
    for kind in kinds {
      if ext_is_c != kind.is_c() {
        return Err(format!(
          "[new.main].extension = \"{ext}\" is not valid for template '{}'",
          kind.as_str()
        ));
      }
    }
  }
  for (kind, override_cfg) in main_overrides(main) {
    let ctx = format!("[new.main.{}]", kind.as_str());
    if override_cfg.content.is_some() && override_cfg.source.is_some() {
      return Err(format!("{ctx}: `content` and `source` are mutually exclusive"));
    }
    if let Some(raw) = override_cfg.extension.as_deref() {
      let ext = normalize_extension(raw, &ctx)?;
      if is_c_extension(&ext) != kind.is_c() {
        return Err(format!(
          "{ctx}.extension = \"{ext}\" is not valid for template '{}'",
          kind.as_str()
        ));
      }
    }
  }
  Ok(())
}

pub(crate) fn resolve_test_framework(
  cli: Option<&str>,
  config: Option<&UserConfig>,
  template: TemplateKind,
) -> Result<(TestFramework, Vec<String>), String> {
  let config_framework = match config.and_then(|config| config.new.as_ref()).and_then(|new| new.test_framework.as_deref()) {
    Some(raw) => Some(TestFramework::parse(raw)?),
    None => None,
  };
  let requested = match cli {
    Some(raw) => TestFramework::parse(raw)?,
    None => config_framework.unwrap_or(DEFAULT_TEST_FRAMEWORK),
  };

  let mut warnings = Vec::new();
  let mut effective = requested;
  if requested != TestFramework::None {
    if template.is_c() {
      warnings.push(format!(
        "warning: test framework '{}' is not supported for C template '{}'; falling back to \"none\"",
        requested.as_str(),
        template.as_str()
      ));
      effective = TestFramework::None;
    } else if requested == TestFramework::QtTest && !template.is_qt() {
      warnings.push(format!(
        "warning: test framework 'qt-test' is not supported for non-Qt template '{}'; falling back to \"none\"",
        template.as_str()
      ));
      effective = TestFramework::None;
    }
  }
  Ok((effective, warnings))
}

pub(crate) fn test_framework_dev_dependencies(
  framework: TestFramework,
  template: TemplateKind,
) -> Vec<(&'static str, &'static str)> {
  match framework {
    TestFramework::None => Vec::new(),
    TestFramework::Doctest => vec![("doctest", "")],
    TestFramework::Catch2 => vec![("catch2-with-main", "")],
    TestFramework::Gtest => vec![("gtest_main", "")],
    TestFramework::QtTest => match template.qt_major() {
      Some("5") => vec![("Qt5Test", "")],
      Some("6") => vec![("Qt6Test", "")],
      _ => Vec::new(),
    },
  }
}

pub(crate) fn test_framework_note(framework: TestFramework, template: TemplateKind) -> Option<String> {
  match framework {
    TestFramework::None => None,
    TestFramework::Doctest => Some(
      "note: adding [dev-dependencies] doctest = \"\"; if doctest.pc is unavailable on your system, vendor doctest.h via [[new.files]] with test_framework = \"none\".".to_string(),
    ),
    TestFramework::Catch2 => Some(
      "note: adding [dev-dependencies] catch2-with-main = \"\" (Catch2 v3 splits catch2 and catch2-with-main).".to_string(),
    ),
    TestFramework::Gtest => Some(
      "note: adding [dev-dependencies] gtest_main = \"\" (pulls gtest via the .pc Requires).".to_string(),
    ),
    TestFramework::QtTest => {
      let pc_name = match template.qt_major() {
        Some("5") => "Qt5Test",
        _ => "Qt6Test",
      };
      Some(format!(
        "note: adding [dev-dependencies] {pc_name} = \"\" for tests (production binaries do not link QtTest)."
      ))
    }
  }
}

pub(crate) fn resolve_main(
  config: Option<&UserConfig>,
  template: TemplateKind,
  pkg_name: &str,
  base_dir: &Path,
  home: Option<&OsStr>,
) -> Result<(Option<ResolvedMain>, Vec<String>), String> {
  if !template.is_main_bearing() {
    return Ok((None, Vec::new()));
  }
  let mut extension = template.default_main_extension().expect("main-bearing template").to_string();
  let mut content_input: Option<MainContentInput> = None;
  let mut interpolate = false;
  let mut customized = false;
  let mut warnings = Vec::new();

  if let Some(main) = config.and_then(|config| config.new.as_ref()).and_then(|new| new.main.as_ref()) {
    interpolate = main.interpolate.unwrap_or(false);
    let template_name = template.as_str();
    if let Some(raw_ext) = main.extension.as_deref() {
      let ext = normalize_extension(raw_ext, "[new.main]")?;
      let ext_is_c = is_c_extension(&ext);
      let applies = match main.templates.as_ref() {
        Some(list) => {
          if list.iter().any(|name| name == template_name) {
            if ext_is_c != template.is_c() {
              return Err(format!(
                "[new.main].extension = \"{ext}\" is not valid for template '{}'",
                template_name
              ));
            }
            true
          } else {
            false
          }
        }
        None => {
          if ext_is_c && !template.is_c() {
            warnings.push(format!(
              "warning: [new.main].extension = \"{ext}\" does not apply to C++ template '{template_name}' (keeping '{}')",
              template.default_main_extension().expect("default extension")
            ));
            false
          } else if !ext_is_c && template.is_c() {
            warnings.push(format!(
              "warning: [new.main].extension = \"{ext}\" does not apply to C template '{template_name}' (keeping '{}')",
              template.default_main_extension().expect("default extension")
            ));
            false
          } else {
            true
          }
        }
      };
      if applies {
        extension = ext;
        customized = true;
      }
    }

    if main.content.is_some() || main.source.is_some() {
      let applies = match main.templates.as_ref() {
        Some(list) => list.iter().any(|name| name == template_name),
        None => template == TemplateKind::Bin,
      };
      if applies {
        content_input = if let Some(ref content) = main.content {
          Some(MainContentInput::Inline(content.clone()))
        } else {
          main.source.as_ref().map(|source| MainContentInput::File(source.clone()))
        };
        customized = true;
      }
    }

    if let Some(override_cfg) = main_override_for(main, template) {
      if let Some(raw_ext) = override_cfg.extension.as_deref() {
        let ext = normalize_extension(raw_ext, &format!("[new.main.{template_name}]"))?;
        if is_c_extension(&ext) != template.is_c() {
          return Err(format!(
            "[new.main.{template_name}].extension = \"{ext}\" is not valid for template '{template_name}'"
          ));
        }
        extension = ext;
        customized = true;
      }
      if override_cfg.content.is_some() || override_cfg.source.is_some() {
        content_input = if let Some(ref content) = override_cfg.content {
          Some(MainContentInput::Inline(content.clone()))
        } else {
          override_cfg.source.as_ref().map(|source| MainContentInput::File(source.clone()))
        };
        customized = true;
      }
      if let Some(override_interpolate) = override_cfg.interpolate {
        interpolate = override_interpolate;
      }
    }
  }

  let content = match content_input {
    None => None,
    Some(MainContentInput::Inline(text)) => Some(interpolate_text(text, pkg_name, interpolate).into_bytes()),
    Some(MainContentInput::File(raw_source)) => {
      let bytes = read_source_bytes(&raw_source, base_dir, home)?;
      Some(interpolate_bytes(bytes, &raw_source, pkg_name, interpolate)?)
    }
  };

  Ok((
    Some(ResolvedMain {
      extension,
      content,
      customized,
    }),
    warnings,
  ))
}

enum MainContentInput {
  Inline(String),
  File(String),
}

pub(crate) fn resolve_extra_files(
  config: Option<&UserConfig>,
  template: TemplateKind,
  pkg_name: &str,
  base_dir: &Path,
  home: Option<&OsStr>,
  default_when_exists: WhenExists,
) -> Result<Vec<ResolvedExtraFile>, String> {
  let mut out = Vec::new();
  let Some(new) = config.and_then(|config| config.new.as_ref()) else {
    return Ok(out);
  };
  for file in &new.files {
    if let Some(ref templates) = file.templates
      && !templates.iter().any(|name| name == template.as_str())
    {
      continue;
    }
    let path = normalize_file_path(&file.path)?;
    let bytes = if let Some(ref content) = file.content {
      interpolate_text(content.clone(), pkg_name, file.interpolate).into_bytes()
    } else if let Some(ref source) = file.source {
      let raw = read_source_bytes(source, base_dir, home)?;
      interpolate_bytes(raw, source, pkg_name, file.interpolate)?
    } else {
      return Err(format!(
        "Invalid [[new.files]] entry '{}': one of `content` or `source` is required",
        file.path
      ));
    };
    let when_exists = match file.when_exists.as_deref() {
      Some("error") => WhenExists::Error,
      Some("skip") => WhenExists::Skip,
      Some(other) => {
        return Err(format!(
          "Invalid when_exists value '{other}' for [[new.files]] path '{}' (valid values: error, skip)",
          file.path
        ));
      }
      None => default_when_exists,
    };
    out.push(ResolvedExtraFile {
      path,
      content: bytes,
      executable: file.executable,
      when_exists,
    });
  }
  Ok(out)
}

pub(crate) fn filter_builtin_collisions(
  files: Vec<ResolvedExtraFile>,
  builtin_paths: &BTreeSet<String>,
) -> Result<(Vec<ResolvedExtraFile>, Vec<String>), String> {
  let mut kept = Vec::new();
  let mut notices = Vec::new();
  for file in files {
    if builtin_paths.contains(&file.path) {
      match file.when_exists {
        WhenExists::Error => {
          return Err(format!(
            "[[new.files]] path '{}' collides with a built-in scaffold file (set when_exists = \"skip\" to keep the built-in file)",
            file.path
          ));
        }
        WhenExists::Skip => {
          notices.push(format!(
            "Skipping [[new.files]] path '{}': collides with a built-in scaffold file",
            file.path
          ));
        }
      }
    } else {
      kept.push(file);
    }
  }
  Ok((kept, notices))
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::sync::atomic::{AtomicUsize, Ordering};
  use std::time::{SystemTime, UNIX_EPOCH};

  static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
      let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
      let path = std::env::temp_dir().join(format!("jekt-user-config-{tag}-{}-{id}-{nanos}", std::process::id()));
      fs::create_dir_all(&path).expect("create temp dir");
      Self(path)
    }

    fn path(&self) -> &Path {
      &self.0
    }

    fn write(&self, rel: &str, contents: &[u8]) -> PathBuf {
      let path = self.0.join(rel);
      if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
      }
      fs::write(&path, contents).expect("write temp file");
      path
    }
  }

  impl Drop for TempDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn parse_config(raw: &str) -> UserConfig {
    toml::from_str(raw).expect("parse user config")
  }

  fn os(value: &str) -> &OsStr {
    OsStr::new(value)
  }

  #[test]
  fn xdg_discovery_precedence_and_no_user_config() {
    let root = if cfg!(windows) { Path::new(r"C:\") } else { Path::new("/") };
    let abs = |parts: &[&str]| {
      let mut path = root.to_path_buf();
      for part in parts {
        path.push(part);
      }
      path
    };
    let explicit = abs(&["explicit", "config.toml"]);
    let xdg = abs(&["xdg"]);
    let home = abs(&["home", "user"]);
    let xdg_config = xdg.join("jekt").join("config.toml");
    let home_config = home.join(".config").join("jekt").join("config.toml");
    assert_eq!(
      config_path(Some(explicit.as_path()), false, Some(xdg.as_os_str()), Some(home.as_os_str())),
      Some((explicit, true))
    );
    assert_eq!(
      config_path(None, false, Some(xdg.as_os_str()), Some(home.as_os_str())),
      Some((xdg_config.clone(), false))
    );
    assert_eq!(
      config_path(None, false, Some(os("relative/xdg")), Some(home.as_os_str())),
      Some((home_config.clone(), false))
    );
    assert_eq!(
      config_path(None, false, Some(os("")), Some(home.as_os_str())),
      Some((home_config, false))
    );
    assert_eq!(
      config_path(None, false, Some(xdg.as_os_str()), Some(os(""))),
      Some((xdg_config.clone(), false))
    );
    assert_eq!(config_path(None, false, None, None), None);
    assert_eq!(
      config_path(None, false, Some(xdg.as_os_str()), None),
      Some((xdg_config, false))
    );
    assert_eq!(config_path(None, true, Some(xdg.as_os_str()), Some(home.as_os_str())), None);
  }

  #[test]
  fn load_config_missing_default_is_none_and_explicit_missing_errors() {
    let tmp = TempDir::new("load");
    let xdg = tmp.path().join("xdg");
    fs::create_dir_all(&xdg).expect("create xdg dir");
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).expect("create home dir");

    let loaded = load_config(None, false, Some(xdg.as_os_str()), Some(home.as_os_str())).expect("missing default");
    assert!(loaded.is_none());

    let missing = tmp.path().join("missing.toml");
    let err = load_config(Some(&missing), false, None, None).expect_err("missing explicit must error");
    assert!(err.contains("does not exist"), "error: {err}");

    let dir_as_config = tmp.path().join("dir");
    fs::create_dir_all(&dir_as_config).expect("create dir");
    let err = load_config(Some(&dir_as_config), false, None, None).expect_err("directory must error");
    assert!(err.contains("not a regular file"), "error: {err}");

    let bad = tmp.write("bad.toml", b"[new]\nunknown_key = true\n");
    let err = load_config(Some(&bad), false, None, None).expect_err("unknown key must error");
    assert!(err.contains("Failed to parse config file"), "error: {err}");

    let unknown_table = tmp.write("unknown_table.toml", b"[other]\nvalue = 1\n");
    let err = load_config(Some(&unknown_table), false, None, None).expect_err("unknown table must error");
    assert!(err.contains("Failed to parse config file"), "error: {err}");

    let valid = tmp.write(
      "config.toml",
      b"[new]\ntest_framework = \"doctest\"\n\n[new.main]\nextension = \"cc\"\n",
    );
    let loaded = load_config(Some(&valid), true, None, None)
      .expect("explicit config loads even with no_user_config")
      .expect("some config");
    assert_eq!(
      loaded.config.new.as_ref().and_then(|n| n.test_framework.as_deref()),
      Some("doctest")
    );
    assert_eq!(loaded.base_dir, fs::canonicalize(tmp.path()).expect("canonical tmp"));
  }

  #[test]
  fn load_config_from_xdg_path_and_invalid_toml_errors() {
    let tmp = TempDir::new("xdg-load");
    let xdg = tmp.path().join("xdg");
    let config_dir = xdg.join("jekt");
    fs::create_dir_all(&config_dir).expect("create config dir");
    fs::write(config_dir.join("config.toml"), "[new]\ntest_framework = \"gtest\"\n").expect("write config");
    let loaded = load_config(None, false, Some(xdg.as_os_str()), Some(os("/home/unused")))
      .expect("load xdg config")
      .expect("some config");
    assert_eq!(
      loaded.config.new.as_ref().and_then(|n| n.test_framework.as_deref()),
      Some("gtest")
    );
    assert_eq!(loaded.base_dir, fs::canonicalize(&config_dir).expect("canonical config dir"));

    let invalid_dir = tmp.path().join("invalid-xdg");
    fs::create_dir_all(invalid_dir.join("jekt")).expect("create invalid config dir");
    fs::write(invalid_dir.join("jekt").join("config.toml"), "not valid toml = [").expect("write invalid config");
    let err = load_config(None, false, Some(invalid_dir.as_os_str()), None).expect_err("invalid config must error");
    assert!(err.contains("Failed to parse config file"), "error: {err}");

    let ignored = load_config(None, true, Some(xdg.as_os_str()), None).expect("no-user-config skips xdg");
    assert!(ignored.is_none());
  }

  #[test]
  fn extra_file_path_safety_and_duplicates() {
    assert_eq!(
      normalize_file_path(".github/workflows/ci.yml").expect("nested"),
      ".github/workflows/ci.yml"
    );
    assert_eq!(normalize_file_path("dir\\file.txt").expect("backslash"), "dir/file.txt");

    for raw in [
      "",
      "/absolute/file",
      "C:\\drive\\file",
      "C:/drive/file",
      "C:relative",
      "../escape",
      "a/../b",
      "a..b",
      "a//b",
      "dir/",
      "a/b\0c",
      ".git",
      ".git/config",
      "sub/.git/config",
      "./file",
    ] {
      assert!(normalize_file_path(raw).is_err(), "expected path to be rejected: {raw:?}");
    }

    let config = parse_config(
      "[[new.files]]\npath = \"dir/a.txt\"\ncontent = \"one\"\n\n[[new.files]]\npath = \"dir\\\\a.txt\"\ncontent = \"two\"\n",
    );
    let err = validate_config(&config).expect_err("duplicate path must error");
    assert!(err.contains("Duplicate [[new.files]] path"), "error: {err}");

    let config = parse_config("[[new.files]]\npath = \"a.txt\"\ncontent = \"one\"\nsource = \"src.txt\"\n");
    let err = validate_config(&config).expect_err("content+source must error");
    assert!(err.contains("mutually exclusive"), "error: {err}");

    let config = parse_config("[[new.files]]\npath = \"a.txt\"\n");
    let err = validate_config(&config).expect_err("missing content/source must error");
    assert!(err.contains("one of `content` or `source` is required"), "error: {err}");

    let config = parse_config("[[new.files]]\npath = \"a.txt\"\ncontent = \"x\"\nwhen_exists = \"overwrite\"\n");
    let err = validate_config(&config).expect_err("invalid when_exists must error");
    assert!(err.contains("Invalid when_exists value"), "error: {err}");

    let config = parse_config("[[new.files]]\npath = \"a.txt\"\ncontent = \"x\"\ntemplates = [\"bogus\"]\n");
    let err = validate_config(&config).expect_err("unknown template must error");
    assert!(err.contains("Invalid template 'bogus'"), "error: {err}");

    let valid = parse_config(
      "[[new.files]]\npath = \".github/workflows/ci.yml\"\ncontent = \"on: push\"\ntemplates = [\"bin\", \"qt6-app\"]\nexecutable = true\nwhen_exists = \"skip\"\n",
    );
    validate_config(&valid).expect("valid extra file");
  }

  #[test]
  fn extra_file_resolution_anchors_source_at_config_dir_and_interpolates() {
    let tmp = TempDir::new("extra-resolve");
    let config_dir = tmp.path().join("config");
    fs::create_dir_all(&config_dir).expect("create config dir");
    let agents = "# Workflow ${{ github.ref }} for {{name}}\n";
    fs::write(config_dir.join("AGENTS.md"), agents).expect("write source");

    let config = parse_config(
      "[[new.files]]\npath = \"AGENTS.md\"\nsource = \"AGENTS.md\"\n\n[[new.files]]\npath = \"scripts/run.sh\"\ncontent = \"#!/bin/sh\\necho {{name}} ${{ x }}\\n\"\nexecutable = true\ninterpolate = true\n",
    );
    validate_config(&config).expect("valid config");
    let files = resolve_extra_files(
      Some(&config),
      TemplateKind::Bin,
      "sample1",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect("resolve extra files");
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].path, "AGENTS.md");
    assert_eq!(files[0].content, agents.as_bytes());
    assert!(!files[0].executable);
    assert_eq!(files[0].when_exists, WhenExists::Error);
    assert_eq!(files[1].path, "scripts/run.sh");
    assert_eq!(files[1].content, b"#!/bin/sh\necho sample1 ${{ x }}\n");
    assert!(files[1].executable);
    assert_eq!(files[1].when_exists, WhenExists::Error);

    let interpolated = parse_config("[[new.files]]\npath = \"AGENTS.md\"\nsource = \"AGENTS.md\"\ninterpolate = true\n");
    let files = resolve_extra_files(
      Some(&interpolated),
      TemplateKind::Bin,
      "sample1",
      &config_dir,
      None,
      WhenExists::Skip,
    )
    .expect("resolve interpolated");
    assert_eq!(files[0].content, b"# Workflow ${{ github.ref }} for sample1\n");
    assert_eq!(files[0].when_exists, WhenExists::Skip);
  }

  #[test]
  fn extra_file_resolution_handles_tilde_filters_and_validation_errors() {
    let tmp = TempDir::new("extra-tilde");
    let home = tmp.path().join("home");
    fs::create_dir_all(&home).expect("create home");
    fs::write(home.join("home_file.txt"), "from home\n").expect("write home file");
    let config_dir = tmp.path().join("cfg");
    fs::create_dir_all(&config_dir).expect("create config dir");
    let subdir = config_dir.join("only_dir");
    fs::create_dir_all(&subdir).expect("create source dir");

    let config = parse_config(
      "[[new.files]]\npath = \"a.txt\"\nsource = \"~/home_file.txt\"\n\n[[new.files]]\npath = \"b.txt\"\ncontent = \"bin only\"\ntemplates = [\"bin\"]\n",
    );
    let files = resolve_extra_files(
      Some(&config),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      Some(home.as_os_str()),
      WhenExists::Error,
    )
    .expect("resolve bin");
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].content, b"from home\n");

    let files = resolve_extra_files(
      Some(&config),
      TemplateKind::Qt6App,
      "demo",
      &config_dir,
      Some(home.as_os_str()),
      WhenExists::Error,
    )
    .expect("resolve qt6-app");
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "a.txt");

    let missing_home = parse_config("[[new.files]]\npath = \"a.txt\"\nsource = \"~/home_file.txt\"\n");
    let err = resolve_extra_files(
      Some(&missing_home),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect_err("missing HOME for tilde must error");
    assert!(err.contains("Cannot expand '~'"), "error: {err}");

    let dir_source = parse_config("[[new.files]]\npath = \"a.txt\"\nsource = \"only_dir\"\n");
    let err = resolve_extra_files(
      Some(&dir_source),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect_err("directory source must error");
    assert!(err.contains("not a regular file"), "error: {err}");

    let binary = config_dir.join("binary.bin");
    fs::write(&binary, [0xff, 0x00, 0xfe]).expect("write binary");
    let raw_binary = parse_config("[[new.files]]\npath = \"bin.dat\"\nsource = \"binary.bin\"\n");
    let files = resolve_extra_files(
      Some(&raw_binary),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect("binary source with interpolate=false");
    assert_eq!(files[0].content, vec![0xff, 0x00, 0xfe]);

    let interp_binary = parse_config("[[new.files]]\npath = \"bin.dat\"\nsource = \"binary.bin\"\ninterpolate = true\n");
    let err = resolve_extra_files(
      Some(&interp_binary),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect_err("binary source with interpolate=true must error");
    assert!(err.contains("not valid UTF-8"), "error: {err}");

    let missing_source = parse_config("[[new.files]]\npath = \"a.txt\"\nsource = \"missing.txt\"\n");
    let err = resolve_extra_files(
      Some(&missing_source),
      TemplateKind::Bin,
      "demo",
      &config_dir,
      None,
      WhenExists::Error,
    )
    .expect_err("missing source must error");
    assert!(err.contains("Failed to read source file"), "error: {err}");
  }

  #[test]
  fn filter_builtin_collisions_applies_when_exists() {
    let files = vec![
      ResolvedExtraFile {
        path: "Jekt.toml".to_string(),
        content: b"x".to_vec(),
        executable: false,
        when_exists: WhenExists::Error,
      },
      ResolvedExtraFile {
        path: "README.md".to_string(),
        content: b"y".to_vec(),
        executable: false,
        when_exists: WhenExists::Skip,
      },
    ];
    let mut builtin = BTreeSet::new();
    builtin.insert("Jekt.toml".to_string());
    builtin.insert("README.md".to_string());
    let err = filter_builtin_collisions(files.clone(), &builtin).expect_err("error collision");
    assert!(err.contains("collides with a built-in scaffold file"), "error: {err}");

    let mut files = files;
    files[0].when_exists = WhenExists::Skip;
    let (kept, notices) = filter_builtin_collisions(files, &builtin).expect("skip collisions");
    assert!(kept.is_empty());
    assert_eq!(notices.len(), 2);
    assert!(notices[0].contains("Jekt.toml"), "notice: {}", notices[0]);
  }

  #[test]
  fn main_extension_normalization_and_validation() {
    assert_eq!(normalize_extension(".cc", "ctx").expect("strip dot"), "cc");
    assert_eq!(normalize_extension("cpp", "ctx").expect("bare"), "cpp");
    assert_eq!(normalize_extension("c++", "ctx").expect("plus plus"), "c++");
    assert_eq!(normalize_extension("C", "ctx").expect("uppercase C"), "C");
    assert_eq!(normalize_extension("c", "ctx").expect("c"), "c");

    for raw in [
      "", ".", "..", "cc.", "c.c", "c c", " cpp", "cpp/", "c\\", "CC", "hpp", "cxx.ext", "foo",
    ] {
      assert!(
        normalize_extension(raw, "ctx").is_err(),
        "expected invalid extension: {raw:?}"
      );
    }

    let bad_main = parse_config("[new.main]\nextension = \"hpp\"\n");
    let err = validate_config(&bad_main).expect_err("hpp main must error");
    assert!(err.contains("Unsupported extension 'hpp'"), "error: {err}");

    let mismatch_explicit = parse_config("[new.main]\nextension = \"cc\"\ntemplates = [\"c-bin\"]\n");
    let err = validate_config(&mismatch_explicit).expect_err("explicit mismatch must error");
    assert!(err.contains("not valid for template 'c-bin'"), "error: {err}");

    let mismatch_c_explicit = parse_config("[new.main]\nextension = \"c\"\ntemplates = [\"bin\"]\n");
    let err = validate_config(&mismatch_c_explicit).expect_err("explicit C mismatch must error");
    assert!(err.contains("not valid for template 'bin'"), "error: {err}");

    let library_template = parse_config("[new.main]\nextension = \"cc\"\ntemplates = [\"lib\"]\n");
    let err = validate_config(&library_template).expect_err("library-only template must error");
    assert!(err.contains("library-only"), "error: {err}");

    let unknown_template = parse_config("[new.main]\nextension = \"cc\"\ntemplates = [\"bogus\"]\n");
    let err = validate_config(&unknown_template).expect_err("unknown template must error");
    assert!(err.contains("Invalid template 'bogus'"), "error: {err}");

    let bad_override = parse_config("[new.main.c-bin]\nextension = \"cc\"\n");
    let err = validate_config(&bad_override).expect_err("per-template mismatch must error");
    assert!(
      err.contains("[new.main.c-bin].extension = \"cc\" is not valid"),
      "error: {err}"
    );

    let bad_override_c = parse_config("[new.main.bin]\nextension = \"c\"\n");
    let err = validate_config(&bad_override_c).expect_err("per-template C mismatch must error");
    assert!(err.contains("[new.main.bin].extension = \"c\" is not valid"), "error: {err}");

    let override_mutual = parse_config("[new.main.bin]\ncontent = \"a\"\nsource = \"b\"\n");
    let err = validate_config(&override_mutual).expect_err("override content/source must error");
    assert!(err.contains("mutually exclusive"), "error: {err}");

    let unknown_subtable = toml::from_str::<UserConfig>("[new.main.qml-app]\nextension = \"cc\"\n");
    assert!(unknown_subtable.is_err(), "unknown per-template sub-table must be rejected");

    let library_subtable = toml::from_str::<UserConfig>("[new.main.lib]\nextension = \"cc\"\n");
    assert!(
      library_subtable.is_err(),
      "library-only per-template sub-table must be rejected"
    );
  }

  #[test]
  fn main_scoping_content_is_bin_only_and_extension_language_aware() {
    let tmp = TempDir::new("main-scope");
    let config = parse_config("[new.main]\nextension = \"cxx\"\ncontent = \"// hello {{name}}\\n\"\ninterpolate = true\n");
    validate_config(&config).expect("valid config");

    let (bin, warnings) = resolve_main(Some(&config), TemplateKind::Bin, "sample1", tmp.path(), None).expect("resolve bin");
    let bin = bin.expect("bin main");
    assert_eq!(bin.extension, "cxx");
    assert_eq!(bin.content.as_deref(), Some(b"// hello sample1\n".as_slice()));
    assert!(bin.customized);
    assert!(warnings.is_empty(), "warnings: {warnings:?}");

    for template in [TemplateKind::Mixed, TemplateKind::Qt6App, TemplateKind::Qt5App] {
      let (resolved, warnings) =
        resolve_main(Some(&config), template, "sample1", tmp.path(), None).expect("resolve C++ main template");
      let resolved = resolved.expect("main");
      assert_eq!(resolved.extension, "cxx", "template {}", template.as_str());
      assert!(resolved.content.is_none(), "content must not apply to {}", template.as_str());
      assert!(resolved.customized);
      assert!(warnings.is_empty(), "warnings: {warnings:?}");
    }

    let (cbin, warnings) = resolve_main(Some(&config), TemplateKind::CBin, "sample1", tmp.path(), None).expect("resolve c-bin");
    let cbin = cbin.expect("c-bin main");
    assert_eq!(cbin.extension, "c");
    assert!(cbin.content.is_none());
    assert!(!cbin.customized);
    assert_eq!(warnings.len(), 1);
    assert!(
      warnings[0].contains("does not apply to C template 'c-bin'"),
      "warnings: {warnings:?}"
    );

    for template in [
      TemplateKind::Lib,
      TemplateKind::HeaderOnly,
      TemplateKind::CLib,
      TemplateKind::Qt6Lib,
      TemplateKind::Qt5Lib,
    ] {
      let (resolved, warnings) =
        resolve_main(Some(&config), template, "sample1", tmp.path(), None).expect("resolve library-only");
      assert!(resolved.is_none(), "library-only {} must be ignored", template.as_str());
      assert!(warnings.is_empty(), "warnings: {warnings:?}");
    }
  }

  #[test]
  fn main_c_extension_applies_only_to_c_bin_with_warnings() {
    let tmp = TempDir::new("main-c-ext");
    let config = parse_config("[new.main]\nextension = \".c\"\n");
    validate_config(&config).expect("valid config");

    let (cbin, warnings) = resolve_main(Some(&config), TemplateKind::CBin, "sample1", tmp.path(), None).expect("resolve c-bin");
    let cbin = cbin.expect("c-bin main");
    assert_eq!(cbin.extension, "c");
    assert!(cbin.customized);
    assert!(warnings.is_empty(), "warnings: {warnings:?}");

    let (bin, warnings) = resolve_main(Some(&config), TemplateKind::Bin, "sample1", tmp.path(), None).expect("resolve bin");
    let bin = bin.expect("bin main");
    assert_eq!(bin.extension, "cc");
    assert!(!bin.customized);
    assert_eq!(warnings.len(), 1);
    assert!(
      warnings[0].contains("does not apply to C++ template 'bin'"),
      "warnings: {warnings:?}"
    );
  }

  #[test]
  fn main_explicit_templates_and_per_template_overrides() {
    let tmp = TempDir::new("main-overrides");
    fs::create_dir_all(tmp.path().join("templates")).expect("create templates dir");
    fs::write(tmp.path().join("templates/main.cpp"), "// from file {{name}}\n").expect("write source");

    let config = parse_config(
      "[new.main]\nextension = \"cpp\"\nsource = \"templates/main.cpp\"\ninterpolate = true\n\n[new.main.bin]\nextension = \".cxx\"\ncontent = \"// inline {{name}}\\n\"\n",
    );
    validate_config(&config).expect("valid config");

    let (bin, warnings) =
      resolve_main(Some(&config), TemplateKind::Bin, "sample1", tmp.path(), None).expect("resolve bin override");
    let bin = bin.expect("bin main");
    assert_eq!(bin.extension, "cxx");
    assert_eq!(bin.content.as_deref(), Some(b"// inline sample1\n".as_slice()));
    assert!(bin.customized);
    assert!(warnings.is_empty(), "warnings: {warnings:?}");

    let (mixed, _) = resolve_main(Some(&config), TemplateKind::Mixed, "sample1", tmp.path(), None).expect("resolve mixed");
    let mixed = mixed.expect("mixed main");
    assert_eq!(mixed.extension, "cpp");
    assert!(mixed.content.is_none(), "content/source defaults to bin only");
    assert!(mixed.customized);

    let (cbin, warnings) = resolve_main(Some(&config), TemplateKind::CBin, "sample1", tmp.path(), None).expect("resolve c-bin");
    let cbin = cbin.expect("c-bin main");
    assert_eq!(cbin.extension, "c");
    assert!(cbin.content.is_none());
    assert_eq!(warnings.len(), 1);

    let source_override =
      parse_config("[new.main]\ncontent = \"// inline\"\n\n[new.main.bin]\nsource = \"templates/main.cpp\"\n");
    validate_config(&source_override).expect("valid source override");
    let (bin, _) =
      resolve_main(Some(&source_override), TemplateKind::Bin, "sample1", tmp.path(), None).expect("resolve source override");
    assert_eq!(
      bin.expect("bin").content.as_deref(),
      Some(b"// from file {{name}}\n".as_slice())
    );

    let explicit = parse_config(
      "[new.main]\nextension = \"cpp\"\ncontent = \"// multi {{name}}\"\ntemplates = [\"bin\", \"mixed\"]\ninterpolate = true\n",
    );
    validate_config(&explicit).expect("valid explicit templates");
    let (bin, warnings) =
      resolve_main(Some(&explicit), TemplateKind::Bin, "demo", tmp.path(), None).expect("resolve bin explicit");
    assert_eq!(bin.expect("bin").content.as_deref(), Some(b"// multi demo".as_slice()));
    assert!(warnings.is_empty());
    let (mixed, warnings) =
      resolve_main(Some(&explicit), TemplateKind::Mixed, "demo", tmp.path(), None).expect("resolve mixed explicit");
    assert_eq!(mixed.expect("mixed").content.as_deref(), Some(b"// multi demo".as_slice()));
    assert!(warnings.is_empty());
    let (qt6, warnings) =
      resolve_main(Some(&explicit), TemplateKind::Qt6App, "demo", tmp.path(), None).expect("resolve qt6 explicit");
    let qt6 = qt6.expect("qt6 main");
    assert_eq!(qt6.extension, "cc");
    assert!(qt6.content.is_none());
    assert!(!qt6.customized);
    assert!(warnings.is_empty());
    let (cbin, warnings) =
      resolve_main(Some(&explicit), TemplateKind::CBin, "demo", tmp.path(), None).expect("resolve c-bin explicit");
    assert_eq!(cbin.expect("c-bin").extension, "c");
    assert!(warnings.is_empty());
  }

  #[test]
  fn main_without_config_returns_defaults_and_missing_source_errors() {
    let tmp = TempDir::new("main-default");
    let (bin, warnings) = resolve_main(None, TemplateKind::Bin, "app", tmp.path(), None).expect("resolve defaults");
    let bin = bin.expect("bin main");
    assert_eq!(bin.extension, "cc");
    assert!(bin.content.is_none());
    assert!(!bin.customized);
    assert!(warnings.is_empty());

    let config = parse_config("[new.main]\nsource = \"missing.cpp\"\n");
    let err = resolve_main(Some(&config), TemplateKind::Bin, "app", tmp.path(), None).expect_err("missing source");
    assert!(err.contains("Failed to read source file"), "error: {err}");
  }

  #[test]
  fn test_framework_precedence_and_validation() {
    let config = parse_config("[new]\ntest_framework = \"catch2\"\n");
    let (fw, warnings) = resolve_test_framework(None, Some(&config), TemplateKind::Bin).expect("config framework");
    assert_eq!(fw, TestFramework::Catch2);
    assert!(warnings.is_empty());

    let (fw, _) = resolve_test_framework(Some("doctest"), Some(&config), TemplateKind::Bin).expect("cli override");
    assert_eq!(fw, TestFramework::Doctest);

    let (fw, _) = resolve_test_framework(Some("none"), Some(&config), TemplateKind::Bin).expect("cli none");
    assert_eq!(fw, TestFramework::None);

    let (fw, _) = resolve_test_framework(None, None, TemplateKind::Bin).expect("default framework");
    assert_eq!(fw, TestFramework::None);

    let err = resolve_test_framework(Some("mocha"), None, TemplateKind::Bin).expect_err("unknown cli framework");
    assert!(
      err.contains("valid values: none, doctest, catch2, gtest, qt-test"),
      "error: {err}"
    );

    let bad_config = parse_config("[new]\ntest_framework = \"mocha\"\n");
    let err = validate_config(&bad_config).expect_err("unknown config framework");
    assert!(err.contains("Invalid test framework 'mocha'"), "error: {err}");
    let err = resolve_test_framework(None, Some(&bad_config), TemplateKind::Bin).expect_err("unknown config framework");
    assert!(err.contains("valid values"), "error: {err}");
  }

  #[test]
  fn test_framework_fallbacks_warn_for_c_and_non_qt_templates() {
    for template in [TemplateKind::CBin, TemplateKind::CLib] {
      for raw in ["doctest", "catch2", "gtest", "qt-test"] {
        let (fw, warnings) = resolve_test_framework(Some(raw), None, template).expect("resolve C fallback");
        assert_eq!(fw, TestFramework::None, "{raw} on {}", template.as_str());
        assert_eq!(warnings.len(), 1, "{raw} on {}", template.as_str());
        assert!(
          warnings[0].contains(&format!("not supported for C template '{}'", template.as_str())),
          "warnings: {warnings:?}"
        );
      }
    }

    for template in [
      TemplateKind::Bin,
      TemplateKind::Lib,
      TemplateKind::HeaderOnly,
      TemplateKind::Mixed,
    ] {
      let (fw, warnings) = resolve_test_framework(Some("qt-test"), None, template).expect("resolve qt-test fallback");
      assert_eq!(fw, TestFramework::None, "qt-test on {}", template.as_str());
      assert_eq!(warnings.len(), 1);
      assert!(
        warnings[0].contains(&format!("not supported for non-Qt template '{}'", template.as_str())),
        "warnings: {warnings:?}"
      );
    }

    for template in [
      TemplateKind::Qt6App,
      TemplateKind::Qt6Lib,
      TemplateKind::Qt5App,
      TemplateKind::Qt5Lib,
    ] {
      let (fw, warnings) = resolve_test_framework(Some("qt-test"), None, template).expect("qt-test on Qt");
      assert_eq!(fw, TestFramework::QtTest, "qt-test on {}", template.as_str());
      assert!(warnings.is_empty(), "warnings: {warnings:?}");
    }

    for template in [
      TemplateKind::Bin,
      TemplateKind::Lib,
      TemplateKind::HeaderOnly,
      TemplateKind::Mixed,
    ] {
      for raw in ["doctest", "catch2", "gtest"] {
        let (fw, warnings) = resolve_test_framework(Some(raw), None, template).expect("C++ framework");
        assert_eq!(
          fw,
          TestFramework::parse(raw).expect("parse"),
          "{} on {}",
          raw,
          template.as_str()
        );
        assert!(warnings.is_empty());
      }
    }
  }

  #[test]
  fn test_framework_dev_dependencies_and_notes() {
    assert!(test_framework_dev_dependencies(TestFramework::None, TemplateKind::Bin).is_empty());
    assert_eq!(
      test_framework_dev_dependencies(TestFramework::Doctest, TemplateKind::Bin),
      vec![("doctest", "")]
    );
    assert_eq!(
      test_framework_dev_dependencies(TestFramework::Catch2, TemplateKind::Mixed),
      vec![("catch2-with-main", "")]
    );
    assert_eq!(
      test_framework_dev_dependencies(TestFramework::Gtest, TemplateKind::HeaderOnly),
      vec![("gtest_main", "")]
    );
    assert_eq!(
      test_framework_dev_dependencies(TestFramework::QtTest, TemplateKind::Qt6App),
      vec![("Qt6Test", "")]
    );
    assert_eq!(
      test_framework_dev_dependencies(TestFramework::QtTest, TemplateKind::Qt5Lib),
      vec![("Qt5Test", "")]
    );
    assert!(test_framework_dev_dependencies(TestFramework::QtTest, TemplateKind::Bin).is_empty());

    assert!(test_framework_note(TestFramework::None, TemplateKind::Bin).is_none());
    let doctest_note = test_framework_note(TestFramework::Doctest, TemplateKind::Bin).expect("doctest note");
    assert!(doctest_note.contains("doctest = \"\""), "note: {doctest_note}");
    assert!(doctest_note.contains("[[new.files]]"), "note: {doctest_note}");
    let catch2_note = test_framework_note(TestFramework::Catch2, TemplateKind::Bin).expect("catch2 note");
    assert!(catch2_note.contains("catch2-with-main"), "note: {catch2_note}");
    let gtest_note = test_framework_note(TestFramework::Gtest, TemplateKind::Bin).expect("gtest note");
    assert!(gtest_note.contains("gtest_main"), "note: {gtest_note}");
    let qt6_note = test_framework_note(TestFramework::QtTest, TemplateKind::Qt6App).expect("qt6 note");
    assert!(qt6_note.contains("Qt6Test"), "note: {qt6_note}");
    let qt5_note = test_framework_note(TestFramework::QtTest, TemplateKind::Qt5Lib).expect("qt5 note");
    assert!(qt5_note.contains("Qt5Test"), "note: {qt5_note}");
  }

  #[test]
  fn template_kind_names_and_conversions() {
    for name in VALID_TEMPLATES {
      let kind = TemplateKind::from_name(name).expect("known template");
      assert_eq!(kind.as_str(), *name);
    }
    assert_eq!(TemplateKind::from_name("unknown"), None);
    assert_eq!(TemplateKind::Bin.default_main_extension(), Some("cc"));
    assert_eq!(TemplateKind::Mixed.default_main_extension(), Some("cc"));
    assert_eq!(TemplateKind::Qt6App.default_main_extension(), Some("cc"));
    assert_eq!(TemplateKind::Qt5App.default_main_extension(), Some("cc"));
    assert_eq!(TemplateKind::CBin.default_main_extension(), Some("c"));
    assert_eq!(TemplateKind::Lib.default_main_extension(), None);
    assert_eq!(TemplateKind::CLib.default_main_extension(), None);

    let pairs = [
      (ProjectTemplate::Bin, TemplateKind::Bin),
      (ProjectTemplate::Lib, TemplateKind::Lib),
      (ProjectTemplate::HeaderOnly, TemplateKind::HeaderOnly),
      (ProjectTemplate::Qt6App, TemplateKind::Qt6App),
      (ProjectTemplate::Qt6Lib, TemplateKind::Qt6Lib),
      (ProjectTemplate::Qt5App, TemplateKind::Qt5App),
      (ProjectTemplate::Qt5Lib, TemplateKind::Qt5Lib),
      (ProjectTemplate::CBin, TemplateKind::CBin),
      (ProjectTemplate::CLib, TemplateKind::CLib),
      (ProjectTemplate::Mixed, TemplateKind::Mixed),
    ];
    for (cli_template, kind) in pairs {
      assert_eq!(TemplateKind::from(cli_template), kind);
    }
  }

  #[test]
  fn validate_accepts_spec_example_config() {
    let config = parse_config(
      "[new]\ntest_framework = \"doctest\"\n\n[new.main]\nextension = \"cc\"\ninterpolate = false\ntemplates = [\"bin\"]\n\n[new.main.c-bin]\nextension = \"c\"\n\n[new.main.qt6-app]\nextension = \"cc\"\n\n[[new.files]]\npath = \".clang-format\"\ncontent = \"BasedOnStyle: LLVM\\n\"\n\n[[new.files]]\npath = \"AGENTS.md\"\nsource = \"templates/AGENTS.md\"\ntemplates = [\"bin\", \"lib\", \"qt6-app\"]\nexecutable = true\nwhen_exists = \"skip\"\ninterpolate = true\n",
    );
    validate_config(&config).expect("spec example must validate");
  }
}
