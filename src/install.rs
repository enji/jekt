use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

use walkdir::WalkDir;

use crate::cli::{InstallArgs, ResolvedBuildConfig, UninstallArgs};
use crate::manifest::{BinConfig, DepSpec, Manifest, effective_export_pc, load_manifest};
use crate::pkgconf::write_install_pc_file;
use crate::scanner::{ProjectFiles, exe_filename, is_path_excluded, resolve_bin_targets, scan_project_files};

pub(crate) fn resolve_install_prefix(
  cli_prefix: Option<&Path>,
  home_os: Option<&OsStr>,
  cwd: &Path,
) -> Result<PathBuf, String> {
  if let Some(prefix) = cli_prefix {
    return Ok(if prefix.is_absolute() { prefix.to_path_buf() } else { cwd.join(prefix) });
  }
  let home = home_os
    .filter(|home| !home.is_empty())
    .ok_or_else(|| "HOME is not set or empty; pass --prefix <path> or set HOME to choose an install prefix".to_string())?;
  Ok(PathBuf::from(home).join(".jekt"))
}

pub(crate) fn resolve_destdir(cli_destdir: Option<&Path>, env_destdir: Option<&OsStr>) -> Option<PathBuf> {
  if let Some(destdir) = cli_destdir {
    return Some(destdir.to_path_buf());
  }
  env_destdir.filter(|destdir| !destdir.is_empty()).map(PathBuf::from)
}

pub(crate) fn join_destdir(destdir: Option<&Path>, prefix: &Path) -> PathBuf {
  let Some(destdir) = destdir else {
    return prefix.to_path_buf();
  };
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

pub(crate) fn is_dir_in_path(dir: &Path, path_var: Option<&OsStr>) -> bool {
  let Some(path_var) = path_var else {
    return false;
  };
  let dir_canon = fs::canonicalize(dir).ok();
  for entry in std::env::split_paths(path_var) {
    if entry.as_os_str().is_empty() {
      continue;
    }
    if entry.components().eq(dir.components()) {
      return true;
    }
    if let Some(ref canon_dir) = dir_canon
      && let Ok(entry_canon) = fs::canonicalize(&entry)
      && &entry_canon == canon_dir
    {
      return true;
    }
  }
  false
}

pub(crate) fn plan_binary_installs(target_dir: &Path, bins: &[BinConfig], stage_prefix: &Path) -> Vec<(PathBuf, PathBuf)> {
  bins
    .iter()
    .map(|bin| {
      let file_name = exe_filename(&bin.name);
      (target_dir.join(&file_name), stage_prefix.join("bin").join(&file_name))
    })
    .collect()
}

pub(crate) fn plan_library_install(
  target_dir: &Path,
  lib_kind: &str,
  lib_base_name: &str,
  stage_prefix: &Path,
) -> Option<(PathBuf, PathBuf)> {
  let file_name = match lib_kind {
    "static" => format!("lib{lib_base_name}.a"),
    "shared" => format!("lib{lib_base_name}.so"),
    _ => return None,
  };
  Some((target_dir.join(&file_name), stage_prefix.join("lib").join(file_name)))
}

pub(crate) fn plan_header_installs(project_dir: &Path, stage_prefix: &Path, excludes: &[String]) -> Vec<(PathBuf, PathBuf)> {
  let include_dir = project_dir.join("include");
  if !include_dir.is_dir() {
    return Vec::new();
  }
  let is_ignored = |path: &Path| {
    path
      .file_name()
      .and_then(|name| name.to_str())
      .map(|name| matches!(name, "target" | ".git" | "build"))
      .unwrap_or(false)
      || is_path_excluded(project_dir, path, excludes)
  };
  let mut files = Vec::new();
  for entry in WalkDir::new(&include_dir)
    .into_iter()
    .filter_entry(|entry| !is_ignored(entry.path()))
    .filter_map(Result::ok)
  {
    if !entry.file_type().is_file() {
      continue;
    }
    let source = entry.path();
    let rel = source.strip_prefix(&include_dir).unwrap_or(source);
    files.push((source.to_path_buf(), stage_prefix.join("include").join(rel)));
  }
  files.sort_by(|left, right| left.0.cmp(&right.0));
  files
}

fn active_dependencies(manifest: &Manifest, cfg: &ResolvedBuildConfig) -> (Vec<DepSpec>, Vec<DepSpec>) {
  let (_active_features, pub_deps, priv_deps) =
    crate::manifest::resolve_active_dependency_maps(manifest, &cfg.features, cfg.no_default_features);
  (
    pub_deps.into_values().filter(|dep| !dep.optional).collect(),
    priv_deps.into_values().filter(|dep| !dep.optional).collect(),
  )
}

fn set_file_mode(path: &Path, mode: u32) -> Result<(), String> {
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
      .map_err(|e| format!("Failed to set permissions on {}: {e}", path.display()))
  }
  #[cfg(not(unix))]
  {
    let _ = (path, mode);
    Ok(())
  }
}

