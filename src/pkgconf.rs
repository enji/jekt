use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use crate::manifest::{DepSpec, translate_version_req};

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
    if let Ok(existing) = env::var("PKG_CONFIG_PATH") {
      if !existing.is_empty() {
        parts.push(existing);
      }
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
