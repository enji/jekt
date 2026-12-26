use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(crate) struct Manifest {
  pub(crate) package: PackageConfig,
  pub(crate) lib: Option<LibConfig>,
  pub(crate) bin: Option<Vec<BinConfig>>,
  pub(crate) example: Option<Vec<TargetEntryConfig>>,
  pub(crate) test: Option<Vec<TargetEntryConfig>>,
  pub(crate) build: Option<BuildConfig>,
  pub(crate) toolchain: Option<ToolchainConfig>,
  pub(crate) qt: Option<QtConfig>,
  pub(crate) dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "private-dependencies")]
  pub(crate) private_dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "workspace-dependencies")]
  pub(crate) workspace_dependencies: Option<BTreeMap<String, DepValue>>,
  #[serde(rename = "dev-dependencies")]
  pub(crate) dev_dependencies: Option<BTreeMap<String, DepValue>>,
  pub(crate) features: Option<BTreeMap<String, Vec<String>>>,
  pub(crate) profile: Option<BTreeMap<String, ProfileConfig>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PackageConfig {
  pub(crate) name: String,
  #[serde(default = "default_version")]
  pub(crate) version: String,
  #[serde(default = "default_std")]
  pub(crate) std: String,
  #[serde(rename = "c-std", default = "default_c_std")]
  pub(crate) c_std: String,
  pub(crate) description: Option<String>,
  #[allow(dead_code)]
  pub(crate) license: Option<String>,
  #[allow(dead_code)]
  pub(crate) authors: Option<Vec<String>>,
  #[serde(rename = "default-run")]
  pub(crate) default_run: Option<String>,
}

pub(crate) fn default_version() -> String {
  "0.1.0".to_string()
}

pub(crate) fn default_std() -> String {
  "c++23".to_string()
}

