#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn exe_name(name: &str) -> String {
  let suffix = std::env::consts::EXE_SUFFIX;
  if suffix.is_empty() || name.ends_with(suffix) {
    name.to_string()
  } else {
    format!("{name}{suffix}")
  }
}

/// Normalize a path the same way `jekt` writes it into `build.ninja`
/// (strip Windows verbatim prefixes and use forward slashes).
pub fn norm_path(path: &Path) -> String {
  let raw = path.display().to_string();
  let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
    format!("//{rest}")
  } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
    rest.to_string()
  } else {
    raw
  };
  stripped.replace('\\', "/")
}

/// Path as it appears in Ninja build-edge syntax (normalized plus Ninja escapes).
pub fn ninja_path(path: &Path) -> String {
  norm_path(path).replace('$', "$$").replace(':', "$:").replace(' ', "$ ")
}

pub fn exe_candidates(name: &str) -> Vec<String> {
  let suffix = std::env::consts::EXE_SUFFIX;
  if suffix.is_empty() || name.to_ascii_lowercase().ends_with(suffix) {
    return vec![name.to_string()];
  }
  vec![format!("{name}{suffix}"), name.to_string()]
}

pub fn is_executable(path: &Path) -> bool {
  if !path.is_file() {
    return false;
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    if path.metadata().map(|meta| meta.permissions().mode() & 0o111 == 0).unwrap_or(true) {
      return false;
    }
  }
  true
}

pub fn find_on_path(name: &str) -> Option<PathBuf> {
  if name.contains('/') || name.contains('\\') || Path::new(name).is_absolute() {
    for candidate in exe_candidates(name) {
      let path = PathBuf::from(candidate);
      if is_executable(&path) {
        return Some(path);
      }
    }
    return None;
  }
  let path_var = std::env::var_os("PATH")?;
  for dir in std::env::split_paths(&path_var) {
    for candidate in exe_candidates(name) {
      let candidate_path = dir.join(candidate);
      if is_executable(&candidate_path) {
        return Some(candidate_path);
      }
    }
  }
  None
}

pub fn command_available(name: &str) -> bool {
  Command::new(name)
    .arg("--version")
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .status()
    .map(|status| status.success())
    .unwrap_or(false)
}
