mod clean;
mod cli;
mod install;
mod lockfile;
mod manifest;
mod ninja;
mod ninja_qt;
mod pkg_edit;
mod pkgconf;
mod qt;
mod scaffold;
mod scanner;
#[allow(dead_code)] // wired into new/init in the following commit
mod user_config;

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

use clap::Parser;

use crate::cli::{Cli, Commands, ResolvedBuildConfig};
use crate::manifest::{load_manifest, read_manifest_excludes};
use crate::ninja::{generate_project, sync_compile_commands};
use crate::scaffold::{scaffold_init_project, scaffold_new_project};
use crate::scanner::{
  compute_state_fingerprint, resolve_bin_targets, resolve_example_targets, resolve_test_targets, scan_project_files,
};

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

fn format_missing_bin_error(wanted: &str, available: &[(String, PathBuf)]) -> String {
  if available.is_empty() {
    format!("Binary target '{wanted}' not found (no binary targets found)")
  } else {
    let names: Vec<&str> = available.iter().map(|(n, _)| n.as_str()).collect();
    format!("Binary target '{wanted}' not found. Available binaries: {}", names.join(", "))
  }
}

fn format_missing_test_error(wanted: &str, available: &[PathBuf]) -> String {
  if available.is_empty() {
    format!("Test target '{wanted}' not found (no tests found under tests/)")
  } else {
    let names: Vec<&str> = available.iter().filter_map(|path| path.file_name().and_then(|n| n.to_str())).collect();
    format!("Test target '{wanted}' not found. Available tests: {}", names.join(", "))
  }
}

fn main() {
  if let Err(err) = run() {
    if err.trim().is_empty() {
      eprintln!("error: unknown error (no details reported)");
    } else {
      eprintln!("error: {err}");
    }
    std::process::exit(1);
  }
}

