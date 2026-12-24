use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use crate::manifest::{DepSpec, translate_version_req};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PkgSummary {
  pub(crate) name: String,
  pub(crate) description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PkgInfo {
  pub(crate) name: String,
  pub(crate) version: String,
  pub(crate) description: String,
  pub(crate) pc_path: Option<String>,
  pub(crate) cflags: String,
  pub(crate) libs: String,
  pub(crate) requires: Vec<String>,
  pub(crate) requires_private: Vec<String>,
}

pub(crate) fn resolve_pkgconf_bin(explicit: Option<&str>, cwd: &Path) -> String {
  if let Some(bin) = explicit.filter(|bin| !bin.is_empty()) {
    return bin.to_string();
  }
  let manifest = cwd.join("Jekt.toml");
  if let Ok(raw) = fs::read_to_string(&manifest)
    && let Ok(value) = toml::from_str::<toml::Value>(&raw)
    && let Some(bin) = value.get("toolchain").and_then(|toolchain| toolchain.get("pkgconf")).and_then(|v| v.as_str())
    && !bin.is_empty()
  {
    return bin.to_string();
  }
  "pkgconf".to_string()
}

fn pkgconf_command(bin: &str, with_paths: &[PathBuf]) -> Result<Command, String> {
  let mut dirs: Vec<PathBuf> = with_paths.iter().filter(|path| !path.as_os_str().is_empty()).cloned().collect();
  if let Some(existing) = env::var_os("PKG_CONFIG_PATH") {
    dirs.extend(env::split_paths(&existing).filter(|path| !path.as_os_str().is_empty()));
  }
  let mut command = Command::new(bin);
  if !dirs.is_empty() {
    let value = env::join_paths(dirs).map_err(|e| format!("Invalid PKG_CONFIG_PATH entry: {e}"))?;
    command.env("PKG_CONFIG_PATH", value);
  }
  Ok(command)
}

fn run_pkgconf(bin: &str, with_paths: &[PathBuf], args: &[&str], context: &str) -> Result<std::process::Output, String> {
  let output = pkgconf_command(bin, with_paths)?
    .args(args)
    .output()
    .map_err(|e| format!("Failed to execute '{bin}': {e}"))?;
  if !output.status.success() {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    return Err(format!("{context}: {stderr}"));
  }
  Ok(output)
}

pub(crate) fn parse_list_all(stdout: &str) -> Vec<PkgSummary> {
  let mut by_name: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
  for line in stdout.lines() {
    let line = line.trim();
    if line.is_empty() {
      continue;
    }
    let mut parts = line.splitn(2, |ch: char| ch.is_ascii_whitespace());
    let name = parts.next().unwrap_or("").trim();
    if name.is_empty() {
      continue;
    }
    let description = parts.next().unwrap_or("").trim();
    by_name
      .entry(name.to_string())
      .and_modify(|existing| {
        if existing.is_empty() && !description.is_empty() {
          *existing = description.to_string();
        }
      })
      .or_insert_with(|| description.to_string());
  }
  by_name.into_iter().map(|(name, description)| PkgSummary { name, description }).collect()
}

pub(crate) fn filter_packages<'a>(items: &'a [PkgSummary], query: &str) -> Vec<&'a PkgSummary> {
  let query = query.to_lowercase();
  items
    .iter()
    .filter(|item| item.name.to_lowercase().contains(&query) || item.description.to_lowercase().contains(&query))
    .collect()
}