fn copy_file_with_mode(source: &Path, dest: &Path, mode: u32) -> Result<(), String> {
  if let Some(parent) = dest.parent() {
    fs::create_dir_all(parent).map_err(|e| format!("Failed to create install directory {}: {e}", parent.display()))?;
  }
  fs::copy(source, dest).map_err(|e| format!("Failed to install {} to {}: {e}", source.display(), dest.display()))?;
  set_file_mode(dest, mode)
}

struct InstallPlan {
  bin_plan: Vec<(PathBuf, PathBuf)>,
  lib_plan: Option<(PathBuf, PathBuf)>,
  header_plan: Vec<(PathBuf, PathBuf)>,
  pc_path: Option<PathBuf>,
  lib_kind: String,
  lib_base_name: String,
  include_exists: bool,
}

fn plan_install_targets(
  root_dir: &Path,
  target_dir: &Path,
  stage_prefix: &Path,
  manifest: &Manifest,
  files: &ProjectFiles,
  excludes: &[String],
  bin_filter: Option<&str>,
) -> Result<Option<InstallPlan>, String> {
  let bin_filter_active = bin_filter.is_some();
  let bin_cfgs = resolve_bin_targets(root_dir, manifest, files);
  let selected_bins = if let Some(wanted) = bin_filter {
    match bin_cfgs.iter().find(|bin| bin.name.as_str() == wanted) {
      Some(bin) => vec![bin.clone()],
      None => return Err(format!("Binary target '{wanted}' not found")),
    }
  } else {
    bin_cfgs
  };
  let has_lib =
    manifest.lib.is_some() || files.src_sources.iter().any(|path| path.file_stem().and_then(|s| s.to_str()) == Some("lib"));
  if !bin_filter_active && selected_bins.is_empty() && !has_lib {
    return Ok(None);
  }
  let lib_cfg = manifest.lib.clone().unwrap_or_default();
  let lib_base_name = lib_cfg.name.as_deref().unwrap_or(&manifest.package.name).to_string();
  let lib_kind = if has_lib { lib_cfg.kind.clone() } else { "none".to_string() };
  if cfg!(windows) && lib_kind == "shared" {
    return Err("[lib] kind = \"shared\" is not supported on Windows in v0.2.0".to_string());
  }
  let include_exists = root_dir.join("include").exists();
  let bin_plan = plan_binary_installs(target_dir, &selected_bins, stage_prefix);
  let lib_plan = if !bin_filter_active && has_lib {
    plan_library_install(target_dir, &lib_kind, &lib_base_name, stage_prefix)
  } else {
    None
  };
  let header_plan = if !bin_filter_active && has_lib {
    plan_header_installs(root_dir, stage_prefix, excludes)
  } else {
    Vec::new()
  };
  let pc_path = if !bin_filter_active && effective_export_pc(has_lib, manifest.lib.as_ref()) {
    Some(stage_prefix.join("lib").join("pkgconfig").join(format!("{lib_base_name}.pc")))
  } else {
    None
  };
  Ok(Some(InstallPlan {
    bin_plan,
    lib_plan,
    header_plan,
    pc_path,
    lib_kind,
    lib_base_name,
    include_exists,
  }))
}

fn prune_empty_include_parents(header_path: &Path, include_root: &Path) {
  let mut current = header_path.parent();
  while let Some(dir) = current {
    if dir == include_root || !dir.starts_with(include_root) || fs::remove_dir(dir).is_err() {
      break;
    }
    current = dir.parent();
  }
}