pub(crate) fn default_c_std() -> String {
  "c17".to_string()
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct LibConfig {
  pub(crate) name: Option<String>,
  #[serde(default = "default_lib_kind")]
  pub(crate) kind: String, // "static" | "shared" | "header-only"
  #[serde(rename = "export-pc", default = "default_true")]
  pub(crate) export_pc: bool,
}

impl Default for LibConfig {
  fn default() -> Self {
    Self {
      name: None,
      kind: default_lib_kind(),
      export_pc: default_true(),
    }
  }
}

pub(crate) fn effective_export_pc(has_lib_target: bool, lib: Option<&LibConfig>) -> bool {
  if !has_lib_target {
    return false;
  }
  match lib {
    Some(config) => config.export_pc,
    None => true,
  }
}

pub(crate) fn default_lib_kind() -> String {
  "static".to_string()
}

pub(crate) fn default_true() -> bool {
  true
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct BinConfig {
  pub(crate) name: String,
  pub(crate) path: String,
  #[serde(default)]
  pub(crate) cflags: Vec<String>,
  #[serde(default)]
  pub(crate) cxxflags: Vec<String>,
  #[serde(default)]
  pub(crate) ldflags: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct TargetEntryConfig {
  pub(crate) name: String,
  pub(crate) path: String,
}

#[derive(Debug, Deserialize, Default, Clone)]
pub(crate) struct BuildConfig {
  #[serde(default)]
  pub(crate) werror: bool,
  #[serde(default)]
  pub(crate) pedantic: bool,
  #[serde(default)]
  pub(crate) cflags: Vec<String>,
  #[serde(default)]
  pub(crate) cxxflags: Vec<String>,
  #[serde(default)]
  pub(crate) ldflags: Vec<String>,
  #[serde(default)]
  pub(crate) defines: BTreeMap<String, String>,
  #[serde(rename = "include-dirs", default)]
  pub(crate) include_dirs: Vec<String>,
  #[serde(default)]
  pub(crate) exclude: Vec<String>,
}

#[derive(Debug, Deserialize, Default, Clone)]
pub(crate) struct ToolchainConfig {
  pub(crate) cc: Option<String>,
  pub(crate) cxx: Option<String>,
  pub(crate) ar: Option<String>,
  pub(crate) linker: Option<String>,
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct QtConfig {
  #[serde(default = "default_true")]
  pub(crate) enabled: bool,
  #[serde(default = "default_qt_version")]
  pub(crate) version: String, // "6" or "5"
  #[serde(default = "default_qt_modules")]
  pub(crate) modules: Vec<String>,
}

pub(crate) fn default_qt_version() -> String {
  "6".to_string()
}

pub(crate) fn default_qt_modules() -> Vec<String> {
  vec!["Widgets".to_string()]
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub(crate) enum DepValue {
  Simple(String),
  Detailed(DepDetail),
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct DepDetail {
  pub(crate) version: Option<String>,
  #[serde(default)]
  pub(crate) modules: Vec<String>,
  #[serde(default)]
  pub(crate) optional: bool,
  pub(crate) path: Option<String>,
  #[serde(default = "default_true")]
  pub(crate) pkgconf: bool,
  #[serde(default)]
  pub(crate) cflags: Vec<String>,
  #[serde(default)]
  pub(crate) libs: Vec<String>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub(crate) enum OptLevel {
  Num(u8),
  Str(String),
}

impl OptLevel {
  pub(crate) fn as_flag(&self) -> String {
    match self {
      OptLevel::Num(n) => format!("-O{n}"),
      OptLevel::Str(s) => format!("-O{s}"),
    }
  }
}

#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub(crate) enum LtoSetting {
  Bool(bool),
  Mode(String),
}

impl LtoSetting {
  pub(crate) fn is_enabled(&self) -> bool {
    match self {
      LtoSetting::Bool(value) => *value,
      LtoSetting::Mode(mode) => mode != "off" && mode != "false",
    }
  }

  pub(crate) fn as_flag(&self, is_clang: bool) -> Option<String> {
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
pub(crate) struct ProfileConfig {
  #[serde(rename = "opt-level")]
  pub(crate) opt_level: Option<OptLevel>,
  pub(crate) debug: Option<bool>,
  #[serde(default)]
  pub(crate) sanitizers: Vec<String>,
  pub(crate) lto: Option<LtoSetting>,
  #[serde(default)]
  pub(crate) strip: bool,
  #[serde(default)]
  pub(crate) rpath: bool,
  pub(crate) defines: Option<Vec<String>>,
  #[serde(default)]
  pub(crate) cflags: Vec<String>,
  #[serde(default)]
  pub(crate) cxxflags: Vec<String>,
  #[serde(default)]
  pub(crate) ldflags: Vec<String>,
}

impl ProfileConfig {
  pub(crate) fn builtin_defaults(profile: &str) -> Self {
    if profile == "release" {
      Self {
        opt_level: Some(OptLevel::Num(3)),
        debug: Some(false),
        defines: Some(vec!["NDEBUG".to_string()]),
        ..Default::default()
      }
    } else {
      Self {
        opt_level: Some(OptLevel::Num(0)),
        debug: Some(true),
        defines: Some(Vec::new()),
        ..Default::default()
      }
    }
  }

  pub(crate) fn inherit_builtin_defaults(mut self, profile: &str) -> Self {
    let defaults = Self::builtin_defaults(profile);
    self.opt_level = self.opt_level.or(defaults.opt_level);
    self.debug = self.debug.or(defaults.debug);
    self.defines = self.defines.or(defaults.defines);
    self
  }

  pub(crate) fn resolve_for(profiles: &BTreeMap<String, ProfileConfig>, profile: &str) -> Self {
    match profiles.get(profile) {
      Some(config) => config.clone().inherit_builtin_defaults(profile),
      None => Self::builtin_defaults(profile),
    }
  }
}

#[derive(Debug, Clone)]
pub(crate) struct DepSpec {
  pub(crate) name: String,
  pub(crate) version: Option<String>,
  pub(crate) modules: Vec<String>,
  pub(crate) optional: bool,
  pub(crate) path: Option<String>,
  pub(crate) use_pkgconf: bool,
  pub(crate) extra_cflags: Vec<String>,
  pub(crate) extra_libs: Vec<String>,
}

pub(crate) fn read_manifest_excludes(project_dir: &Path) -> Vec<String> {
  let Ok(raw) = fs::read_to_string(project_dir.join("Jekt.toml")) else {
    return Vec::new();
  };
  toml::from_str::<Manifest>(&raw).ok().and_then(|m| m.build).map(|b| b.exclude).unwrap_or_default()
}

pub(crate) fn load_manifest(project_dir: &Path) -> Result<Manifest, String> {
  let raw = fs::read_to_string(project_dir.join("Jekt.toml")).map_err(|e| format!("Failed to read Jekt.toml: {e}"))?;
  toml::from_str(&raw).map_err(|e| format!("Failed to parse Jekt.toml: {e}"))
}

pub(crate) fn translate_version_req(req: Option<&str>) -> Vec<String> {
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

pub(crate) fn resolve_active_dependency_maps(
  manifest: &Manifest,
  features: &[String],
  no_default_features: bool,
) -> (BTreeSet<String>, BTreeMap<String, DepSpec>, BTreeMap<String, DepSpec>) {
  let mut pub_deps = parse_dep_map(manifest.dependencies.clone());
  let mut priv_deps = parse_dep_map(manifest.private_dependencies.clone());
  let features_map = manifest.features.clone().unwrap_or_default();
  let mut queue = Vec::new();
  if !no_default_features && let Some(defaults) = features_map.get("default") {
    queue.extend(defaults.clone());
  }
  queue.extend(features.to_vec());
  let mut active_features = BTreeSet::new();
  while let Some(feature) = queue.first().cloned() {
    queue.remove(0);
    if !active_features.insert(feature.clone()) {
      continue;
    }
    if let Some(items) = features_map.get(&feature) {
      for item in items {
        if features_map.contains_key(item) {
          queue.push(item.clone());
        } else if let Some(dep) = pub_deps.get_mut(item) {
          dep.optional = false;
        } else if let Some(dep) = priv_deps.get_mut(item) {
          dep.optional = false;
        }
      }
    }
  }
  (active_features, pub_deps, priv_deps)
}

pub(crate) fn parse_dep_map(raw: Option<BTreeMap<String, DepValue>>) -> BTreeMap<String, DepSpec> {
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

#[cfg(test)]
mod tests {
  use super::*;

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
  fn effective_export_pc_truth_table_and_lib_defaults() {
    let default_lib = LibConfig::default();
    assert_eq!(default_lib.kind, "static");
    assert!(default_lib.export_pc);
    assert!(!effective_export_pc(false, None));
    assert!(!effective_export_pc(false, Some(&default_lib)));
    assert!(effective_export_pc(true, None));
    assert!(effective_export_pc(true, Some(&default_lib)));
    let disabled = LibConfig {
      name: None,
      kind: "static".to_string(),
      export_pc: false,
    };
    assert!(!effective_export_pc(true, Some(&disabled)));
    let enabled = LibConfig {
      name: None,
      kind: "static".to_string(),
      export_pc: true,
    };
    assert!(effective_export_pc(true, Some(&enabled)));
  }

  fn parse_profile(extra: &str, profile: &str) -> ProfileConfig {
    let manifest: Manifest = toml::from_str(&format!("[package]\nname = \"demo\"\n\n{extra}")).expect("parse manifest");
    let profiles = manifest.profile.unwrap_or_default();
    ProfileConfig::resolve_for(&profiles, profile)
  }

  #[test]
  fn partial_release_profile_inherits_builtin_defaults() {
    let resolved = parse_profile("[profile.release]\nlto = true\n", "release");
    assert!(resolved.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O3"));
    assert_eq!(resolved.debug, Some(false));
    assert_eq!(resolved.defines, Some(vec!["NDEBUG".to_string()]));
    assert!(resolved.lto.as_ref().is_some_and(LtoSetting::is_enabled));
  }

  #[test]
  fn explicit_release_defines_empty_and_opt_level_override_defaults() {
    let resolved = parse_profile("[profile.release]\ndefines = []\nopt-level = 0\n", "release");
    assert_eq!(resolved.defines, Some(Vec::new()));
    assert!(resolved.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O0"));
    assert_eq!(resolved.debug, Some(false));

    let with_debug = parse_profile("[profile.release]\ndebug = true\ndefines = [\"CUSTOM\"]\n", "release");
    assert_eq!(with_debug.debug, Some(true));
    assert_eq!(with_debug.defines, Some(vec!["CUSTOM".to_string()]));
    assert!(with_debug.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O3"));
  }

  #[test]
  fn partial_dev_and_custom_profiles_inherit_dev_defaults() {
    let dev = parse_profile("[profile.dev]\nsanitizers = [\"address\"]\n", "dev");
    assert!(dev.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O0"));
    assert_eq!(dev.debug, Some(true));
    assert_eq!(dev.sanitizers, vec!["address".to_string()]);

    let custom = parse_profile("[profile.ci]\nstrip = true\n", "ci");
    assert!(custom.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O0"));
    assert_eq!(custom.debug, Some(true));
    assert!(custom.strip);

    let missing_release = parse_profile("", "release");
    assert!(missing_release.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O3"));
    assert_eq!(missing_release.debug, Some(false));
    assert_eq!(missing_release.defines, Some(vec!["NDEBUG".to_string()]));

    let missing_other = parse_profile("", "dev");
    assert!(missing_other.opt_level.as_ref().is_some_and(|level| level.as_flag() == "-O0"));
    assert_eq!(missing_other.debug, Some(true));
    assert_eq!(missing_other.defines, Some(Vec::new()));
  }
}
