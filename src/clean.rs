use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::cli::CleanArgs;

pub(crate) fn validate_profile_name(name: &str) -> Result<(), String> {
  if name.is_empty() || name == "." || name.contains('/') || name.contains('\\') || name.contains("..") {
    return Err(format!(
      "Invalid profile name '{name}': must be a single path segment without '/' or '..'"
    ));
  }
  Ok(())
}

fn normalize_lexical(path: &Path) -> PathBuf {
  let mut out = PathBuf::new();
  for component in path.components() {
    match component {
      Component::CurDir => {}
      Component::ParentDir => {
        if matches!(out.components().next_back(), Some(Component::Normal(_))) {
          out.pop();
        } else if !out.has_root() {
          out.push("..");
        }
      }
      other => out.push(other.as_os_str()),
    }
  }
  out
}

pub(crate) fn symlink_points_into_dir(link_path: &Path, target: &Path, dir: &Path) -> bool {
  let resolved = if target.is_absolute() {
    target.to_path_buf()
  } else {
    link_path.parent().unwrap_or_else(|| Path::new("")).join(target)
  };
  normalize_lexical(&resolved).starts_with(normalize_lexical(dir))
}

pub(crate) fn root_compdb_copy_matches(root_path: &Path, clean_dir: &Path) -> bool {
  let Ok(root_bytes) = fs::read(root_path) else {
    return false;
  };
  let direct = clean_dir.join("compile_commands.json");
  if fs::read(&direct).is_ok_and(|bytes| bytes == root_bytes) {
    return true;
  }
  let Ok(entries) = fs::read_dir(clean_dir) else {
    return false;
  };
  for entry in entries.flatten() {
    let candidate = entry.path().join("compile_commands.json");
    if candidate.is_file() && fs::read(&candidate).is_ok_and(|bytes| bytes == root_bytes) {
      return true;
    }
  }
  false
}

pub(crate) fn clean_project(root_dir: &Path, args: &CleanArgs) -> Result<(), String> {
  if !root_dir.join("Jekt.toml").is_file() {
    return Err("Jekt.toml not found in current directory; refusing to clean".to_string());
  }
  let target_dir = root_dir.join("target");
  let clean_dir = if args.release {
    target_dir.join("release")
  } else if let Some(ref profile) = args.profile {
    validate_profile_name(profile)?;
    target_dir.join(profile)
  } else {
    target_dir
  };
  let root_link = root_dir.join("compile_commands.json");
  let remove_link = match fs::symlink_metadata(&root_link) {
    Ok(meta) if cfg!(windows) => meta.file_type().is_file() && root_compdb_copy_matches(&root_link, &clean_dir),
    Ok(meta) if meta.file_type().is_symlink() => fs::read_link(&root_link)
      .map(|target| symlink_points_into_dir(&root_link, &target, &clean_dir))
      .unwrap_or(false),
    _ => false,
  };

  let target_meta = fs::symlink_metadata(&clean_dir).ok();
  if target_meta.is_none() && !remove_link {
    println!("Nothing to clean");
    return Ok(());
  }
  if args.dry_run {
    if target_meta.is_some() {
      println!("[dry-run] remove {}", clean_dir.display());
    }
    if remove_link {
      println!("[dry-run] remove {}", root_link.display());
    }
    return Ok(());
  }
  if let Some(meta) = target_meta {
    let result = if meta.file_type().is_dir() { fs::remove_dir_all(&clean_dir) } else { fs::remove_file(&clean_dir) };
    result.map_err(|e| format!("Failed to remove {}: {e}", clean_dir.display()))?;
  }
  if remove_link {
    fs::remove_file(&root_link).map_err(|e| format!("Failed to remove {}: {e}", root_link.display()))?;
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::path::Path;

  use super::*;

  #[test]
  fn clean_profile_validation_rejects_unsafe_names() {
    assert!(validate_profile_name("dev").is_ok());
    assert!(validate_profile_name("release").is_ok());
    assert!(validate_profile_name("custom-1").is_ok());
    assert!(validate_profile_name("../foo").is_err());
    assert!(validate_profile_name("a/b").is_err());
    assert!(validate_profile_name("..").is_err());
    assert!(validate_profile_name("").is_err());
    assert!(validate_profile_name(".").is_err());
  }

  #[test]
  fn root_compdb_copy_matches_requires_byte_match_and_regular_file() {
    let tmp = std::env::temp_dir().join(format!("jekt-clean-copy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create temp dir");
    let root = tmp.join("compile_commands.json");
    let clean_dir = tmp.join("target/dev");
    fs::create_dir_all(&clean_dir).expect("create clean dir");
    let target = clean_dir.join("compile_commands.json");
    fs::write(&target, b"[]\n").expect("write target compdb");
    fs::write(&root, b"[]\n").expect("write root compdb");
    assert!(root_compdb_copy_matches(&root, &clean_dir));

    fs::write(&root, b"edited\n").expect("edit root compdb");
    assert!(!root_compdb_copy_matches(&root, &clean_dir));

    fs::write(&root, b"[]\n").expect("rewrite matching root compdb");
    fs::remove_file(&target).expect("remove target compdb");
    assert!(!root_compdb_copy_matches(&root, &clean_dir));

    let _ = fs::remove_dir_all(&tmp);
  }

  #[test]
  fn clean_symlink_target_matching_handles_relative_and_absolute_targets() {
    let link = Path::new("/proj/compile_commands.json");
    let dev = Path::new("/proj/target/dev");
    assert!(symlink_points_into_dir(
      link,
      Path::new("target/dev/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("/proj/target/dev/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("./target/dev/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("target/release/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("../outside/compile_commands.json"),
      dev
    ));
    assert!(!symlink_points_into_dir(
      link,
      Path::new("target/dev/../release/compile_commands.json"),
      dev
    ));
    assert!(symlink_points_into_dir(
      link,
      Path::new("target/release/compile_commands.json"),
      Path::new("/proj/target")
    ));
  }
}
