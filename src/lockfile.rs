use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::cli::ResolvedBuildConfig;
use crate::manifest::{Manifest, load_manifest, parse_dep_map, resolve_active_dependency_maps};
use crate::pkgconf::{query_modversion, query_requires};

pub(crate) const LOCKFILE_NAME: &str = "Jekt.lock";
pub(crate) const LOCKFILE_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum LockSource {
  PkgConf,
  Workspace,
}

impl LockSource {
  fn as_str(self) -> &'static str {
    match self {
      LockSource::PkgConf => "pkgconf",
      LockSource::Workspace => "workspace",
    }
  }

  fn parse(raw: &str) -> Option<Self> {
    match raw {
      "pkgconf" => Some(LockSource::PkgConf),
      "workspace" => Some(LockSource::Workspace),
      _ => None,
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LockedPackage {
  pub(crate) name: String,
  pub(crate) source: LockSource,
  pub(crate) version: String,
  pub(crate) path: Option<String>,
  pub(crate) requires: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnqueryableDep {
  pub(crate) name: String,
  pub(crate) reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LockCollection {
  pub(crate) lockfile: Lockfile,
  pub(crate) unqueryable: Vec<UnqueryableDep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lockfile {
  pub(crate) version: u32,
  pub(crate) packages: Vec<LockedPackage>,
}

impl Default for Lockfile {
  fn default() -> Self {
    Self {
      version: LOCKFILE_VERSION,
      packages: Vec::new(),
    }
  }
}

#[derive(Debug, Deserialize)]
struct RawLockfile {
  version: u32,
  #[serde(default, rename = "package")]
  packages: Vec<RawLockedPackage>,
}

#[derive(Debug, Deserialize)]
struct RawLockedPackage {
  name: String,
  source: String,
  version: String,
  path: Option<String>,
  #[serde(default)]
  requires: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LockDiff {
  Added(LockedPackage),
  Removed(LockedPackage),
  Changed {
    name: String,
    before: LockedPackage,
    after: LockedPackage,
  },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockMode {
  Default,
  Locked,
  Update,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UnqueryableAction {
  Error(String),
  WarnMissing(String),
  WarnExisting(String),
}

impl LockMode {
  pub(crate) fn from_flags(locked: bool, update_lock: bool) -> Result<Self, String> {
    match (locked, update_lock) {
      (true, true) => Err("--locked and --update-lock cannot be used together".to_string()),
      (true, false) => Ok(LockMode::Locked),
      (false, true) => Ok(LockMode::Update),
      (false, false) => Ok(LockMode::Default),
    }
  }
}

fn format_unqueryable(unqueryable: &[UnqueryableDep]) -> String {
  let mut sorted: Vec<&UnqueryableDep> = unqueryable.iter().collect();
  sorted.sort_by(|left, right| left.name.cmp(&right.name));
  sorted
    .into_iter()
    .map(|dep| format!("- {}: {}", dep.name, dep.reason))
    .collect::<Vec<_>>()
    .join("\n")
}

fn unqueryable_action(mode: LockMode, lock_exists: bool, unqueryable: &[UnqueryableDep]) -> Option<UnqueryableAction> {
  if unqueryable.is_empty() {
    return None;
  }
  let list = format_unqueryable(unqueryable);
  match mode {
    LockMode::Update => Some(UnqueryableAction::Error(format!(
      "Cannot update {LOCKFILE_NAME}: dependency resolution was incomplete.\nUnqueryable pkgconf dependencies:\n{list}\n{LOCKFILE_NAME} was not written or updated."
    ))),
    LockMode::Locked => Some(UnqueryableAction::Error(if lock_exists {
      format!(
        "Cannot verify {LOCKFILE_NAME}: dependency resolution was incomplete.\nUnqueryable pkgconf dependencies:\n{list}\nRun with --update-lock after fixing dependencies to refresh {LOCKFILE_NAME}."
      )
    } else {
      format!(
        "{LOCKFILE_NAME} is missing and dependency resolution was incomplete.\nUnqueryable pkgconf dependencies:\n{list}\n{LOCKFILE_NAME} was not created."
      )
    })),
    LockMode::Default => Some(if lock_exists {
      UnqueryableAction::WarnExisting(format!(
        "warning: {LOCKFILE_NAME} was not updated because dependency resolution was incomplete.\nUnqueryable pkgconf dependencies:\n{list}"
      ))
    } else {
      UnqueryableAction::WarnMissing(format!(
        "warning: {LOCKFILE_NAME} was not created because dependency resolution was incomplete.\nUnqueryable pkgconf dependencies:\n{list}"
      ))
    }),
  }
}

pub(crate) fn clean_require_name(raw: &str) -> Option<String> {
  let token = raw.split_whitespace().next()?;
  let name = token.split(['<', '>', '=']).next().unwrap_or("").trim();
  if name.is_empty() { None } else { Some(name.to_string()) }
}

pub(crate) fn normalize_requires(raw: &[String]) -> Vec<String> {
  let mut names = BTreeSet::new();
  for entry in raw {
    if let Some(name) = clean_require_name(entry) {
      names.insert(name);
    }
  }
  names.into_iter().collect()
}

pub(crate) fn canonicalize_lockfile(mut lockfile: Lockfile) -> Lockfile {
  for package in &mut lockfile.packages {
    package.requires = normalize_requires(&package.requires);
  }
  lockfile.packages.sort_by(|left, right| {
    left
      .name
      .cmp(&right.name)
      .then_with(|| left.source.as_str().cmp(right.source.as_str()))
      .then_with(|| left.path.cmp(&right.path))
      .then_with(|| left.version.cmp(&right.version))
  });
  lockfile
}

fn escape_toml_string(raw: &str) -> String {
  let mut out = String::with_capacity(raw.len() + 2);
  out.push('"');
  for ch in raw.chars() {
    match ch {
      '\\' => out.push_str("\\\\"),
      '"' => out.push_str("\\\""),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
      ch => out.push(ch),
    }
  }
  out.push('"');
  out
}

pub(crate) fn render_lockfile(lockfile: &Lockfile) -> String {
  let lockfile = canonicalize_lockfile(lockfile.clone());
  let mut out = String::new();
  out.push_str("# This file is automatically generated by Jekt.\n");
  out.push_str("# Do not edit manually.\n");
  out.push_str(&format!("version = {}\n", lockfile.version));
  for package in &lockfile.packages {
    out.push('\n');
    out.push_str("[[package]]\n");
    out.push_str(&format!("name = {}\n", escape_toml_string(&package.name)));
    out.push_str(&format!("source = {}\n", escape_toml_string(package.source.as_str())));
    out.push_str(&format!("version = {}\n", escape_toml_string(&package.version)));
    if package.source == LockSource::Workspace
      && let Some(path) = &package.path
    {
      out.push_str(&format!("path = {}\n", escape_toml_string(path)));
    }
    let requires = package.requires.iter().map(|name| escape_toml_string(name)).collect::<Vec<_>>().join(", ");
    out.push_str(&format!("requires = [{requires}]\n"));
  }
  out
}

pub(crate) fn parse_lockfile(raw: &str) -> Result<Lockfile, String> {
  let parsed: RawLockfile = toml::from_str(raw).map_err(|e| format!("Failed to parse {LOCKFILE_NAME}: {e}"))?;
  if parsed.version != LOCKFILE_VERSION {
    return Err(format!(
      "Unsupported {LOCKFILE_NAME} version {}; expected {}. Run with --update-lock or delete {LOCKFILE_NAME} to regenerate it.",
      parsed.version, LOCKFILE_VERSION
    ));
  }
  let mut packages = Vec::with_capacity(parsed.packages.len());
  for raw_package in parsed.packages {
    let source = LockSource::parse(&raw_package.source).ok_or_else(|| {
      format!(
        "Invalid source '{}' for package '{}' in {LOCKFILE_NAME}",
        raw_package.source, raw_package.name
      )
    })?;
    match source {
      LockSource::Workspace => {
        let Some(path) = raw_package.path.filter(|path| !path.is_empty()) else {
          return Err(format!(
            "Workspace package '{}' in {LOCKFILE_NAME} must include a non-empty path",
            raw_package.name
          ));
        };
        packages.push(LockedPackage {
          name: raw_package.name,
          source,
          version: raw_package.version,
          path: Some(path),
          requires: raw_package.requires,
        });
      }
      LockSource::PkgConf => {
        if raw_package.path.is_some() {
          return Err(format!(
            "pkgconf package '{}' in {LOCKFILE_NAME} must not include path",
            raw_package.name
          ));
        }
        packages.push(LockedPackage {
          name: raw_package.name,
          source,
          version: raw_package.version,
          path: None,
          requires: raw_package.requires,
        });
      }
    }
  }
  Ok(canonicalize_lockfile(Lockfile {
    version: parsed.version,
    packages,
  }))
}

pub(crate) fn diff_lockfiles(expected: &Lockfile, actual: &Lockfile) -> Vec<LockDiff> {
  let expected = canonicalize_lockfile(expected.clone());
  let actual = canonicalize_lockfile(actual.clone());
  let expected_map: BTreeMap<&str, &LockedPackage> =
    expected.packages.iter().map(|package| (package.name.as_str(), package)).collect();
  let actual_map: BTreeMap<&str, &LockedPackage> =
    actual.packages.iter().map(|package| (package.name.as_str(), package)).collect();
  let mut names = BTreeSet::new();
  names.extend(expected_map.keys().copied());
  names.extend(actual_map.keys().copied());
  let mut diffs = Vec::new();
  for name in names {
    match (actual_map.get(name), expected_map.get(name)) {
      (None, Some(after)) => diffs.push(LockDiff::Added((*after).clone())),
      (Some(before), None) => diffs.push(LockDiff::Removed((*before).clone())),
      (Some(before), Some(after)) => {
        if *before != *after {
          diffs.push(LockDiff::Changed {
            name: name.to_string(),
            before: (*before).clone(),
            after: (*after).clone(),
          });
        }
      }
      (None, None) => {}
    }
  }
  diffs
}

fn format_optional(value: Option<&str>) -> String {
  value.map(str::to_string).unwrap_or_else(|| "(none)".to_string())
}

fn format_requires(requires: &[String]) -> String {
  if requires.is_empty() { "[]".to_string() } else { format!("[{}]", requires.join(", ")) }
}

pub(crate) fn format_diff(diffs: &[LockDiff]) -> String {
  let mut lines = Vec::new();
  for diff in diffs {
    match diff {
      LockDiff::Added(package) => {
        let path = package.path.as_deref().map(|path| format!(", path={path}")).unwrap_or_default();
        lines.push(format!(
          "+ {} {} ({}{}) requires={}",
          package.name,
          package.version,
          package.source.as_str(),
          path,
          format_requires(&package.requires)
        ));
      }
      LockDiff::Removed(package) => {
        let path = package.path.as_deref().map(|path| format!(", path={path}")).unwrap_or_default();
        lines.push(format!(
          "- {} {} ({}{}) requires={}",
          package.name,
          package.version,
          package.source.as_str(),
          path,
          format_requires(&package.requires)
        ));
      }
      LockDiff::Changed { name, before, after } => {
        lines.push(format!("~ {name}"));
        if before.source != after.source {
          lines.push(format!("    source: {} -> {}", before.source.as_str(), after.source.as_str()));
        }
        if before.version != after.version {
          lines.push(format!("    version: {} -> {}", before.version, after.version));
        }
        if before.path != after.path {
          lines.push(format!(
            "    path: {} -> {}",
            format_optional(before.path.as_deref()),
            format_optional(after.path.as_deref())
          ));
        }
        if before.requires != after.requires {
          lines.push(format!(
            "    requires: {} -> {}",
            format_requires(&before.requires),
            format_requires(&after.requires)
          ));
        }
      }
    }
  }
  lines.join("\n")
}

pub(crate) fn manifest_require_names(manifest: &Manifest, features: &[String], no_default_features: bool) -> Vec<String> {
  let (_active_features, pub_deps, priv_deps) = resolve_active_dependency_maps(manifest, features, no_default_features);
  let dev_deps = parse_dep_map(manifest.dev_dependencies.clone());
  let workspace_deps = parse_dep_map(manifest.workspace_dependencies.clone());
  let mut names = BTreeSet::new();
  for dep in pub_deps.values().chain(priv_deps.values()) {
    if !dep.optional && dep.use_pkgconf {
      names.insert(dep.name.clone());
    }
  }
  for dep in dev_deps.values() {
    if dep.use_pkgconf {
      names.insert(dep.name.clone());
    }
  }
  for dep in workspace_deps.values() {
    if dep.use_pkgconf {
      names.insert(dep.name.clone());
    }
  }
  names.into_iter().collect()
}

fn collect_from_project(
  project_dir: &Path,
  manifest: &Manifest,
  root_canon: &Path,
  cfg: &ResolvedBuildConfig,
  packages: &mut BTreeMap<String, LockedPackage>,
  unqueryable: &mut BTreeMap<String, String>,
  visited: &mut HashSet<std::path::PathBuf>,
) -> Result<(), String> {
  let project_canon = fs::canonicalize(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
  if !visited.insert(project_canon) {
    return Ok(());
  }

  let (_active_features, pub_deps, priv_deps) =
    resolve_active_dependency_maps(manifest, &cfg.features, cfg.no_default_features);
  let dev_deps = parse_dep_map(manifest.dev_dependencies.clone());
  let mut pkgconf_names = BTreeSet::new();
  for dep in pub_deps.values().chain(priv_deps.values()) {
    if !dep.optional && dep.use_pkgconf {
      pkgconf_names.insert(dep.name.clone());
    }
  }
  for dep in dev_deps.values() {
    if dep.use_pkgconf {
      pkgconf_names.insert(dep.name.clone());
    }
  }
  for name in pkgconf_names {
    if packages.contains_key(&name) {
      continue;
    }
    let version = match query_modversion(&cfg.pkgconf_bin, &[], &name) {
      Ok(version) => version,
      Err(err) => {
        unqueryable.entry(name.clone()).or_insert(err);
        continue;
      }
    };
    let raw_requires = match query_requires(&cfg.pkgconf_bin, &[], &name) {
      Ok(requires) => requires,
      Err(err) => {
        unqueryable.entry(name.clone()).or_insert(err);
        continue;
      }
    };
    packages.insert(
      name.clone(),
      LockedPackage {
        name,
        source: LockSource::PkgConf,
        version,
        path: None,
        requires: normalize_requires(&raw_requires),
      },
    );
  }

  let workspace_deps = parse_dep_map(manifest.workspace_dependencies.clone());
  for dep in workspace_deps.values() {
    let Some(rel_path) = dep.path.as_deref() else {
      continue;
    };
    if !dep.use_pkgconf {
      continue;
    }
    let sub_dir = project_dir.join(rel_path);
    let sub_canon = fs::canonicalize(&sub_dir).map_err(|e| {
      format!(
        "Failed to resolve workspace dependency '{}' at {}: {e}",
        dep.name,
        sub_dir.display()
      )
    })?;
    let sub_manifest =
      load_manifest(&sub_canon).map_err(|e| format!("Failed to load workspace dependency '{}': {e}", dep.name))?;
    let relative = crate::pkg_edit::relative_path_between(root_canon, &sub_canon);
    let requires = manifest_require_names(&sub_manifest, &cfg.features, cfg.no_default_features);
    packages.entry(dep.name.clone()).or_insert_with(|| LockedPackage {
      name: dep.name.clone(),
      source: LockSource::Workspace,
      version: sub_manifest.package.version.clone(),
      path: Some(relative),
      requires,
    });
    collect_from_project(&sub_canon, &sub_manifest, root_canon, cfg, packages, unqueryable, visited)?;
  }
  Ok(())
}

pub(crate) fn collect_lockfile(
  root_dir: &Path,
  manifest: &Manifest,
  cfg: &ResolvedBuildConfig,
) -> Result<LockCollection, String> {
  let root_canon = fs::canonicalize(root_dir).unwrap_or_else(|_| root_dir.to_path_buf());
  let mut packages = BTreeMap::new();
  let mut unqueryable = BTreeMap::new();
  let mut visited = HashSet::new();
  collect_from_project(
    root_dir,
    manifest,
    &root_canon,
    cfg,
    &mut packages,
    &mut unqueryable,
    &mut visited,
  )?;
  let lockfile = canonicalize_lockfile(Lockfile {
    version: LOCKFILE_VERSION,
    packages: packages.into_values().collect(),
  });
  let unqueryable = unqueryable.into_iter().map(|(name, reason)| UnqueryableDep { name, reason }).collect();
  Ok(LockCollection { lockfile, unqueryable })
}

pub(crate) fn sync_lockfile(
  root_dir: &Path,
  manifest: &Manifest,
  cfg: &ResolvedBuildConfig,
  mode: LockMode,
) -> Result<(), String> {
  let collection = collect_lockfile(root_dir, manifest, cfg)?;
  let expected = collection.lockfile;
  let lock_path = root_dir.join(LOCKFILE_NAME);
  let existing_raw = match fs::read_to_string(&lock_path) {
    Ok(raw) => Some(raw),
    Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
    Err(err) => return Err(format!("Failed to read {LOCKFILE_NAME}: {err}")),
  };
  if let Some(action) = unqueryable_action(mode, existing_raw.is_some(), &collection.unqueryable) {
    match action {
      UnqueryableAction::Error(message) => return Err(message),
      UnqueryableAction::WarnMissing(message) => {
        eprintln!("{message}");
        return Ok(());
      }
      UnqueryableAction::WarnExisting(message) => {
        eprintln!("{message}");
        let raw = existing_raw.as_deref().unwrap_or_default();
        let actual = parse_lockfile(raw)?;
        let diffs = diff_lockfiles(&expected, &actual);
        if !diffs.is_empty() {
          eprintln!(
            "warning: {LOCKFILE_NAME} is out of date (omitted unqueryable dependencies appear as removals):\n{}\nRun with --update-lock to refresh {LOCKFILE_NAME}.",
            format_diff(&diffs)
          );
        }
        return Ok(());
      }
    }
  }
  match mode {
    LockMode::Locked => {
      let Some(raw) = existing_raw else {
        return Err(format!("{LOCKFILE_NAME} is missing; run with --update-lock to create it"));
      };
      let actual = parse_lockfile(&raw)?;
      let diffs = diff_lockfiles(&expected, &actual);
      if diffs.is_empty() {
        Ok(())
      } else {
        Err(format!(
          "{LOCKFILE_NAME} is out of date:\n{}\nRun with --update-lock to refresh {LOCKFILE_NAME}.",
          format_diff(&diffs)
        ))
      }
    }
    LockMode::Update => {
      let rendered = render_lockfile(&expected);
      if existing_raw.as_deref() == Some(rendered.as_str()) {
        return Ok(());
      }
      fs::write(&lock_path, rendered).map_err(|e| format!("Failed to write {LOCKFILE_NAME}: {e}"))
    }
    LockMode::Default => match existing_raw {
      None => {
        let rendered = render_lockfile(&expected);
        fs::write(&lock_path, rendered).map_err(|e| format!("Failed to write {LOCKFILE_NAME}: {e}"))
      }
      Some(raw) => {
        let actual = parse_lockfile(&raw)?;
        let diffs = diff_lockfiles(&expected, &actual);
        if !diffs.is_empty() {
          eprintln!(
            "warning: {LOCKFILE_NAME} is out of date:\n{}\nRun with --update-lock to refresh {LOCKFILE_NAME}.",
            format_diff(&diffs)
          );
        }
        Ok(())
      }
    },
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn package(name: &str, source: LockSource, version: &str) -> LockedPackage {
    LockedPackage {
      name: name.to_string(),
      source,
      version: version.to_string(),
      path: None,
      requires: Vec::new(),
    }
  }

  #[test]
  fn lockfile_round_trips_special_names_versions_and_paths() {
    let lockfile = canonicalize_lockfile(Lockfile {
      version: LOCKFILE_VERSION,
      packages: vec![
        LockedPackage {
          name: "libfoo.2".to_string(),
          source: LockSource::PkgConf,
          version: "20240501".to_string(),
          path: None,
          requires: vec!["zlib".to_string(), "gtk+-3.0".to_string()],
        },
        LockedPackage {
          name: "gtk+-3.0".to_string(),
          source: LockSource::Workspace,
          version: "1:1.2.3".to_string(),
          path: Some("../gtk win".to_string()),
          requires: vec!["libfoo.2".to_string()],
        },
        LockedPackage {
          name: "weird\"pkg\\".to_string(),
          source: LockSource::PkgConf,
          version: "6.8".to_string(),
          path: None,
          requires: Vec::new(),
        },
      ],
    });
    let rendered = render_lockfile(&lockfile);
    assert!(rendered.contains("version = 1"));
    assert!(rendered.contains("name = \"gtk+-3.0\""));
    assert!(rendered.contains("path = \"../gtk win\""));
    assert!(rendered.contains("version = \"1:1.2.3\""));
    let parsed = parse_lockfile(&rendered).expect("parse rendered lockfile");
    assert_eq!(parsed, lockfile);
  }

  #[test]
  fn canonicalize_sorts_and_strips_constraints() {
    let lockfile = canonicalize_lockfile(Lockfile {
      version: LOCKFILE_VERSION,
      packages: vec![
        LockedPackage {
          name: "zeta".to_string(),
          source: LockSource::Workspace,
          version: "1.0".to_string(),
          path: Some("../zeta".to_string()),
          requires: vec!["zlib >= 1.2".to_string(), "zlib = 3.0".to_string(), "alpha < 2".to_string()],
        },
        package("alpha", LockSource::PkgConf, "2.0"),
      ],
    });
    let names: Vec<&str> = lockfile.packages.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "zeta"]);
    assert_eq!(lockfile.packages[1].requires, vec!["alpha", "zlib"]);
  }

  #[test]
  fn parse_rejects_invalid_schema_variants() {
    let wrong_version = "version = 2\n\n[[package]]\nname = \"a\"\nsource = \"pkgconf\"\nversion = \"1\"\n";
    let err = parse_lockfile(wrong_version).expect_err("reject version 2");
    assert!(err.contains("Unsupported Jekt.lock version 2"), "err: {err}");

    let missing_path = "version = 1\n\n[[package]]\nname = \"a\"\nsource = \"workspace\"\nversion = \"1\"\n";
    let err = parse_lockfile(missing_path).expect_err("reject missing path");
    assert!(err.contains("must include a non-empty path"), "err: {err}");

    let pkgconf_path = "version = 1\n\n[[package]]\nname = \"a\"\nsource = \"pkgconf\"\nversion = \"1\"\npath = \"../a\"\n";
    let err = parse_lockfile(pkgconf_path).expect_err("reject pkgconf path");
    assert!(err.contains("must not include path"), "err: {err}");
  }

  #[test]
  fn diff_reports_added_removed_and_changed_entries() {
    let expected = Lockfile {
      version: LOCKFILE_VERSION,
      packages: vec![
        LockedPackage {
          name: "added".to_string(),
          source: LockSource::PkgConf,
          version: "1.0".to_string(),
          path: None,
          requires: vec!["zlib".to_string()],
        },
        LockedPackage {
          name: "changed".to_string(),
          source: LockSource::Workspace,
          version: "2.0".to_string(),
          path: Some("../new".to_string()),
          requires: vec!["alpha".to_string()],
        },
        package("same", LockSource::PkgConf, "1.0"),
      ],
    };
    let actual = Lockfile {
      version: LOCKFILE_VERSION,
      packages: vec![
        LockedPackage {
          name: "removed".to_string(),
          source: LockSource::PkgConf,
          version: "1.0".to_string(),
          path: None,
          requires: Vec::new(),
        },
        LockedPackage {
          name: "changed".to_string(),
          source: LockSource::PkgConf,
          version: "1.0".to_string(),
          path: None,
          requires: Vec::new(),
        },
        package("same", LockSource::PkgConf, "1.0"),
      ],
    };
    let diffs = diff_lockfiles(&expected, &actual);
    let formatted = format_diff(&diffs);
    assert!(
      formatted.contains("+ added 1.0 (pkgconf) requires=[zlib]"),
      "diff:\n{formatted}"
    );
    assert!(
      formatted.contains("- removed 1.0 (pkgconf) requires=[]"),
      "diff:\n{formatted}"
    );
    assert!(formatted.contains("~ changed"), "diff:\n{formatted}");
    assert!(formatted.contains("source: pkgconf -> workspace"), "diff:\n{formatted}");
    assert!(formatted.contains("version: 1.0 -> 2.0"), "diff:\n{formatted}");
    assert!(formatted.contains("path: (none) -> ../new"), "diff:\n{formatted}");
    assert!(formatted.contains("requires: [] -> [alpha]"), "diff:\n{formatted}");
    assert_eq!(diff_lockfiles(&expected, &expected), Vec::new());
    assert_eq!(format_diff(&[]), "");
  }

  #[test]
  fn clean_require_name_strips_operators() {
    assert_eq!(clean_require_name("zlib >= 1.2").as_deref(), Some("zlib"));
    assert_eq!(clean_require_name("gtk+-3.0 = 3.0").as_deref(), Some("gtk+-3.0"));
    assert_eq!(clean_require_name("libfoo.2<2"), Some("libfoo.2".to_string()));
    assert_eq!(clean_require_name("   "), None);
  }

  #[test]
  fn format_unqueryable_sorts_deterministically() {
    let deps = vec![
      UnqueryableDep {
        name: "zeta".to_string(),
        reason: "missing zeta".to_string(),
      },
      UnqueryableDep {
        name: "alpha".to_string(),
        reason: "missing alpha".to_string(),
      },
    ];
    assert_eq!(format_unqueryable(&deps), "- alpha: missing alpha\n- zeta: missing zeta");
  }

  #[test]
  fn unqueryable_action_decides_by_mode_and_lock_presence() {
    let deps = vec![UnqueryableDep {
      name: "missing".to_string(),
      reason: "Package 'missing' not found".to_string(),
    }];
    assert_eq!(unqueryable_action(LockMode::Default, false, &[]), None);

    for lock_exists in [false, true] {
      let action = unqueryable_action(LockMode::Update, lock_exists, &deps).expect("update action");
      match action {
        UnqueryableAction::Error(message) => {
          assert!(message.contains("Cannot update Jekt.lock"), "message:\n{message}");
          assert!(
            message.contains("- missing: Package 'missing' not found"),
            "message:\n{message}"
          );
          assert!(message.contains("was not written or updated"), "message:\n{message}");
        }
        other => panic!("unexpected action: {other:?}"),
      }
    }

    match unqueryable_action(LockMode::Locked, true, &deps).expect("locked existing action") {
      UnqueryableAction::Error(message) => {
        assert!(message.contains("Cannot verify Jekt.lock"), "message:\n{message}");
        assert!(
          message.contains("- missing: Package 'missing' not found"),
          "message:\n{message}"
        );
        assert!(!message.contains("- missing 1.0"), "message:\n{message}");
      }
      other => panic!("unexpected action: {other:?}"),
    }

    match unqueryable_action(LockMode::Locked, false, &deps).expect("locked missing action") {
      UnqueryableAction::Error(message) => {
        assert!(message.contains("Jekt.lock is missing"), "message:\n{message}");
        assert!(
          message.contains("- missing: Package 'missing' not found"),
          "message:\n{message}"
        );
        assert!(message.contains("was not created"), "message:\n{message}");
      }
      other => panic!("unexpected action: {other:?}"),
    }

    match unqueryable_action(LockMode::Default, false, &deps).expect("default missing action") {
      UnqueryableAction::WarnMissing(message) => {
        assert!(message.contains("Jekt.lock was not created"), "message:\n{message}");
        assert!(
          message.contains("- missing: Package 'missing' not found"),
          "message:\n{message}"
        );
      }
      other => panic!("unexpected action: {other:?}"),
    }

    match unqueryable_action(LockMode::Default, true, &deps).expect("default existing action") {
      UnqueryableAction::WarnExisting(message) => {
        assert!(message.contains("Jekt.lock was not updated"), "message:\n{message}");
        assert!(
          message.contains("- missing: Package 'missing' not found"),
          "message:\n{message}"
        );
      }
      other => panic!("unexpected action: {other:?}"),
    }
  }
}