pub(crate) fn install_project(root_dir: &Path, cfg: &ResolvedBuildConfig, args: &InstallArgs) -> Result<(), String> {
  let manifest = load_manifest(root_dir)?;
  let excludes = manifest.build.as_ref().map(|build| build.exclude.clone()).unwrap_or_default();
  let files = scan_project_files(root_dir, &excludes);
  let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
  let home = std::env::var_os("HOME");
  let prefix = resolve_install_prefix(args.prefix.as_deref(), home.as_deref(), &cwd)?;
  let env_destdir = std::env::var_os("DESTDIR");
  let destdir = resolve_destdir(args.destdir.as_deref(), env_destdir.as_deref());
  let stage_prefix = join_destdir(destdir.as_deref(), &prefix);
  let target_dir = root_dir.join("target").join(&cfg.profile);
  let plan = plan_install_targets(
    root_dir,
    &target_dir,
    &stage_prefix,
    &manifest,
    &files,
    &excludes,
    args.bin.as_deref(),
  )?
  .ok_or_else(|| "Nothing to install: no binary targets or library target found".to_string())?;

  if args.dry_run {
    for (source, dest) in &plan.bin_plan {
      println!("[dry-run] install binary {} -> {}", source.display(), dest.display());
    }
    if let Some((source, dest)) = &plan.lib_plan {
      println!("[dry-run] install library {} -> {}", source.display(), dest.display());
    }
    for (source, dest) in &plan.header_plan {
      println!("[dry-run] install header {} -> {}", source.display(), dest.display());
    }
    if let Some(pc_path) = &plan.pc_path {
      println!("[dry-run] write pkg-config file {}", pc_path.display());
    }
    return Ok(());
  }

  for (source, dest) in &plan.bin_plan {
    copy_file_with_mode(source, dest, 0o755)?;
  }
  if let Some((source, dest)) = &plan.lib_plan {
    let mode = if plan.lib_kind == "shared" { 0o755 } else { 0o644 };
    copy_file_with_mode(source, dest, mode)?;
  }
  for (source, dest) in &plan.header_plan {
    copy_file_with_mode(source, dest, 0o644)?;
  }
  if plan.pc_path.is_some() {
    let (active_pub_deps, active_priv_deps) = active_dependencies(&manifest, cfg);
    let pc_pub: Vec<DepSpec> = active_pub_deps.iter().filter(|dep| dep.use_pkgconf).cloned().collect();
    let pc_priv: Vec<DepSpec> = active_priv_deps.iter().filter(|dep| dep.use_pkgconf).cloned().collect();
    let manual_cflags: Vec<String> = active_pub_deps
      .iter()
      .filter(|dep| !dep.use_pkgconf)
      .flat_map(|dep| dep.extra_cflags.clone())
      .collect();
    let manual_libs: Vec<String> = active_pub_deps
      .iter()
      .filter(|dep| !dep.use_pkgconf)
      .flat_map(|dep| dep.extra_libs.clone())
      .collect();
    write_install_pc_file(
      &stage_prefix,
      &prefix,
      &plan.lib_base_name,
      manifest.package.description.as_deref(),
      &manifest.package.version,
      &plan.lib_kind,
      plan.include_exists,
      &pc_pub,
      &pc_priv,
      &manual_cflags,
      &manual_libs,
    )?;
  }

  if !plan.bin_plan.is_empty() && destdir.is_none() && !is_dir_in_path(&prefix.join("bin"), std::env::var_os("PATH").as_deref())
  {
    let bin_dir = prefix.join("bin");
    eprintln!(
      "warning: {} is not in PATH; add it to run installed binaries directly (e.g. export PATH=\"{}$PATH\")",
      bin_dir.display(),
      bin_dir.display()
    );
  }

  Ok(())
}