pub(crate) fn parse_requires_list(stdout: &str) -> Vec<String> {
  stdout.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

pub(crate) fn format_pkg_list(items: &[PkgSummary], names_only: bool) -> String {
  if names_only {
    return items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>().join("\n");
  }
  let width = items.iter().map(|item| item.name.chars().count()).max().unwrap_or(0);
  items
    .iter()
    .map(|item| {
      if item.description.is_empty() {
        item.name.clone()
      } else {
        format!("{:<width$}  {}", item.name, item.description)
      }
    })
    .collect::<Vec<_>>()
    .join("\n")
}

pub(crate) fn format_pkg_info(info: &PkgInfo) -> String {
  let mut lines = vec![format!("Name: {}", info.name), format!("Version: {}", info.version)];
  if !info.description.trim().is_empty() {
    lines.push(format!("Description: {}", info.description.trim()));
  }
  if let Some(path) = info.pc_path.as_deref().map(str::trim).filter(|path| !path.is_empty()) {
    lines.push(format!("Path: {path}"));
  }
  let cflags = if info.cflags.trim().is_empty() { "(none)" } else { info.cflags.trim() };
  let libs = if info.libs.trim().is_empty() { "(none)" } else { info.libs.trim() };
  lines.push(format!("Cflags: {cflags}"));
  lines.push(format!("Libs: {libs}"));
  let requires = if info.requires.is_empty() { "(none)".to_string() } else { info.requires.join(", ") };
  let requires_private = if info.requires_private.is_empty() {
    "(none)".to_string()
  } else {
    info.requires_private.join(", ")
  };
  lines.push(format!("Requires: {requires}"));
  lines.push(format!("Requires.private: {requires_private}"));
  lines.join("\n")
}

pub(crate) fn list_packages(bin: &str, with_paths: &[PathBuf]) -> Result<Vec<PkgSummary>, String> {
  let output = run_pkgconf(bin, with_paths, &["--list-all"], "pkgconf --list-all failed")?;
  Ok(parse_list_all(&String::from_utf8_lossy(&output.stdout)))
}

pub(crate) fn query_modversion(bin: &str, with_paths: &[PathBuf], name: &str) -> Result<String, String> {
  let output = run_pkgconf(
    bin,
    with_paths,
    &["--modversion", name],
    &format!("Package '{name}' not found by pkgconf"),
  )?;
  Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

pub(crate) fn query_requires(bin: &str, with_paths: &[PathBuf], name: &str) -> Result<Vec<String>, String> {
  let output = run_pkgconf(
    bin,
    with_paths,
    &["--print-requires", name],
    &format!("pkgconf --print-requires failed for '{name}'"),
  )?;
  Ok(parse_requires_list(&String::from_utf8_lossy(&output.stdout)))
}

pub(crate) fn query_pkg_info(bin: &str, with_paths: &[PathBuf], name: &str, is_static: bool) -> Result<PkgInfo, String> {
  if name.trim().is_empty() {
    return Err("Package name cannot be empty".to_string());
  }
  let version = run_pkgconf(
    bin,
    with_paths,
    &["--modversion", name],
    &format!("Package '{name}' not found by pkgconf"),
  )?;
  let version = String::from_utf8_lossy(&version.stdout).trim().to_string();
  let cflags = run_pkgconf(bin, with_paths, &["--cflags", name], "pkgconf --cflags failed")?;
  let cflags = String::from_utf8_lossy(&cflags.stdout).trim().to_string();
  let mut lib_args = vec!["--libs"];
  if is_static {
    lib_args.push("--static");
  }
  lib_args.push(name);
  let libs = run_pkgconf(bin, with_paths, &lib_args, "pkgconf --libs failed")?;
  let libs = String::from_utf8_lossy(&libs.stdout).trim().to_string();
  let requires = run_pkgconf(
    bin,
    with_paths,
    &["--print-requires", name],
    "pkgconf --print-requires failed",
  )?;
  let requires = parse_requires_list(&String::from_utf8_lossy(&requires.stdout));
  let requires_private = run_pkgconf(
    bin,
    with_paths,
    &["--print-requires-private", name],
    "pkgconf --print-requires-private failed",
  )?;
  let requires_private = parse_requires_list(&String::from_utf8_lossy(&requires_private.stdout));
  let pc_path = pkgconf_command(bin, with_paths)?
    .args(["--path", name])
    .output()
    .ok()
    .filter(|output| output.status.success())
    .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    .filter(|path| !path.is_empty());
  let description = list_packages(bin, with_paths)
    .ok()
    .and_then(|items| items.into_iter().find(|item| item.name == name).map(|item| item.description))
    .unwrap_or_default();
  Ok(PkgInfo {
    name: name.to_string(),
    version,
    description,
    pc_path,
    cflags,
    libs,
    requires,
    requires_private,
  })
}

#[derive(Debug, Default, Clone)]
pub(crate) struct ResolvedFlags {
  pub(crate) cflags: Vec<String>,
  pub(crate) libs: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct QtToolchain {
  pub(crate) moc: PathBuf,
  pub(crate) uic: PathBuf,
  pub(crate) rcc: PathBuf,
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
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

pub(crate) fn find_in_path(name: &str) -> Option<PathBuf> {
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

pub(crate) fn split_shell_flags(raw: &str) -> Result<Vec<String>, String> {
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

pub(crate) struct PkgConfResolver {
  pub(crate) bin: String,
  pub(crate) extra_pc_dirs: Vec<PathBuf>,
}

impl PkgConfResolver {
  pub(crate) fn pkg_config_path_env(&self) -> String {
    let mut parts: Vec<String> = self.extra_pc_dirs.iter().map(|p| p.display().to_string()).collect();
    if let Ok(existing) = env::var("PKG_CONFIG_PATH")
      && !existing.is_empty()
    {
      parts.push(existing);
    }
    parts.join(":")
  }

  pub(crate) fn query(&self, dep: &DepSpec, static_link: bool) -> Result<ResolvedFlags, String> {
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

  pub(crate) fn query_variable(&self, pkg: &str, var: &str) -> Option<String> {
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

pub(crate) fn resolve_qt_toolchain(resolver: &PkgConfResolver, qt_major: &str) -> Result<QtToolchain, String> {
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

#[allow(clippy::too_many_arguments)]
fn render_pc_contents(
  prefix: &str,
  libdir: &str,
  includedir: &str,
  pkg_name: &str,
  description: Option<&str>,
  pkg_version: &str,
  pub_deps: &[DepSpec],
  priv_deps: &[DepSpec],
  cflags_parts: &[String],
  libs_parts: &[String],
) -> String {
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
  let desc = description.map(str::to_string).unwrap_or_else(|| format!("Generated by Jekt for {pkg_name}"));

  let mut lines = vec![
    format!("prefix={prefix}"),
    format!("libdir={libdir}"),
    format!("includedir={includedir}"),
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
  lines.join("\n") + "\n"
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_pc_file(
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

  let prefix_display = target_dir.display().to_string();
  let includedir_display = inc_dir.display().to_string();
  let contents = render_pc_contents(
    &prefix_display,
    &prefix_display,
    &includedir_display,
    pkg_name,
    description,
    pkg_version,
    pub_deps,
    priv_deps,
    &cflags_parts,
    &libs_parts,
  );
  fs::write(&pc_path, contents).map_err(|e| format!("Failed to write .pc file: {e}"))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_install_pc_file(
  stage_prefix: &Path,
  install_prefix: &Path,
  lib_base_name: &str,
  description: Option<&str>,
  pkg_version: &str,
  lib_kind: &str,
  include_exists: bool,
  pub_deps: &[DepSpec],
  priv_deps: &[DepSpec],
  manual_cflags: &[String],
  manual_libs: &[String],
) -> Result<(), String> {
  let pc_dir = stage_prefix.join("lib").join("pkgconfig");
  fs::create_dir_all(&pc_dir).map_err(|e| format!("Failed to create .pc directory {}: {e}", pc_dir.display()))?;
  let pc_path = pc_dir.join(format!("{lib_base_name}.pc"));

  let mut cflags_parts = Vec::new();
  if include_exists {
    cflags_parts.push("-I${includedir}".to_string());
  }
  cflags_parts.extend(manual_cflags.iter().cloned());

  let mut libs_parts = Vec::new();
  if matches!(lib_kind, "static" | "shared") {
    libs_parts.push(format!("-L${{libdir}} -l{lib_base_name}"));
  }
  libs_parts.extend(manual_libs.iter().cloned());

  let pc_pub: Vec<DepSpec> = pub_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
  let pc_priv: Vec<DepSpec> = priv_deps.iter().filter(|d| d.use_pkgconf).cloned().collect();
  let prefix_display = install_prefix.display().to_string();
  let contents = render_pc_contents(
    &prefix_display,
    "${prefix}/lib",
    "${prefix}/include",
    lib_base_name,
    description,
    pkg_version,
    &pc_pub,
    &pc_priv,
    &cflags_parts,
    &libs_parts,
  );
  fs::write(&pc_path, contents).map_err(|e| format!("Failed to write .pc file: {e}"))?;
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&pc_path, fs::Permissions::from_mode(0o644))
      .map_err(|e| format!("Failed to set permissions on {}: {e}", pc_path.display()))?;
  }
  Ok(())
}