fn run() -> Result<(), String> {
  let cli = Cli::parse();

  if let Commands::Clean(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::clean::clean_project(&root_dir, args);
  }
  if let Commands::Uninstall(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::install::uninstall_project(&root_dir, args);
  }
  if let Commands::PkgList(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let items = crate::pkgconf::list_packages(&bin, &args.with_path)?;
    let formatted = crate::pkgconf::format_pkg_list(&items, args.names_only);
    if !formatted.is_empty() {
      println!("{formatted}");
    }
    return Ok(());
  }
  if let Commands::PkgSearch(args) = &cli.command {
    if args.query.trim().is_empty() {
      return Err("Package search query cannot be empty".to_string());
    }
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let items = crate::pkgconf::list_packages(&bin, &args.with_path)?;
    let filtered: Vec<crate::pkgconf::PkgSummary> =
      crate::pkgconf::filter_packages(&items, &args.query).into_iter().cloned().collect();
    if filtered.is_empty() {
      eprintln!("No packages matching '{}'", args.query);
      return Ok(());
    }
    let formatted = crate::pkgconf::format_pkg_list(&filtered, args.names_only);
    if !formatted.is_empty() {
      println!("{formatted}");
    }
    return Ok(());
  }
  if let Commands::PkgInfo(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    let bin = crate::pkgconf::resolve_pkgconf_bin(args.pkgconf.as_deref(), &root_dir);
    let info = crate::pkgconf::query_pkg_info(&bin, &args.with_path, &args.name, args.is_static)?;
    println!("{}", crate::pkgconf::format_pkg_info(&info));
    return Ok(());
  }
  if let Commands::PkgAdd(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::pkg_edit::run_pkg_add(&root_dir, args);
  }
  if let Commands::PkgRemove(args) = &cli.command {
    let root_dir = env::current_dir().map_err(|e| e.to_string())?;
    return crate::pkg_edit::run_pkg_remove(&root_dir, args);
  }

  let (common_opts, mode, install_args) = match &cli.command {
    Commands::New(new_args) => return scaffold_new_project(new_args),
    Commands::Init(init_args) => return scaffold_init_project(init_args),
    Commands::Build(b) => (&b.common, "build", None),
    Commands::Run(r) => (&r.common, "run", None),
    Commands::Test(t) => (&t.common, "test", None),
    Commands::Generate(g) => (&g.common, "generate", None),
    Commands::Install(i) => (&i.common, "install", Some(i)),
    Commands::Clean(_) => unreachable!(),
    Commands::Uninstall(_) => unreachable!(),
    Commands::PkgList(_) | Commands::PkgSearch(_) | Commands::PkgInfo(_) => unreachable!(),
    Commands::PkgAdd(_) | Commands::PkgRemove(_) => unreachable!(),
  };

  let cfg = if mode == "install" {
    ResolvedBuildConfig::from_opts_with_default_profile(common_opts, "release")
  } else {
    ResolvedBuildConfig::from(common_opts)
  };
  let root_dir = env::current_dir().map_err(|e| e.to_string())?;

  let (locked, update_lock) = match &cli.command {
    Commands::Build(b) => (b.lock.locked, b.lock.update_lock),
    Commands::Run(r) => (r.lock.locked, r.lock.update_lock),
    Commands::Test(t) => (t.lock.locked, t.lock.update_lock),
    Commands::Generate(g) => (g.lock.locked, g.lock.update_lock),
    Commands::Install(i) => (i.lock.locked, i.lock.update_lock),
    _ => (false, false),
  };
  let lock_mode = crate::lockfile::LockMode::from_flags(locked, update_lock)?;

  if let Some(args) = install_args
    && args.dry_run
  {
    if lock_mode == crate::lockfile::LockMode::Locked {
      let manifest = load_manifest(&root_dir)?;
      crate::lockfile::sync_lockfile(&root_dir, &manifest, &cfg, lock_mode)?;
    }
    return crate::install::install_project(&root_dir, &cfg, args);
  }

  {
    let manifest = load_manifest(&root_dir)?;
    crate::lockfile::sync_lockfile(&root_dir, &manifest, &cfg, lock_mode)?;
  }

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
    let test_args = match &cli.command {
      Commands::Test(t) => t,
      _ => unreachable!(),
    };
    let all_test_targets: Vec<PathBuf> = if let Some(project) = &generated {
      project.test_outputs.clone()
    } else {
      let manifest = load_manifest(&root_dir)?;
      let files = scan_project_files(&root_dir, &excludes);
      resolve_test_targets(&root_dir, &target_dir, &manifest, &files)
        .into_values()
        .map(|(_, out)| out)
        .collect()
    };
    let test_targets: Vec<PathBuf> = if let Some(ref wanted) = test_args.test {
      let matching: Vec<PathBuf> = all_test_targets
        .iter()
        .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some(wanted.as_str()))
        .cloned()
        .collect();
      if matching.is_empty() {
        return Err(format_missing_test_error(wanted, &all_test_targets));
      }
      matching
    } else {
      all_test_targets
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
      let t_status = Command::new(&bin)
        .args(&test_args.args)
        .status()
        .map_err(|e| format!("Failed to run test ({}): {e}", bin.display()))?;
      if !t_status.success() {
        return Err(format!("Test failed: {}", bin.display()));
      }
    }
  } else if mode == "build" {
    let build_args = match &cli.command {
      Commands::Build(b) => b,
      _ => unreachable!(),
    };

    if let Some(ref wanted_bin) = build_args.bin {
      let bins: Vec<(String, PathBuf)> = if let Some(project) = &generated {
        project.bin_outputs.clone()
      } else {
        let manifest = load_manifest(&root_dir)?;
        let files = scan_project_files(&root_dir, &excludes);
        resolve_bin_targets(&root_dir, &manifest, &files)
          .into_iter()
          .map(|bin| {
            let path = target_dir.join(&bin.name);
            (bin.name, path)
          })
          .collect()
      };
      let target_bin = bins
        .iter()
        .find(|(name, _)| name == wanted_bin)
        .map(|(_, path)| path.clone())
        .ok_or_else(|| format_missing_bin_error(wanted_bin, &bins))?;
      ninja_cmd.arg(target_bin);
    } else if build_args.example.is_some() || build_args.examples {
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
  } else if mode == "install" {
    let Some(install_args) = install_args else {
      return Err("Missing install arguments".to_string());
    };
    if let Some(ref wanted_bin) = install_args.bin {
      let bin_path = if let Some(project) = &generated {
        project.bin_outputs.iter().find(|(name, _)| name == wanted_bin).map(|(_, path)| path.clone())
      } else {
        let manifest = load_manifest(&root_dir)?;
        let files = scan_project_files(&root_dir, &excludes);
        resolve_bin_targets(&root_dir, &manifest, &files)
          .into_iter()
          .find(|bin| &bin.name == wanted_bin)
          .map(|bin| target_dir.join(&bin.name))
      };
      let Some(bin_path) = bin_path else {
        return Err(format!("Binary target '{wanted_bin}' not found"));
      };
      ninja_cmd.arg(bin_path);
    }
    let status = ninja_cmd.status().map_err(|e| format!("Failed to run ninja: {e}"))?;
    if !status.success() {
      return Err("Build failed".to_string());
    }
    return crate::install::install_project(&root_dir, &cfg, install_args);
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