pub(crate) fn uninstall_project(root_dir: &Path, args: &UninstallArgs) -> Result<(), String> {
  let manifest = load_manifest(root_dir)?;
  let excludes = manifest.build.as_ref().map(|build| build.exclude.clone()).unwrap_or_default();
  let files = scan_project_files(root_dir, &excludes);
  let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
  let home = std::env::var_os("HOME");
  let prefix = resolve_install_prefix(args.prefix.as_deref(), home.as_deref(), &cwd)?;
  let env_destdir = std::env::var_os("DESTDIR");
  let destdir = resolve_destdir(args.destdir.as_deref(), env_destdir.as_deref());
  let stage_prefix = join_destdir(destdir.as_deref(), &prefix);
  let target_dir = root_dir.join("target");
  let plan = plan_install_targets(
    root_dir,
    &target_dir,
    &stage_prefix,
    &manifest,
    &files,
    &excludes,
    args.bin.as_deref(),
  )?
  .ok_or_else(|| "Nothing to uninstall: no binary targets or library target found".to_string())?;

  let mut destinations: Vec<PathBuf> = plan.bin_plan.iter().map(|(_, dest)| dest.clone()).collect();
  if let Some((_, dest)) = &plan.lib_plan {
    destinations.push(dest.clone());
  }
  for (_, dest) in &plan.header_plan {
    destinations.push(dest.clone());
  }
  if let Some(pc_path) = &plan.pc_path {
    destinations.push(pc_path.clone());
  }
  let existing: Vec<PathBuf> = destinations.iter().filter(|path| fs::symlink_metadata(path).is_ok()).cloned().collect();
  if existing.is_empty() {
    println!("Nothing to uninstall");
    return Ok(());
  }
  if args.dry_run {
    for path in &existing {
      println!("[dry-run] remove {}", path.display());
    }
    return Ok(());
  }
  let include_root = stage_prefix.join("include");
  for path in &existing {
    fs::remove_file(path).map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
    println!("Removed {}", path.display());
  }
  for (_, dest) in &plan.header_plan {
    if existing.contains(dest) {
      prune_empty_include_parents(dest, &include_root);
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::fs;
  use std::path::{Path, PathBuf};

  use super::*;

  struct TempDir(PathBuf);

  impl TempDir {
    fn new(tag: &str) -> Self {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before epoch")
        .as_nanos();
      let pid = std::process::id();
      let path = std::env::temp_dir().join(format!("jekt-test-{tag}-{pid}-{nanos}"));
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

  #[test]
  fn install_prefix_resolution_handles_explicit_home_and_missing_home() {
    let cwd = Path::new("/work/project");
    assert_eq!(
      resolve_install_prefix(Some(Path::new("/opt/app")), None, cwd).expect("absolute prefix"),
      PathBuf::from("/opt/app")
    );
    assert_eq!(
      resolve_install_prefix(Some(Path::new("rel/prefix")), None, cwd).expect("relative prefix"),
      cwd.join("rel/prefix")
    );
    assert_eq!(
      resolve_install_prefix(None, Some(std::ffi::OsStr::new("/home/alice")), cwd).expect("home prefix"),
      PathBuf::from("/home/alice").join(".jekt")
    );
    assert!(resolve_install_prefix(None, None, cwd).is_err());
    assert!(resolve_install_prefix(None, Some(std::ffi::OsStr::new("")), cwd).is_err());
  }

  #[test]
  fn join_destdir_strips_prefix_root_and_handles_trailing_slashes() {
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage")), Path::new("/usr/local")),
      PathBuf::from("/tmp/stage/usr/local")
    );
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage/")), Path::new("/usr/local/")),
      PathBuf::from("/tmp/stage/usr/local")
    );
    assert_eq!(join_destdir(None, Path::new("/usr/local")), PathBuf::from("/usr/local"));
    assert_eq!(
      join_destdir(Some(Path::new("/tmp/stage")), Path::new("opt/app")),
      PathBuf::from("/tmp/stage/opt/app")
    );
    assert_eq!(
      resolve_destdir(Some(Path::new("/cli")), Some(std::ffi::OsStr::new("/env"))),
      Some(PathBuf::from("/cli"))
    );
    assert_eq!(
      resolve_destdir(None, Some(std::ffi::OsStr::new("/env"))),
      Some(PathBuf::from("/env"))
    );
    assert_eq!(resolve_destdir(None, Some(std::ffi::OsStr::new(""))), None);
    assert_eq!(resolve_destdir(None, None), None);
  }

  #[test]
  fn is_dir_in_path_handles_presence_trailing_slash_and_empty_entries() {
    let tmp = TempDir::new("install-path");
    let bin = tmp.path().join("bin");
    fs::create_dir_all(&bin).expect("create bin dir");
    let present = std::env::join_paths([bin.clone(), tmp.path().join("nonexistent")]).expect("join PATH");
    assert!(is_dir_in_path(&bin, Some(present.as_os_str())));
    let trailing = format!("{}{}", bin.display(), std::path::MAIN_SEPARATOR);
    assert!(is_dir_in_path(&bin, Some(std::ffi::OsStr::new(trailing.as_str()))));
    let missing = tmp.path().join("nonexistent");
    assert!(!is_dir_in_path(&bin, Some(missing.as_os_str())));
    assert!(!is_dir_in_path(Path::new("."), Some(std::ffi::OsStr::new(""))));
    let empty_entries = std::env::join_paths([Path::new(""), Path::new("")]).expect("join empty PATH");
    assert!(!is_dir_in_path(&bin, Some(empty_entries.as_os_str())));
    assert!(!is_dir_in_path(&bin, None));
  }
}
